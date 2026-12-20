use folia_mods::{EventSubscriptionDecision, RegistryRegistrationDecision, folium_api_version, inert_folium_handle_id, unavailable_context_error, validate_event_subscription, validate_registry_registration, validate_rpc_listener};
use serde_json::Value;

#[test]
fn folium_client_api_surface_semantics_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/folium-api-fixture.json")).unwrap();
 assert_eq!(inert_folium_handle_id("mod",None),fixture["inert"]["id"]);
 assert_eq!(folium_api_version(1),(fixture["version1"]["major"].as_u64().unwrap(),fixture["version1"]["minor"].as_u64().unwrap()));
 assert_eq!(folium_api_version(2),(fixture["version2"]["major"].as_u64().unwrap(),fixture["version2"]["minor"].as_u64().unwrap()));
 assert_eq!(validate_event_subscription("nope",&[],false).unwrap_err(),fixture["unknownEvent"]["error"]);
 assert_eq!(validate_event_subscription("omni.lyricsResolved",&[],false).unwrap_err(),fixture["omniHookDenied"]["error"]);
 assert_eq!(validate_event_subscription("omni.lyricsResolved",&["omni.hooks".into()],false),Ok(EventSubscriptionDecision::Subscribe));
 assert_eq!(validate_event_subscription("playback.songChanged",&[],true),Ok(EventSubscriptionDecision::Inert));
 assert_eq!(validate_registry_registration("stageLayers",&[],"main",false).unwrap_err(),fixture["stagePermission"]["error"]);
 assert_eq!(validate_registry_registration("playerPanelTabs",&[],"export",false),Ok(RegistryRegistrationDecision::Inert));
 assert_eq!(inert_folium_handle_id("mod",Some("tab")),fixture["exported"]["inertRegister"]["value"]["id"]);
 assert_eq!(validate_rpc_listener("",true,"main",false).unwrap_err(),fixture["rpcBadName"]["error"]);
 assert_eq!(validate_rpc_listener("ok",false,"main",false).unwrap_err(),fixture["rpcBadListener"]["error"]);
 assert!(!validate_rpc_listener("ok",true,"export",false).unwrap());
 assert_eq!(unavailable_context_error("storage","export"),fixture["exported"]["storageGet"]);
 assert_eq!(unavailable_context_error("rpc","export"),fixture["exported"]["rpcCall"]);
}
