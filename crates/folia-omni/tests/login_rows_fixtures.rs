use folia_omni::{login_case_text,login_kind_text,login_pill_name_unfolds,login_pill_provider,login_pill_seen_next,login_row_status,login_step_text,order_login_rows};
use serde_json::{Value,json};
fn norm(v:&Value)->Value{match v{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||v.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,x)|(k.clone(),norm(x))).collect()),_=>v.clone()}}
#[test]
fn login_rows_and_case_text_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/login-rows-fixture.json")).unwrap();
 let providers=f["providers"].as_array().unwrap();
 for((provider,want))in providers.iter().zip(f["statuses"].as_array().unwrap()){assert_eq!(login_row_status(provider),want["status"].as_str().unwrap())}
 let ordered=order_login_rows(providers,Some("out"));assert_eq!(ordered.iter().map(|x|x["providerId"].as_str().unwrap()).collect::<Vec<_>>(),f["ordered"].as_array().unwrap().iter().map(|x|x.as_str().unwrap()).collect::<Vec<_>>());
 assert_eq!(login_pill_provider(providers,"out")["providerId"].as_str().unwrap(),f["pill"].as_str().unwrap());
 for row in f["seenCases"].as_array().unwrap(){assert_eq!(login_pill_name_unfolds(&row["before"],&row["now"]),row["unfold"].as_bool().unwrap())}
 assert_eq!(norm(&login_pill_seen_next(&f["seenCases"][1]["before"],&f["seenCases"][1]["now"],false)),norm(&f["seenNext"][0]));
 assert_eq!(norm(&login_pill_seen_next(&f["seenCases"][1]["before"],&f["seenCases"][1]["now"],true)),norm(&f["seenNext"][1]));
 for row in f["steps"].as_array().unwrap(){assert_eq!(login_step_text(row["step"].as_str().unwrap(),row["browser"].as_bool().unwrap()),row["text"].as_str().unwrap())}
 for(id,want)in f["caseTexts"].as_object().unwrap(){assert_eq!(json!(login_case_text(id)),json!(want))}
 for(kind,want)in f["kindTexts"].as_object().unwrap(){assert_eq!(login_kind_text(kind),want.as_str().unwrap())}
}
