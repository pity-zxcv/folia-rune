use folia_mods::{FoliumThemeOverrideEvents,FoliumThemeOverrideProjection};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn host_theme_override_projection_and_events_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hosttheme-fixture.json")).unwrap();
 let mut projection=FoliumThemeOverrideProjection::default();
 assert_eq!(projection.read(None,false),row(&f,"emptyProjection")["out"]);let revision=projection.revision;
 assert_eq!(projection.read(None,false),row(&f,"emptyProjection")["out"]);assert_eq!(projection.revision==revision,row(&f,"repeatSameObject")["out"].as_bool().unwrap());
 assert_eq!(projection.read(None,true),row(&f,"preferredProjection")["out"]);assert_ne!(projection.revision,revision);
 let mut events=FoliumThemeOverrideEvents::new(None,false);
 events.note_change(json!({"kind":"mod","modId":"a"}));events.note_change(json!({"kind":"mod","modId":"b"}));
 let emitted=events.flush(Some("b"),false,true).unwrap();assert_eq!(emitted,row(&f,"modsSameTask")["event"]);
 events.note_change(json!({"kind":"user"}));events.note_change(json!({"kind":"mod","modId":"a"}));
 assert_eq!(events.flush(Some("a"),false,true).unwrap(),row(&f,"userThenMod")["event"]);
 events.note_change(json!({"kind":"host"}));assert_eq!(events.flush(None,false,true).unwrap(),row(&f,"hostOnly")["event"]);
 events.note_change(json!({"kind":"host"}));assert!(events.flush(None,false,true).is_none());
}
