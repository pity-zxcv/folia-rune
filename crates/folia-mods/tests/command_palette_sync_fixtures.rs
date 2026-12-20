use folia_mods::{FoliumRegistryEntry, build_folium_palette_command, folium_palette_command_available};
use serde_json::{json, Value};

fn entry(id:&str,mod_id:&str,name:&str,def:Value,params:Value)->FoliumRegistryEntry {
    FoliumRegistryEntry{id:id.into(),mod_id:mod_id.into(),name:name.into(),def:json!({"def":def,"params":params})}
}

#[test]
fn command_palette_sync_matches_upstream_fixture() {
    let fixture:Value=serde_json::from_str(include_str!("fixtures/command-palette-sync-fixture.json")).expect("fixture");
    assert_eq!(folia_mods::FOLIUM_COMMAND_PREFIX,fixture["prefix"]);
    let run=entry("mod:run","mod","run",json!({"id":"run","label":{"en":"Run","zh-CN":"运行"},"description":{"en":"Desc"},"keywords":["kw"],"globalShortcut":true}),json!([]));
    let form=entry("mod:form","mod","form",json!({"id":"form","label":{"en":"Form"},"description":{"fr":"FR"},"keywords":["x"]}),json!([{"key":"a","type":"boolean","label":{"en":"A"}}]));
    let got=[build_folium_palette_command(&run,"en"),build_folium_palette_command(&form,"en")];
    let expected=fixture["commands"].as_array().unwrap();
    for (actual,expected) in got.iter().zip(expected) {
        for key in ["id","group","title","description","textSource","keywords","requiresInput","hasSurface","execType"] { assert_eq!(actual[key],expected[key],"{key}"); }
        assert!(folium_palette_command_available(actual,Some(true))==expected["avail"]);
        assert!(folium_palette_command_available(actual,Some(false))==expected["availOff"]);
        assert!(folium_palette_command_available(actual,None));
    }
    let remaining=build_folium_palette_command(&form,"en");
    let expected=&fixture["afterRemove"][0];
    for key in ["id","group","title","description","textSource","keywords","requiresInput","hasSurface","execType"] { assert_eq!(remaining[key],expected[key],"after {key}"); }
}
