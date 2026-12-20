use folia_mods::{FoliumStageScope, folium_stage_layout_allowed};
use serde_json::{Value,json};
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn stage_registry_scope_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/stage-registry-fixture.json")).unwrap();
 let events=Rc::new(RefCell::new(Vec::<String>::new()));
 events.borrow_mut().push("mount".into());
 let mut scope=FoliumStageScope::new(false);
 let current=true;
 assert!(scope.get_layout(||current,||json!("layout")).is_none());
 let make_listener=|name:&'static str|{
     let events=events.clone();
     move || events.borrow_mut().push(name.into())
 };
 let (a,attach_base,attach_layout)=scope.on_change(||current,make_listener("a"));
 if attach_base{events.borrow_mut().push("base-subscribe".into())}
 assert!(!attach_layout);
 let (_b,attach_base2,_)=scope.on_change(||current,make_listener("b"));
 assert!(!attach_base2);
 assert_eq!(json!(events.borrow().clone()),fixture["afterSubscribeEvents"]);
 assert!(scope.notify(||current));
 assert_eq!(json!(events.borrow().clone()),fixture["afterNotifyEvents"]);
 assert!(!scope.remove_listener(a));
 // The fixture removes both registrations before checking the detachment.
 // Remove the second through its token (2, in registration order).
 assert!(scope.remove_listener(2));
 events.borrow_mut().push("base-unsubscribe".into());
 assert_eq!(json!(events.borrow().clone()),fixture["afterUnsubEvents"]);
 let (noop,attach_base3,_)=scope.on_change(||current,make_listener("never"));
 assert!(attach_base3);
 events.borrow_mut().push("base-subscribe".into());
 assert!(scope.remove_listener(noop));
 events.borrow_mut().push("base-unsubscribe".into());
 // Owner teardown invalidates the live scope before the disposer reaches the mount's own cleanup.
 assert!(!scope.dispose());
 events.borrow_mut().push("inner-dispose".into());
 let final_events=events.borrow().clone();
 assert_eq!(json!(final_events[..final_events.len()-1]),fixture["afterUnregister"]["events"]);
 assert_eq!(json!(final_events),fixture["finalEvents"]);
 assert!(folium_stage_layout_allowed("main",&json!(["player.layout"]),false,true));
 assert!(!folium_stage_layout_allowed("main",&json!([]),false,true));
 assert!(!folium_stage_layout_allowed("main",&json!(["player.layout"]),true,true));
}
