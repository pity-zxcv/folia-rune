use folia_mods::{create_folium_styles_registry_with, folium_style_element_text, validate_folium_style};
use serde_json::{json, Value};
use std::{cell::RefCell, rc::Rc};

#[test]
fn folium_styles_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-styles-fixture.json")).expect("fixture");
    let css = ".x { color: red; }";
    assert_eq!(validate_folium_style(&json!({"id":"one","css":css})).expect("valid"), fixture["valid"]["ok"]["def"]);
    assert_eq!(folium_style_element_text(css), fixture["valid"]["ok"]["text"]);
    assert_eq!(validate_folium_style(&json!({"id":"two"})).expect_err("missing"), fixture["invalid"][0]["error"]);
    assert_eq!(validate_folium_style(&json!({"id":"three","css":2})).expect_err("type"), fixture["invalid"][1]["error"]);
    assert_eq!(validate_folium_style(&json!({"id":"four","css":"x".repeat(65537)})).expect_err("long"), fixture["invalid"][2]["error"]);

    let elements = Rc::new(RefCell::new(Vec::<(String,String)>::new()));
    let add = { let elements=elements.clone(); move |id:&str,text:&str| elements.borrow_mut().push((id.to_owned(),text.to_owned())) };
    let remove = { let elements=elements.clone(); move |id:&str| elements.borrow_mut().retain(|(existing,_)| existing!=id) };
    let mut registry = create_folium_styles_registry_with(add,remove);
    let handle = registry.register("sm",&json!({"id":"one","css":css})).expect("register");
    assert_eq!(handle.id, fixture["valid"]["ok"]["id"]);
    assert_eq!(elements.borrow().as_slice(), &[("sm:one".to_owned(),fixture["valid"]["ok"]["text"].as_str().expect("text").to_owned())]);
    registry.unregister_handle(&handle);
    assert!(elements.borrow().is_empty());
}
