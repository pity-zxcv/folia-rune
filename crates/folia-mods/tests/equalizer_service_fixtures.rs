use folia_mods::{EqualizerWriteOutcome, FOLIUM_EQUALIZER_CUSTOM_IDS, FOLIUM_EQUALIZER_PRESET_IDS, FoliumEqualizerWriteLimits, equalizer_write_outcome, validate_equalizer_gains, validate_equalizer_mode};
use serde_json::{Value,json};

#[test]
fn equalizer_validation_and_write_order_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/equalizer-service-fixture.json")).unwrap();
 assert_eq!(FOLIUM_EQUALIZER_PRESET_IDS,["flat","lofi","radio","hall","vocal","bass"]);
 assert_eq!(FOLIUM_EQUALIZER_CUSTOM_IDS,["custom1","custom2"]);
 assert_eq!(validate_equalizer_mode(&json!({"kind":"preset","id":"flat"})),Ok(json!({"kind":"preset","id":"flat"})));
 assert_eq!(validate_equalizer_mode(&json!({"kind":"mod","id":"x"})).unwrap_err(),fixture["modKind"]["error"]);
 assert_eq!(validate_equalizer_mode(&json!({"id":"x"})).unwrap_err(),fixture["noKind"]["error"]);
 assert_eq!(validate_equalizer_mode(&json!({"kind":"future","id":"x"})),Ok(json!({"kind":"future","id":"x"})));
 assert_eq!(equalizer_write_outcome(false,false,true,true,true),EqualizerWriteOutcome::UnknownMode);
 assert_eq!(validate_equalizer_gains(&json!([0.0,1.5,-2.0]),10),Ok(vec![0.0,1.5,-2.0]));
 assert_eq!(validate_equalizer_gains(&json!([]),10).unwrap_err(),fixture["gainEmpty"]["error"]);
 assert_eq!(validate_equalizer_gains(&json!(vec![0.0;11]),10).unwrap_err(),fixture["gainMany"]["error"]);
 assert_eq!(validate_equalizer_gains(&json!([0.0,null]),10).unwrap_err(),fixture["gainBad"]["error"]);
 assert_eq!(equalizer_write_outcome(false,true,true,true,false),EqualizerWriteOutcome::RateLimited);
 assert_eq!(equalizer_write_outcome(false,true,false,true,true),EqualizerWriteOutcome::OkNoChange);
 assert_eq!(equalizer_write_outcome(false,true,true,false,true),EqualizerWriteOutcome::PanelOpen);
 assert_eq!(equalizer_write_outcome(true,true,true,true,true),EqualizerWriteOutcome::Stopped);
 let mut limits=FoliumEqualizerWriteLimits::default();
 assert!(limits.within_allowance("eq",200_000));limits.count_write("eq",200_000);
 assert!(!limits.within_allowance("eq",200_000));
 assert!(limits.within_allowance("eq",201_100));limits.count_write("eq",201_100);
 let mut accepted=2;
 for index in 0..25{
  let now=202_000+index*1100;
  if limits.within_allowance("eq",now){limits.count_write("eq",now);accepted+=1}
 }
 assert_eq!(accepted,fixture["writes"].as_u64().unwrap());
 assert_eq!(fixture["futureKind"]["value"],json!({"ok":false,"reason":"unknown-mode"}));
 assert_eq!(fixture["panelOpen"],json!({"ok":false,"reason":"panel-open"}));
 assert_eq!(fixture["noPermission"]["message"],"permission-denied:equalizer.control");
 assert_eq!(fixture["exportContext"]["message"],"equalizer-unavailable-in-export-context");
}
