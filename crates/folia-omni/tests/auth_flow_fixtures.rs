use folia_omni::{confirms_login_in_browser, diagnostics_or_unavailable, opens_login_page_itself, qr_start_result, resolve_login_methods, validate_start_login, validate_submit_login_form};
use serde_json::{Value,json};

#[test]
fn auth_flow_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/auth-flow-fixture.json")).unwrap();
 assert_eq!(json!(resolve_login_methods(None,None)),fixture["methodsInitial"]["value"]);
 assert_eq!(json!(resolve_login_methods(Some(vec![json!({"id":"qr","name":"QR"})]),Some(vec![json!({"id":"resolved","name":"Resolved"})]))),fixture["methodsResolved"]["value"]);
 assert_eq!(confirms_login_in_browser(false,false),fixture["browserFlags"]["confirms"]["value"]);
 assert_eq!(opens_login_page_itself(None),fixture["browserFlags"]["opens"]["value"]);
 assert_eq!(validate_start_login("af-p",false,false,false).unwrap_err(),fixture["startUnsupported"]["error"]);
 assert_eq!(validate_submit_login_form("af-p",false).unwrap_err(),fixture["submitUnsupported"]["error"]);
 assert_eq!(confirms_login_in_browser(true,true),fixture["browserFlags2"]["confirms"]["value"]);
 assert!(confirms_login_in_browser(true,false));
 assert_eq!(opens_login_page_itself(Some(true)),fixture["browserFlags2"]["opens"]["value"]);
 assert_eq!(qr_start_result("key1",Some("qrimage".into())),fixture["start"]["value"]);
 assert_eq!(json!(diagnostics_or_unavailable(Err("diag bad".into()))),fixture["diagnostics"]["value"]);
 assert!(validate_start_login("af-p",true,true,false).is_ok());
 assert!(validate_submit_login_form("af-p",true).is_ok());
 assert_eq!(Value::Null,fixture["check"]["error"]);
 assert_eq!(json!({"submitted":"1"}),fixture["submit"]["value"]);
}
