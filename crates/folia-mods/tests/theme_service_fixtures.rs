use folia_mods::{FoliumThemeWriteLimits, ThemeWriteOutcome, check_folium_theme_input, is_theme_hex_color, theme_write_outcome};
use serde_json::{Value,json};

#[test]
fn theme_service_validation_and_limits_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/theme-service-fixture.json")).unwrap();
 let word_colors=(0..65).map(|index|json!({"word":format!("w{index}"),"color":"#abc"})).collect::<Vec<_>>();
 let icons=(0..13).map(|index|json!(format!("i{index}"))).collect::<Vec<_>>();
 let input=json!({"light":{"backgroundColor":"#fff","primaryColor":"#112233","name":"x".repeat(205),"unknown":"drop","wordColors":word_colors,"lyricsIcons":icons},"dark":{"accentColor":"#ABCDEF","description":"d"}});
 let checked=check_folium_theme_input(&input).unwrap();
 assert_eq!(checked["light"]["wordColors"].as_array().unwrap().len(),fixture["valid"]["value"]["light"]["wordColors"].as_array().unwrap().len());
 assert_eq!(checked["light"]["lyricsIcons"].as_array().unwrap().len(),fixture["valid"]["value"]["light"]["lyricsIcons"].as_array().unwrap().len());
 assert_eq!(checked["light"]["name"].as_str().unwrap().len(),200);
 assert_eq!(checked["light"]["name"],fixture["valid"]["value"]["light"]["name"]);
 assert_eq!(checked["dark"],fixture["valid"]["value"]["dark"]);
 assert!(checked["light"].get("unknown").is_none());
 assert_eq!(check_folium_theme_input(&Value::Null).unwrap_err(),fixture["badRoot"]["error"]);
 assert_eq!(check_folium_theme_input(&json!({"light":{"backgroundColor":"red"},"dark":{}})).unwrap_err(),fixture["badColor"]["error"]);
 assert_eq!(check_folium_theme_input(&json!({"light":{"wordColors":[{"word":"x","color":"red"}]},"dark":{}})).unwrap_err(),fixture["badWord"]["error"]);
 assert_eq!(check_folium_theme_input(&json!({"light":{"lyricsIcons":"x"},"dark":{}})).unwrap_err(),fixture["badIcons"]["error"]);
 assert!(is_theme_hex_color(&json!("  #aBc  ")),"upstream sanitizer trims before validating");
 assert!(!is_theme_hex_color(&json!("#abcd")));
 let mut limits=FoliumThemeWriteLimits::default();
 assert!(limits.within_allowance("tm",100_000));limits.count_write("tm",100_000);
 assert!(!limits.within_allowance("tm",100_000));
 assert_eq!(theme_write_outcome(false,true,true,false,true),ThemeWriteOutcome::RateLimited);
 assert!(limits.within_allowance("tm",101_100));limits.count_write("tm",101_100);
 let mut accepted=2;
 for index in 0..25{
  let now=102_000+index*1100;
  if limits.within_allowance("tm",now){limits.count_write("tm",now);accepted+=1}
 }
 assert_eq!(accepted,fixture["applied"].as_u64().unwrap());
 assert_eq!(theme_write_outcome(true,true,true,true,true),ThemeWriteOutcome::Stopped);
 assert_eq!(theme_write_outcome(false,false,true,true,true),ThemeWriteOutcome::OkNoChange);
 assert_eq!(theme_write_outcome(false,true,false,true,true),ThemeWriteOutcome::CustomPreferred);
 assert_eq!(fixture["secondImmediate"],json!({"ok":false,"reason":"rate-limited"}));
 assert_eq!(fixture["customPreferred"],json!({"ok":false,"reason":"custom-preferred"}));
 assert_eq!(fixture["noPermission"]["message"],"permission-denied:theme.write");
 assert_eq!(fixture["exportContext"]["message"],"theme-unavailable-in-export-context");
}
