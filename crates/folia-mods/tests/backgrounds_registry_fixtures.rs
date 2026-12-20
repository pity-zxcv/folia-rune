use folia_mods::{folium_background_mode, folium_background_settings_scope, project_background_registry_entry, validate_background_registration};
use serde_json::Value;
#[test]
fn background_registry_validation_and_projection_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/backgrounds-registry-fixture.json")).unwrap();
 assert_eq!(folium_background_mode("m:bg"),fixture["mode"]);
 assert_eq!(validate_background_registration(false,false,0).unwrap_err(),fixture["noMount"]["error"]);
 assert_eq!(validate_background_registration(true,true,0).unwrap_err(),fixture["panelNoSchema"]["error"]);
 assert_eq!(validate_background_registration(true,true,1),Ok(()));
 assert_eq!(folium_background_settings_scope("m:bg"),fixture["stored"]["settingsAccess"]["scope"]);
 assert_eq!(project_background_registry_entry("bg",&fixture["stored"]),fixture["appended"][0]);
 let plain=serde_json::json!({"def":{"label":{"en":"Plain"}},"mode":"mod:m:plain","settingsAccess":null});
 assert_eq!(project_background_registry_entry("plain",&plain),fixture["defaultAppended"][0]);
}
