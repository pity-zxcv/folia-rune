use folia_omni::get_song_details_with;
use serde_json::{Value,json};
use std::cell::RefCell;
fn norm(value:&Value)->Value{match value{Value::Number(n)=>json!(n.as_f64().unwrap()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),v=>v.clone()}}
fn song(id:Value)->Value{json!({"id":id,"name":format!("s{}",id.as_str().map(str::to_owned).unwrap_or_else(||id.to_string())),"artists":[],"album":{"id":"","name":""},"durationMs":1,"sourceRef":{"kind":"online","providerId":"sd-p","mediaId":id.as_str().map(str::to_owned).unwrap_or_else(||id.to_string())}})}
fn group_bad()->Value{json!({"name":"Error","message":"group bad"})}
fn bulk_lookup(calls:&RefCell<Vec<Value>>,group:&[Value])->Result<Vec<Value>,Value>{calls.borrow_mut().push(json!(group));match group.first().and_then(Value::as_i64){Some(1)=>Ok(vec![song(json!(1)),Value::Null]),Some(3)=>Err(group_bad()),_=>Ok(vec![Value::Null,song(json!(4))])}}
#[test]
fn song_details_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/song-details-fixture.json")).unwrap();
 let mut direct=|work:&mut dyn FnMut()->Result<Vec<Value>,Value>|work();
 let calls=RefCell::new(Vec::new());
 let bulk_ids=[json!(1),json!(2),json!(3),json!(4),json!(5)];
 let details=get_song_details_with(&bulk_ids,Some(2),Some(|group:&[Value]|bulk_lookup(&calls,group)),None::<fn(&Value)->Result<Value,Value>>,&mut direct);
 assert_eq!(norm(&json!(details)),norm(&fixture["bulk"]["details"]));
 assert_eq!(norm(&json!(calls.borrow().clone())),norm(&fixture["bulk"]["calls"]));
 calls.borrow_mut().clear();
 let single_ids=[json!("x"),json!("bad"),json!("none"),json!("y")];
 let details=get_song_details_with(&single_ids,None,None::<fn(&[Value])->Result<Vec<Value>,Value>>,Some(|id:&Value|->Result<Value,Value>{calls.borrow_mut().push(id.clone());if id=="bad"{return Err(json!({"name":"Error","message":"one bad"}))}if id=="none"{return Ok(Value::Null)}Ok(song(id.clone()))}),&mut direct);
 assert_eq!(norm(&json!(details)),norm(&fixture["single"]["details"]));
 assert_eq!(norm(&json!(calls.borrow().clone())),norm(&fixture["single"]["calls"]));
 calls.borrow_mut().clear();
 let mut refuse=|_work:&mut dyn FnMut()->Result<Vec<Value>,Value>|Err(json!({"message":"quota"}));
 let refused_ids=[json!(1),json!(2),json!(3)];
 let details=get_song_details_with(&refused_ids,Some(2),Some(|group:&[Value]|bulk_lookup(&calls,group)),None::<fn(&Value)->Result<Value,Value>>,&mut refuse);
 assert_eq!(norm(&json!(details)),norm(&fixture["refused"]["details"]));
 assert_eq!(calls.borrow().len(),0);
 let mut wrap=|work:&mut dyn FnMut()->Result<Vec<Value>,Value>|work().map_err(|_|json!({"name":"Error","message":"wrapped"}));
 let details=get_song_details_with(&refused_ids,Some(2),Some(|group:&[Value]|bulk_lookup(&calls,group)),None::<fn(&Value)->Result<Value,Value>>,&mut wrap);
 assert_eq!(norm(&json!(details)),norm(&fixture["wrappedFailure"]["details"]));
 assert_eq!(norm(&json!(calls.borrow().clone())),norm(&fixture["wrappedFailure"]["calls"]));
}
