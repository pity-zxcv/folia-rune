use folia_mods::FoliumEventBus;
use serde_json::{json, Value};
use std::{cell::RefCell, rc::Rc};

#[test]
fn folium_event_bus_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-events-fixture.json")).expect("fixture");
    let log = Rc::new(RefCell::new(Vec::<Value>::new()));
    let mut bus = FoliumEventBus::default();
    let normal = bus.add_handler("m1","playback.songChanged","normal",{let log=log.clone();move |e|log.borrow_mut().push(json!(["normal",e["x"]]))}).unwrap();
    bus.add_handler("m1","playback.songChanged","high",{let log=log.clone();move |e|log.borrow_mut().push(json!(["high1",e["x"]]))}).unwrap();
    bus.add_handler("m2","playback.songChanged","low",{let log=log.clone();move |e|log.borrow_mut().push(json!(["low",e["x"]]))}).unwrap();
    bus.add_handler("m2","playback.songChanged","high",{let log=log.clone();move |e|log.borrow_mut().push(json!(["high2",e["x"]]))}).unwrap();
    assert_eq!(bus.has_handlers("playback.songChanged"), fixture["has0"]);
    bus.emit("playback.songChanged",&json!({"x":1}));
    assert_eq!(json!(log.borrow().clone()),fixture["emit"]);
    log.borrow_mut().clear();
    assert!(bus.remove_handler("playback.songChanged",normal));
    assert!(!bus.remove_handler("playback.songChanged",normal));
    bus.emit("playback.songChanged",&json!({"x":2}));
    assert_eq!(json!(log.borrow().clone()),fixture["afterRemove"]);
    log.borrow_mut().clear();
    bus.remove_mod_handlers("m1");
    bus.emit("playback.songChanged",&json!({"x":3}));
    assert_eq!(json!(log.borrow().clone()),fixture["afterMod"]);
    let errors=["bad",""].map(|priority|bus.add_handler("m","playback.songChanged",priority,|_|{}).unwrap_err());
    assert_eq!(json!(errors),fixture["errors"]);

    let per=Rc::new(RefCell::new(Vec::<Value>::new()));
    bus.add_handler("mA","playback.queueChanged","normal",{let per=per.clone();move |e|per.borrow_mut().push(json!(["a",e["mod"],e["n"]]))}).unwrap();
    bus.add_handler("mA","playback.queueChanged","normal",{let per=per.clone();move |e|per.borrow_mut().push(json!(["a2",e["mod"],e["n"]]))}).unwrap();
    bus.add_handler("mB","playback.queueChanged","normal",{let per=per.clone();move |e|per.borrow_mut().push(json!(["b",e["mod"],e["n"]]))}).unwrap();
    let mut count=0;
    bus.emit_per_mod("playback.queueChanged",|mod_id|{count+=1;json!({"mod":mod_id,"n":count})});
    assert_eq!(json!(per.borrow().clone()),fixture["per"]);

    bus.add_handler("h","lyrics.transform","high",|e|{e["items"].as_array_mut().unwrap().push(json!("one"));e["done"]=json!(e["items"].as_array().unwrap().len()==3)}).unwrap();
    bus.add_handler("h2","lyrics.transform","normal",|e|{e["items"].as_array_mut().unwrap().push(json!("two"))}).unwrap();
    let mut event=json!({"items":[],"done":false});
    bus.dispatch_hook_sync("lyrics.transform",&mut event);
    assert_eq!(event,fixture["hook"]);
}
