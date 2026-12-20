use folia_mods::{FoliumOmniFailureFacts,folium_omni_answer_is_stale,FoliumOmniSentAs,folium_omni_failure_code};
use serde_json::Value;
fn facts(code:Option<&'static str>,status:Option<u64>,retry:bool)->FoliumOmniFailureFacts{FoliumOmniFailureFacts{online_provider:true,code,http_status:status,retry_after_ms_present:retry,abort_error:false}}
#[test]
fn host_omni_failure_codes_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hostomni-failure-fixture.json")).unwrap();
 let rows=f["rows"].as_array().unwrap();
 let expected=|label:&str|->String{rows.iter().find(|row|row["label"]==label).unwrap()["out"].as_str().unwrap().to_string()};
 assert_eq!(folium_omni_failure_code(facts(Some("auth-required"),None,false),false,false),expected("authAnonymous"));
 assert_eq!(folium_omni_failure_code(facts(Some("subscription-required"),None,false),false,false),expected("vip"));
 assert_eq!(folium_omni_failure_code(facts(Some("unsupported"),None,false),false,false),expected("unsupported"));
 assert_eq!(folium_omni_failure_code(facts(Some("unavailable"),None,false),false,false),expected("unavailable"));
 assert_eq!(folium_omni_failure_code(facts(Some("region-restricted"),None,false),false,false),expected("region"));
 assert_eq!(folium_omni_failure_code(facts(Some("network"),Some(429),false),false,false),expected("http429"));
 assert_eq!(folium_omni_failure_code(facts(Some("network"),None,true),false,false),expected("retryAfter"));
 for code in ["network","invalid-response","not-public","not-playable","preview-only"]{
  assert_eq!(folium_omni_failure_code(facts(Some(code),None,false),false,false),expected(&format!("ordinary:{code}")));
 }
 assert_eq!(folium_omni_failure_code(FoliumOmniFailureFacts::default(),false,false),expected("ordinaryError"));
 assert_eq!(folium_omni_failure_code(FoliumOmniFailureFacts{online_provider:false,abort_error:true,..Default::default()},false,false),expected("abortNamed"));
 assert_eq!(folium_omni_failure_code(facts(Some("auth-required"),None,false),true,false),expected("authSignedIn"));
 assert_eq!(folium_omni_failure_code(FoliumOmniFailureFacts{online_provider:false,abort_error:true,..Default::default()},false,true),"account-changed");
 let sent=FoliumOmniSentAs{generation:7,account_key:Some("acct-a".into()),signed_in:true};
 assert!(!folium_omni_answer_is_stale(&sent,7,Some("acct-a")));
 assert!(folium_omni_answer_is_stale(&sent,8,Some("acct-a")));
 assert!(folium_omni_answer_is_stale(&sent,7,Some("acct-b")));
 assert!(folium_omni_answer_is_stale(&sent,7,None));
}
