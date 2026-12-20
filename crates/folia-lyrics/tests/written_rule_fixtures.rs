use folia_lyrics::{written_rule_expression,written_rule_state,LineRule,RuleShape,WRITTEN_RULE_LIMIT_MS,WrittenRuleCheckProtocol,WrittenRuleCheckReaction,WrittenRuleVerdict};
use serde_json::Value;
use std::collections::HashMap;
#[test]
fn written_rule_gate_matches_upstream_fixture(){
 assert_eq!(WRITTEN_RULE_LIMIT_MS,100);
 let fixture:Value=serde_json::from_str(include_str!("fixtures/written-rule-fixture.json")).unwrap();
 for row in fixture.as_array().unwrap(){
  let rr=&row["rule"];let rule=LineRule{id:"".into(),on:true,shape:if rr["shape"]=="written"{RuleShape::Written}else{RuleShape::Contains},text:rr["text"].as_str().unwrap().into(),colon:None,edges_only:None};
  assert_eq!(written_rule_expression(&rule).map(Value::from).unwrap_or(Value::Null),row["expression"]);
  for(index,want)in row["states"].as_array().unwrap().iter().enumerate(){
   let mut verdicts=HashMap::new();if index==1{verdicts.insert("abc".to_string(),"ok".to_string());}if index==2{verdicts.insert("abc".to_string(),"slow".to_string());}
   assert_eq!(written_rule_state(&rule,&verdicts),want.as_str().unwrap());
  }
 }
}

#[test]
fn written_rule_check_protocol_orders_ready_timeout_settlement_and_cancel(){
 let mut check=WrittenRuleCheckProtocol::new();
 assert_eq!(check.on_scan(false,0),WrittenRuleCheckReaction::Ignored);
 assert_eq!(check.on_scan(true,0),WrittenRuleCheckReaction::StartTimeout{after_ms:100});
 assert!(check.timeout_armed());
 assert_eq!(check.on_scan(true,1),WrittenRuleCheckReaction::Settle{verdict:WrittenRuleVerdict::Ok,terminate_worker:false});
 assert_eq!(check.settled(),Some(WrittenRuleVerdict::Ok));
 assert_eq!(check.on_error(),WrittenRuleCheckReaction::Ignored);

 let mut slow=WrittenRuleCheckProtocol::new();
 assert_eq!(slow.on_scan(true,0),WrittenRuleCheckReaction::StartTimeout{after_ms:100});
 assert_eq!(slow.on_timeout(),WrittenRuleCheckReaction::Settle{verdict:WrittenRuleVerdict::Slow,terminate_worker:true});
 assert_eq!(slow.settled(),Some(WrittenRuleVerdict::Slow));

 let mut failed=WrittenRuleCheckProtocol::new();
 assert_eq!(failed.on_error(),WrittenRuleCheckReaction::Settle{verdict:WrittenRuleVerdict::Slow,terminate_worker:true});

 let mut cancelled=WrittenRuleCheckProtocol::new();
 assert!(cancelled.cancel());
 assert!(!cancelled.cancel());
 assert_eq!(cancelled.settled(),None);
 assert_eq!(cancelled.on_scan(true,1),WrittenRuleCheckReaction::Ignored);
}
