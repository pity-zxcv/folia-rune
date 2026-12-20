use folia_mods::{folium_locale_file_url,load_folium_mod_locales_with};
use serde_json::{Value,json};

fn languages()->Vec<String>{["en","zh-CN","zh-TW","in","vi"].iter().map(|s|s.to_string()).collect()}
fn run(locales:Option<&str>,client:Option<&str>,responses:&Value)->(Vec<String>,Vec<Value>,Vec<Value>){
 let out=load_folium_mod_locales_with("mod-a",locales,client,&languages(),|url|responses.get(url).cloned());
 (out.requested,out.added.iter().map(|(language,namespace,resources)|json!({"language":language,"namespace":namespace,"resources":resources,"deep":true,"overwrite":true})).collect(),out.unload_languages.iter().map(|language|json!({"language":language,"namespace":"folium-mod/mod-a"})).collect())
}
#[test]
fn mod_locales_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/mod-locales-fixture.json")).unwrap();
 for (key,locales,client) in [
  ("normal",Some("locales"),Some("folia-mod://mod-a/client.js")),
  ("cleaned",Some("./i18n/"),Some("folia-mod://mod-a/dir/client.js")),
  ("empty",Some(""),Some("folia-mod://mod-a/client.js")),
  ("noClient",Some("locales"),None),
  ("badOrigin",Some("locales"),Some("https://x/client.js")),
 ]{
  let (requested,added,removed)=run(locales,client,&json!({}));
  assert_eq!(json!(requested),fixture[key]["requested"],"{}",key);
  assert_eq!(json!(added),fixture[key]["added"],"{}",key);
  assert_eq!(json!(removed),fixture[key]["removed"],"{}",key);
 }
 let responses=json!({"folia-mod://mod-a/locales/en.json":{"hello":"Hello"},"folia-mod://mod-a/locales/zh-CN.json":["not-object"],"folia-mod://mod-a/locales/ja.json":null,"folia-mod://mod-a/locales/in.json":{"in":"yes"}});
 let (requested,added,removed)=run(Some("locales"),Some("folia-mod://mod-a/client.js"),&responses);
 assert_eq!(json!(requested),fixture["resourceAcceptance"]["requested"]);
 assert_eq!(json!(added),fixture["resourceAcceptance"]["added"]);
 assert_eq!(json!(removed),fixture["resourceAcceptance"]["removed"]);
 assert_eq!(folium_locale_file_url(Some("locales"),Some("folia-mod://m/client.js"),"en").unwrap(),"folia-mod://m/locales/en.json");
}
