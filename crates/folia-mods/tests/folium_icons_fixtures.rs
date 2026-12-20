use folia_mods::{build_folium_icon_spec, create_folium_icon_spec_with, has_folium_icon};
use serde_json::{json, Value};

#[test]
fn folium_icons_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-icons-fixture.json")).expect("fixture");
    let node=json!([["path",{"d":"M1 2","key":"k","fill":"red"}],["circle",{"cx":"12","cy":"12","r":"3"}]]);
    assert_eq!(build_folium_icon_spec("play",&node,None).unwrap(),fixture["plain"]);
    assert_eq!(build_folium_icon_spec("play",&node,Some(&json!({"size":32.5,"color":"#fff","strokeWidth":1.5}))).unwrap(),fixture["opts"]);
    // NaN cannot be represented in JSON; null exercises the same non-number fallback branch at the value boundary.
    assert_eq!(build_folium_icon_spec("play",&node,Some(&json!({"size":0,"color":"","strokeWidth":null}))).unwrap(),fixture["invalid"]);
    assert_eq!(build_folium_icon_spec("play",&node,Some(&json!({"size":-2,"strokeWidth":0}))).unwrap(),fixture["negative"]);
    for row in fixture["names"].as_array().expect("names") {
        assert_eq!(has_folium_icon(row[0].as_str().expect("name")),row[1]);
    }
    assert_eq!(create_folium_icon_spec_with("play",None,|_|Some(node.clone())),Some(fixture["plain"].clone()));
    assert_eq!(create_folium_icon_spec_with("not-an-icon-folia-test",None,|_|Some(node.clone())),None);
}
