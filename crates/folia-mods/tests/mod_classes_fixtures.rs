use folia_mods::{mod_kit_classes,mod_manager_classes_for,settings_card_class_for,settings_divider_class_for,settings_toggle_off_class_for};
use serde_json::{Value,json};
#[test]
fn mod_manager_classes_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/mod-classes-fixture.json")).unwrap();
 assert_eq!(json!(mod_manager_classes_for(true)),json!(f["day"]));assert_eq!(json!(mod_manager_classes_for(false)),json!(f["night"]));assert_eq!(json!(mod_kit_classes()),json!(f["kit"]));
 assert_eq!([settings_card_class_for(true),settings_card_class_for(false)],f["card"].as_array().unwrap().iter().map(|x|x.as_str().unwrap()).collect::<Vec<_>>().as_slice());
 assert_eq!([settings_toggle_off_class_for(true),settings_toggle_off_class_for(false)],f["toggle"].as_array().unwrap().iter().map(|x|x.as_str().unwrap()).collect::<Vec<_>>().as_slice());
 assert_eq!([settings_divider_class_for(true),settings_divider_class_for(false)],f["divider"].as_array().unwrap().iter().map(|x|x.as_str().unwrap()).collect::<Vec<_>>().as_slice());
}
