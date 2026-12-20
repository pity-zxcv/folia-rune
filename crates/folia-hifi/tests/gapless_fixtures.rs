use folia_hifi::{can_queue_hifi_after,hifi_gapless_pair,promote_hifi_next_decision,should_forget_hifi_source};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn hifi_gapless_decisions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-gapless-fixture.json")).unwrap();
 let no=promote_hifi_next_decision(true,&json!({"trackKey":"n"}),&Value::Null,&Value::Null,&Value::Null);assert_eq!(no["promoted"],row(&f,"noCurrent")["promoted"]);
 let mismatch=promote_hifi_next_decision(true,&json!({"trackKey":"other","positionSec":1,"paused":false,"durationSec":2}),&json!({"trackKey":"cur","songKey":"a","localSourceKey":null}),&json!({"trackKey":"n","songKey":"b"}),&Value::Null);assert_eq!(mismatch["promoted"],row(&f,"nextMismatch")["promoted"]);
 let next=json!({"trackKey":"n","songKey":"b","origin":"navidrome","localSourceKey":null,"source":{"kind":"navidrome","streamUrl":"u","carrier":{"navidromeData":{"id":"x"}}}});
 let hit=promote_hifi_next_decision(true,&json!({"trackKey":"n","positionSec":1,"paused":false,"durationSec":2}),&json!({"trackKey":"cur","songKey":"a","localSourceKey":null}),&next,&Value::Null);
 assert_eq!(hit["promoted"],row(&f,"promotes")["promoted"]);assert_eq!(hit["track"],row(&f,"promotes")["current"]);assert_eq!(hit["loadState"],row(&f,"promotes")["loadState"]);
 assert_eq!(hifi_gapless_pair("after","song"),"after>song");
 assert!(can_queue_hifi_after(true,Some("after"),"after","ready",false));
 assert!(!can_queue_hifi_after(false,Some("after"),"after","ready",false));assert!(!can_queue_hifi_after(true,Some("other"),"after","ready",false));assert!(!can_queue_hifi_after(true,Some("after"),"after","loading",false));assert!(!can_queue_hifi_after(true,Some("after"),"after","ready",true));
 assert!(should_forget_hifi_source(Some("slot"),None));assert!(!should_forget_hifi_source(Some("same"),Some("same")));assert!(!should_forget_hifi_source(None,None));
}
