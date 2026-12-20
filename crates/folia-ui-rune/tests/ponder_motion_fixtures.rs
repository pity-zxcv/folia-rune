use folia_ui_rune::{ponder_layer_motion,ponder_layer_tokens,ponder_motion_tokens,ponder_ms,ponder_swap_motion,ponder_transition,PONDER_RISE_PX,PONDER_QUICK_MS,PONDER_BASE_MS,PONDER_ENTER_MS,PONDER_MOVE_MS};
use serde_json::{Value,json};
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
fn eq(a:&Value,b:&Value)->bool{norm(a)==norm(b)}
#[test]
fn ponder_motion_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/ponder-motion-fixture.json")).unwrap();
 assert_eq!(PONDER_QUICK_MS,fixture["motion"]["quick"].as_f64().unwrap());assert_eq!(PONDER_BASE_MS,fixture["motion"]["base"].as_f64().unwrap());assert_eq!(PONDER_ENTER_MS,fixture["motion"]["enter"].as_f64().unwrap());assert_eq!(PONDER_MOVE_MS,fixture["motion"]["move"].as_f64().unwrap());assert_eq!(PONDER_RISE_PX,fixture["rise"].as_f64().unwrap());
 for row in fixture["ms"].as_array().unwrap(){assert_eq!(ponder_ms(row["duration"].as_str().unwrap(),row["calm"].as_bool().unwrap()),row["out"].as_f64().unwrap())}
 for row in fixture["tokens"].as_array().unwrap(){let calm=row["calm"].as_bool().unwrap();assert!(eq(&ponder_motion_tokens(calm),&row["out"]),"{:?}",ponder_motion_tokens(calm))}
 for row in fixture["transitions"].as_array().unwrap(){assert!(eq(&ponder_transition(row["duration"].as_str().unwrap(),row["calm"].as_bool().unwrap(),"travel"),&row["out"]))}
 for row in fixture["swap"].as_array().unwrap(){assert!(eq(&ponder_swap_motion(row["calm"].as_bool().unwrap()),&row["out"]))}
 for row in fixture["layer"].as_array().unwrap(){let got=ponder_layer_motion(row["calm"].as_bool().unwrap());assert!(eq(&got,&row["out"]),"{got}")}
 for row in fixture["layerTokens"].as_array().unwrap(){assert!(eq(&ponder_layer_tokens(row["isDaylight"].as_bool().unwrap(),Some("#123456")),&row["out"]))}
 let normal=ponder_transition("move",false,"arrive");
 assert!(eq(&normal,&json!({"duration":0.42,"ease":[0.22,1,0.36,1]})));
}
