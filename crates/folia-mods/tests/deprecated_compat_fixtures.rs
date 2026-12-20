use folia_mods::{deprecated_unknown_event_is_inert, internals_no_folia_error, rename_old_mount_in, rename_old_mount_name, with_old_definition_names};
use serde_json::{Value,json};
#[test]
fn deprecated_compatibility_transforms_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/deprecated-fixture.json")).unwrap();
 let (tuning,warnings)=with_old_definition_names("tunings",&json!({"id":"t","params":[{"key":"x"}]}));
 assert_eq!(tuning,fixture["registrations"][0][1]);
 assert_eq!(warnings,vec!["tuning-params"]);
 let (style,warnings)=with_old_definition_names("styles",&json!({"id":"s","css":"[data-folium-kind=\"control-button\"]{x:y} [data-folium-kind~=control-button]{} control-button{}"}));
 assert_eq!(style,fixture["registrations"][1][1]);
 assert_eq!(warnings,vec!["control-button-mount"]);
 let ponder=json!({"hoverSelector":"[data-folium-kind=\"control-button\"]","anchors":{"a":{"selector":"[data-folium-kind^=control-button]","other":"control-button"}}});
 let (renamed,found)=rename_old_mount_in(&ponder,None);
 assert!(found);
 assert_eq!(renamed,fixture["ponder"]["captured"]);
 assert_eq!(rename_old_mount_name("control-button").0,"control-button");
 assert!(deprecated_unknown_event_is_inert());
 assert_eq!(internals_no_folia_error(),fixture["internalsNoFolia"]);
 assert_eq!(fixture["currentTime"],3);
 assert_eq!(fixture["ctxKeys"],json!(["currentTime","lyricTime","onChange","onLyricTime","onTime","params","settings","subscribe"]));
}
