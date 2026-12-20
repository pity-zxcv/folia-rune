use folia_mods::{folium_get_recent_completed_line, folium_get_upcoming_line, folium_get_upcoming_lines, folium_is_pure_music_text, folium_segment_words, get_line_render_end_time, resolve_theme_font_stack, resolve_theme_font_weight, resolve_theme_translation_font_stack};
use serde_json::{Value,json};
#[test]
fn shared_helpers_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/sharedhelpers-fixture.json")).unwrap();
 let lines=json!([
  {"startTime":0,"endTime":2,"fullText":"hello world","translation":"tr","words":[{"startTime":0,"endTime":1.8,"text":"hello world"}]},
  {"startTime":2.5,"endTime":2.6,"fullText":"tiny","words":[{"startTime":2.5,"endTime":2.55,"text":"tiny"}],"renderHints":{"rawDuration":0.1,"timingClass":"short","renderEndTime":2.63,"lineTransitionMode":"fast","wordRevealMode":"fast"}},
  {"startTime":4,"endTime":7,"fullText":"later line"}
 ]);
 let lines=lines.as_array().unwrap();
 assert_eq!(get_line_render_end_time(&lines[0]),fixture["lyrics"]["renderEndNormal"]);
 assert_eq!(get_line_render_end_time(&lines[1]),fixture["lyrics"]["renderEndExisting"]);
 assert_eq!(get_line_render_end_time(&Value::Null),fixture["lyrics"]["renderEndNull"]);
 assert_eq!(folium_segment_words(&json!({"fullText":"one two","wordSegments":["one ","two"]})),fixture["lyrics"]["segmentCustom"]);
 assert_eq!(folium_segment_words(&json!({"fullText":"one two","wordSegments":["wrong"]})),fixture["lyrics"]["segmentInvalid"]);
 assert_eq!(folium_segment_words(&json!({"fullText":"one two","autoWordSegments":["one ","two"]})),fixture["lyrics"]["segmentAuto"]);
 assert_eq!(folium_is_pure_music_text(Some("纯音乐，请欣赏")),fixture["lyrics"]["pureMusic"]);
 assert_eq!(folium_is_pure_music_text(Some("hello")),fixture["lyrics"]["pureMusicText"]);
 assert_eq!(folium_get_recent_completed_line(lines,-1,2.4),fixture["lyrics"]["recentBefore"]);
 assert_eq!(folium_get_recent_completed_line(lines,-1,3.0),fixture["lyrics"]["recentAfter"]);
 assert_eq!(folium_get_recent_completed_line(lines,0,1.0),fixture["lyrics"]["recentActive"]);
 assert_eq!(folium_get_upcoming_line(lines,0,1.0),fixture["lyrics"]["upcomingActive"]);
 assert_eq!(folium_get_upcoming_line(lines,-1,3.0),fixture["lyrics"]["upcomingGap"]);
 assert_eq!(folium_get_upcoming_line(lines,-1,9.0),fixture["lyrics"]["upcomingEnd"]);
 assert_eq!(folium_get_upcoming_lines(lines,0,2),fixture["lyrics"]["upcomingLines"]);
 let theme=json!({"fontStyle":"serif","fontFamily":"My Font, serif","fontFamilyStack":["My Font, serif","\"Second Family\"","serif"],"fontWeight":437});
 assert_eq!(resolve_theme_font_weight(&theme,500.0),fixture["theme"]["fontWeight"].as_f64().unwrap());
 assert_eq!(resolve_theme_font_weight(&json!({"fontWeight":"x"}),500.0),fixture["theme"]["fontWeightInvalid"].as_f64().unwrap());
 assert_eq!(json!(resolve_theme_font_stack(&theme)),fixture["theme"]["fontStack"]);
 assert_eq!(json!(resolve_theme_translation_font_stack(&theme)),fixture["theme"]["translationFontStack"]);
 assert_eq!(json!(resolve_theme_font_stack(&json!({"fontStyle":"sans"}))),fixture["theme"]["builtinSans"]);
}
