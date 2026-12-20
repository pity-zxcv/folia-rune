use folia_mods::{FoliumScope,adopt_mount_disposer,folium_every_interval,validate_folium_every_ms};
use serde_json::Value;
use std::{cell::RefCell,rc::Rc};
fn push(events:Rc<RefCell<Vec<&'static str>>>,name:&'static str)->Box<dyn FnMut()>{Box::new(move ||events.borrow_mut().push(name))}
#[test]
fn folium_scope_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/folium-scope-fixture.json")).unwrap();
 let events=Rc::new(RefCell::new(Vec::new()));let mut scope=FoliumScope::new("fixture scope");
 scope.on_dispose(push(events.clone(),"a")).unwrap();
 scope.on_dispose(push(events.clone(),"b")).unwrap();
 scope.end();
 events.borrow_mut().push("between");
 scope.on_dispose(push(events.clone(),"c")).unwrap();
 scope.end();
 assert_eq!(serde_json::json!(events.borrow().clone()),fixture["events"]);
 for key in ["NaN","Infinity","1"]{assert_eq!(validate_folium_every_ms("fixture scope",None).unwrap_err(),fixture["errors"][key]["message"].as_str().unwrap())}
 assert!(validate_folium_every_ms("fixture scope",Some(0.0)).is_ok());
 assert!(!scope.validate_disposer(false).is_ok());
 assert_eq!(scope.validate_disposer(false).unwrap_err(),fixture["errors"]["disposer"]["message"].as_str().unwrap());
 let mount_events=Rc::new(RefCell::new(Vec::new()));let mut mount=FoliumScope::new("fixture mount");
 mount.on_dispose(push(mount_events.clone(),"helper")).unwrap();
 adopt_mount_disposer(&mut mount,push(mount_events.clone(),"adopted"));
 mount.end();
 assert_eq!(serde_json::json!(mount_events.borrow().clone()),fixture["mountEvents"]);
 assert_eq!(folium_every_interval(0.0),16.0);
 assert_eq!(folium_every_interval(3e9),2_147_483_647.0);
 assert_eq!(folium_every_interval(100.0),100.0);
}
