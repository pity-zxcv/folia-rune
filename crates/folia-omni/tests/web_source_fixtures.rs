use folia_omni::{KUGOU_WEB_MD5_ABC, folium_mod_text_namespace, web_api_base, web_cover_host_matches, web_no_main_error, web_source_runtime_info};
use serde_json::Value;

#[test]
fn web_source_runtime_projection_and_cover_matching_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/web-source-fixture.json")).unwrap();
 let manifest=serde_json::json!({"id":"ku","name":"Kugou","version":"1.2","extra":"keep","sources":[{"id":"ku","name":"酷狗","requires":["lyrics"],"keepForMatching":true},{"id":"alt","name":{"en":"Alt"}}]});
 assert_eq!(web_source_runtime_info(&manifest),fixture["register"][0][0]);
 assert_eq!(folium_mod_text_namespace("ku"),fixture["bundles"][0][1]);
 assert_eq!(web_no_main_error("ku","x"),fixture["callError"]);
 let hosts=vec!["img.example.com".to_string(),"*.cdn.example.com".to_string()];
 for (key,host) in [("exact","img.example.com"),("caseExact","IMG.EXAMPLE.COM"),("subExact","x.img.example.com"),("wild","a.b.cdn.example.com"),("wildRoot","cdn.example.com"),("other","example.com")]{
  assert_eq!(web_cover_host_matches(&hosts,host),fixture["coverMatches"][key].as_bool().unwrap(),"{key}");
 }
 assert_eq!(fixture["coverRuleFields"]["provider"],"ku");
 assert_eq!(fixture["out"],serde_json::json!(["host:ku","host:alt"]));
 let platform:Value=serde_json::from_str(include_str!("fixtures/web-platform-fixture.json")).unwrap();
 assert_eq!(web_api_base("test",Some("https://vite"),None),"");
 assert_eq!(web_api_base("production",Some(""),Some("https://process")),"https://process");
 assert_eq!(web_api_base("production",Some("https://vite"),Some("https://process")),"https://vite");
 assert_eq!(platform["kugou"]["config"]["apiBase"],"");
 assert_eq!(platform["qq"]["config"]["apiBase"],"");
 assert_eq!(platform["kugou"]["config"]["md5"],KUGOU_WEB_MD5_ABC);
 assert_eq!(platform["qq"]["config"]["hasMd5"],false);

}
