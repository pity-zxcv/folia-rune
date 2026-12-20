use folia_ui_rune::build_lyric_style_window_entries;
use serde_json::{Value,json};
#[test]
fn lyric_style_window_entries_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/lyric-window-fixture.json")).unwrap();
 let got=build_lyric_style_window_entries(&f["input"],"Window Path", &|key: &str|format!("T:{key}"));
 assert_eq!(json!(got),f["out"]);
}
