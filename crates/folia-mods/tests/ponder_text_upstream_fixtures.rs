use folia_mods::{localize_ponder_target, ponder_text_namespace};
use serde_json::Value;

fn err(message:&str)->Value{serde_json::json!({"name":"Error","message":message})}
fn unpack(result:Result<Value,String>)->Value{
 match result{Ok(value)=>serde_json::json!({"value":value,"error":null}),Err(message)=>serde_json::json!({"value":null,"error":{"name":"Error","message":message}})}
}

#[test]
fn ponder_text_localization_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/ponder-text-fixture.json")).unwrap();
 let languages=["en","zh-CN","zh-TW","in","vi"];
 assert_eq!(ponder_text_namespace("mod:thing"),fixture["namespace"]);
 let input=serde_json::json!({
  "titleKey":"Choose {{mod}}","summaryKey":{"zh-CN":"摘要","en":"Summary"},"custom":{"nested":"untouched"},"truthy":0,
  "scenes":[{"titleKey":{"zh-CN":"场景","en":"Scene"},"other":"keep","action":{"labelKey":"Do it","target":"x","kind":"command"},"anchors":{"panel":{"role":"surface","labelKey":"Panel","other":1},"plainSurface":{"role":"surface"},"dot":{"role":"dot","labelKey":{"zh-CN":"点","en":"Dot"}}},"steps":[{"kind":"caption","textKey":"Caption","extra":true},{"kind":"wait","ms":1},{"kind":"caption","textKey":{"zh-CN":"第二","en":"Second"}}]}]
 });
 assert_eq!(unpack(localize_ponder_target(&input,"ns",&languages)),fixture["localized"]);
 assert_eq!(unpack(localize_ponder_target(&serde_json::json!({"titleKey":3,"scenes":[]}),"ns",&languages))["error"],fixture["badTitle"]["error"]);
 assert_eq!(unpack(localize_ponder_target(&serde_json::json!({"titleKey":"x","scenes":[{"titleKey":"s","action":{"labelKey":[]}}]}),"ns",&languages))["error"],fixture["badAction"]["error"]);
 assert_eq!(unpack(localize_ponder_target(&serde_json::json!({"titleKey":"x","scenes":[{"titleKey":"s","steps":[{"kind":"caption","textKey":{}}]}]}),"ns",&languages))["error"],fixture["badCaption"]["error"]);
 assert_eq!(unpack(localize_ponder_target(&serde_json::json!({"titleKey":"x"}),"ns",&languages)),fixture["emptyScene"]);
 assert_eq!(err("ponder.targets.register: titleKey must be a string or a { language: text } label")["message"],"ponder.targets.register: titleKey must be a string or a { language: text } label");
}
