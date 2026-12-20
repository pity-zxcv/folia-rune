use folia_mods::resolve_folium_display;
use serde_json::{Value,json};

#[test]
fn stage_display_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/stage-display-fixture.json")).unwrap();
 assert_eq!(resolve_folium_display(&json!({})),fixture["empty"]);
 let explicit=json!({"showText":false,"lyricsFontScale":2,"subtitleFontScale":3,"subtitleOverlayOpacity":0.2,"subtitleOverlayBackground":false,"subtitleUpcomingLyricsBlur":false,"showHarmonySubtitle":false,"harmonySubtitleBackground":false,"showSubtitleTranslation":false,"hideTranslationSubtitle":true,"subtitleContentMode":"romanization","isPlayerChromeHidden":true,"isPanelOpen":true,"visualizerOpacity":0.5});
 assert_eq!(resolve_folium_display(&explicit),fixture["explicit"]);
 assert_eq!(resolve_folium_display(&json!({"subtitleContentMode":"both"})),fixture["both"]);
 assert_eq!(resolve_folium_display(&json!({"showSubtitleTranslation":false})),fixture["none"]);
 assert_eq!(resolve_folium_display(&json!({"lyricsFontScale":0,"subtitleOverlayOpacity":0,"visualizerOpacity":0})),fixture["falseOverrides"]);
}
