use folia_omni::{validate_raw_request, without_credentials};
use serde_json::{Value,json};

#[test]
fn raw_request_guards_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/raw-request-fixture.json")).unwrap();
 let reserved=vec!["host".to_string()];
 assert_eq!(validate_raw_request("rawp","read",Some("read"),None,&json!({"a":1}),&reserved,None,Some("user1")),Ok(json!({"a":1})));
 assert_eq!(validate_raw_request("rawp","read",Some("read"),None,&json!({"host":1}),&reserved,None,Some("user1")).unwrap_err(),fixture["reserved"]["error"]);
 assert_eq!(validate_raw_request("rawp","denied",Some("denied"),None,&json!({}),&reserved,None,Some("user1")).unwrap_err(),fixture["denied"]["error"]);
 assert_eq!(validate_raw_request("rawp","none",None,None,&json!({}),&reserved,None,Some("user1")).unwrap_err(),fixture["unknown"]["error"]);
 assert_eq!(validate_raw_request("rawp","bad",Some("read"),None,&json!({"n":"bad"}),&reserved,Some("n must be numeric"),Some("user1")).unwrap_err(),fixture["providerBad"]["error"]);
 assert_eq!(validate_raw_request("rawp","self",Some("read"),Some("uid"),&json!({}),&reserved,None,Some("user1")).unwrap(),fixture["calls"][1][1]);
 assert_eq!(validate_raw_request("rawp","self",Some("read"),Some("uid"),&json!({}),&reserved,None,None).unwrap_err(),fixture["selfSignedOut"]["error"]);
 let answer=json!({"ok":true,"token":"hide","nested":{"password":"hide","keep":1},"sessionid":"hide","items":[{"secret":"hide","v":2}]});
 assert_eq!(without_credentials(&answer,&["sessionid"]),fixture["success"]["value"]);
 assert_eq!(fixture["checkBad"],"n must be numeric");
 assert_eq!(fixture["checkOk"],Value::Null);
}
