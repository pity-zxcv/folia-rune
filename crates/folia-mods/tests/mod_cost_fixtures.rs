use folia_mods::{describe_mod_cost,is_mod_slow};
use serde_json::{Value,json};

fn norm(value:&Value)->Value{match value{Value::Number(n)=>json!(n.as_f64().unwrap()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),v=>v.clone()}}
fn cost(case:&str)->Value{
 let input=match case{
  "empty"=>(None,None,json!([]),None),
  "started"=>(Some(json!({"state":"started","ms":1499.4})),Some(json!({"listenerMs":479.88,"listenerSeconds":2})),json!([{"count":2},{"count":3}]),Some(json!({"totalMs":100.05,"longestMs":99.96}))),
  "slowAll"=>(Some(json!({"state":"started","ms":1500})),Some(json!({"listenerMs":480,"listenerSeconds":2})),json!([]),Some(json!({"totalMs":20,"longestMs":100}))),
  "startingLate"=>(Some(json!({"state":"starting","late":true})),Some(json!({"listenerMs":0,"listenerSeconds":0})),json!([]),None),
  "startingNotLate"=>(Some(json!({"state":"starting","late":false})),None,json!([]),None),
  _=>(Some(json!({"state":"started","ms":10.6})),None,json!([{"count":0}]),None),
 };
 describe_mod_cost(input.0.as_ref(),input.1.as_ref(),input.2.as_array().unwrap(),input.3.as_ref())
}
#[test]
fn mod_cost_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/mod-cost-fixture.json")).unwrap();
 for key in ["empty","started","slowAll","startingLate","startingNotLate","nullStats"]{assert_eq!(norm(&cost(key)),norm(&fixture[key]),"{}",key)}
 assert_eq!(is_mod_slow(Some(&cost("started"))),fixture["slow"]["started"].as_bool().unwrap());
 assert_eq!(is_mod_slow(Some(&cost("slowAll"))),fixture["slow"]["slowAll"].as_bool().unwrap());
 assert!(!is_mod_slow(None));
}
