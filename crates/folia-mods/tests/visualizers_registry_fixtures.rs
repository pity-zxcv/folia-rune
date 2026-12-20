use folia_mods::{folium_visualizer_label_key, folium_visualizer_mode, folium_visualizer_settings_scope, project_visualizer_registry_entry, resolve_visualizer_label_fallback, validate_visualizer_registration, visualizer_host_layers};
use serde_json::{Value,json};

#[test]
fn visualizer_registry_validation_and_projection_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/visualizers-registry-fixture.json")).unwrap();
 assert_eq!(folium_visualizer_mode("m:viz"),fixture["mode"]);
 assert_eq!(validate_visualizer_registration(false,false,false,0).unwrap_err(),fixture["noMount"]["error"]);
 assert_eq!(validate_visualizer_registration(true,true,false,1).unwrap_err(),fixture["badPanel"]["error"]);
 assert_eq!(validate_visualizer_registration(true,true,true,0).unwrap_err(),fixture["panelNoSchema"]["error"]);
 assert_eq!(validate_visualizer_registration(true,true,true,1),Ok(()));
 assert_eq!(folium_visualizer_settings_scope("m:viz"),fixture["stored"]["settingsAccess"]["scope"]);
 assert_eq!(resolve_visualizer_label_fallback(&json!({"zh-CN":"可视","en":"Viz"}),"viz","en"),fixture["appended"][0]["labelFallback"]);
 assert_eq!(folium_visualizer_label_key("mod:m:viz"),fixture["appended"][0]["labelKey"]);
 assert_eq!(project_visualizer_registry_entry("viz",&fixture["stored"],"en"),fixture["appended"][0]);
 let default_projected=project_visualizer_registry_entry("plain",&json!({"def":{"label":{"en":"Plain"}},"mode":"mod:m:plain","hostBackground":true,"hostSubtitles":true,"settingsAccess":null}),"en");
 for key in ["mode","order","labelKey","labelFallback","hasSettingsPanel"]{assert_eq!(default_projected.get(key),fixture["defaultAppended"][0].get(key));}
 assert_eq!(default_projected["previewSeed"],"mod:m:plain");
 assert_eq!(default_projected["previewStartOffset"],0);
 assert!(default_projected.get("background").is_none());
 let layers=visualizer_host_layers(&json!({"hostLayers":{"background":false,"subtitles":false}}));
 assert_eq!(layers,(false,false));
 assert_eq!(visualizer_host_layers(&json!({})),(true,true));
}
