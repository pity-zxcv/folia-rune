use folia_mods::{DEFAULT_EMBED_ALLOW, EMBED_REFERRER_POLICY, EMBED_SANDBOX, EmbedSpec, player_panel_tab, ui_unavailable, validate_embed, validate_home_tab, validate_navigate};
use serde_json::{Value,json};

#[test]
fn ui_service_validation_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/ui-service-fixture.json")).unwrap();
 assert_eq!(player_panel_tab("ui",None),None);
 assert_eq!(player_panel_tab("ui",Some("tab")),Some("folium:ui:tab".into()));
 assert_eq!(fixture["calls"][2],json!(["panel",null]));
 assert_eq!(fixture["calls"][3],json!(["panel","folium:ui:tab"]));
 assert_eq!(validate_navigate("bad").unwrap_err(),fixture["navigateBad"]["error"]);
 assert!(validate_navigate("home").is_ok());
 assert_eq!(fixture["calls"][4],json!(["navigate","home"]));
 assert_eq!(validate_home_tab(false,"missing").unwrap_err(),fixture["openMissingTab"]["error"]);
 assert_eq!(validate_home_tab(true,"missing"),Ok("missing".into()));
 let permissions=vec!["net.embed".to_string()];let origins=vec!["https://ok.test".to_string()];
 assert_eq!(validate_embed(&permissions,&origins,"not a url",None,None,true).unwrap_err(),fixture["embedBadUrl"]["error"]);
 assert_eq!(validate_embed(&permissions,&origins,"http://ok.test/x",None,None,true).unwrap_err(),fixture["embedHttp"]["error"]);
 assert_eq!(validate_embed(&permissions,&origins,"https://other.test/x",None,None,true).unwrap_err(),fixture["embedUndeclared"]["error"]);
 assert_eq!(validate_embed(&permissions,&origins,"https://ok.test/x",None,None,false).unwrap_err(),fixture["embedBadContainer"]["error"]);
 assert_eq!(validate_embed(&permissions,&origins,"https://ok.test/x?y=1",Some("T"),Some(&["autoplay".into()]),true),Ok(EmbedSpec{src:fixture["embedFrame"]["src"].as_str().unwrap().into(),title:"T".into(),allow:"autoplay".into()}));
 assert_eq!(EMBED_SANDBOX,fixture["embedFrame"]["sandbox"]);
 assert_eq!(EMBED_REFERRER_POLICY,fixture["embedFrame"]["referrerpolicy"]);
 assert_eq!(DEFAULT_EMBED_ALLOW.join("; "),"autoplay; encrypted-media; picture-in-picture; fullscreen");
 assert!(fixture["frameAfterDispose"].as_bool().unwrap());
 assert_eq!(validate_embed(&[],&origins,"https://ok.test/x",None,None,true).unwrap_err(),fixture["embedNoPermission"]["error"]);
 assert_eq!(ui_unavailable("export"),fixture["exportToast"]["error"]);
}
