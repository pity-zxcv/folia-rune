use folia_mods::{folium_panel_tab_id, progress_seek_target, progress_time_to_ratio, settings_section_scope, validate_player_panel_tab, validate_progress_button, validate_progress_layer, settings_section_secret_keys, validate_settings_section_registration, validate_stage_layer};
use serde_json::Value;
#[test]
fn settings_and_stage_registry_validation_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/small-registries-fixture.json")).unwrap();
 assert_eq!(validate_settings_section_registration(0,false,false).unwrap_err(),fixture["settingsNoValid"]["error"]);
 assert_eq!(validate_settings_section_registration(1,true,false).unwrap_err(),fixture["settingsBadPanel"]["error"]);
 assert_eq!(validate_settings_section_registration(1,true,true),Ok(()));
 assert_eq!(settings_section_scope("m:s"),fixture["settingsStored"]["access"]["scope"]);
 let settings=fixture["settingsStored"]["settings"].as_array().unwrap();
 assert_eq!(settings_section_secret_keys(settings),vec!["token".to_string()]);
 assert_eq!(validate_stage_layer("bad",true).unwrap_err(),fixture["stageBadSlot"]["error"]);
 assert_eq!(validate_stage_layer("player.stage.back",false).unwrap_err(),fixture["stageNoMount"]["error"]);
 assert_eq!(validate_stage_layer("app.overlay",true),Ok(()));
 let panel:Value=serde_json::from_str(include_str!("fixtures/panel-progress-fixture.json")).unwrap();
 assert_eq!(folium_panel_tab_id("m:tab"),panel["panelId"]);
 assert_eq!(validate_player_panel_tab(false).unwrap_err(),panel["panelNoMount"]["error"]);
 assert_eq!(validate_player_panel_tab(true),Ok(()));
 assert_eq!(validate_progress_button("bad",true,None,false).unwrap_err(),panel["progressBadSlot"]["error"]);
 assert_eq!(validate_progress_button("progress.leading",false,None,false).unwrap_err(),panel["progressNoMount"]["error"]);
 assert_eq!(validate_progress_button("progress.leading",true,None,true).unwrap_err(),panel["progressBadHide"]["error"]);
 assert_eq!(validate_progress_button("progress.trailing",true,Some(true),false),Ok(()));
 assert_eq!(validate_progress_layer(false).unwrap_err(),panel["layerNoMount"]["error"]);
 assert_eq!(validate_progress_layer(true),Ok(()));
 assert_eq!(progress_time_to_ratio(5.0,10.0),0.5);
 assert_eq!(progress_time_to_ratio(-1.0,10.0),0.0);
 assert_eq!(progress_time_to_ratio(20.0,10.0),1.0);
 assert_eq!(progress_time_to_ratio(5.0,0.0),0.0);
 assert_eq!(progress_seek_target(20.0,10.0,false),Some(10.0));
 assert_eq!(progress_seek_target(-2.0,10.0,false),Some(0.0));
 assert_eq!(progress_seek_target(-2.0,0.0,false),Some(0.0));
 assert_eq!(progress_seek_target(5.0,10.0,true),None);

}
