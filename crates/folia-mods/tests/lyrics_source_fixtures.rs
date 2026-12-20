use folia_mods::{
    FOLIUM_CHORUS_RANGE_LIMIT, FOLIUM_LYRIC_FORMATS, FOLIUM_LYRIC_TEXT_LIMIT, FOLIUM_SOURCE_LYRIC_FORMATS,
    normalize_folium_lyrics_track, normalize_folium_source_lyrics_track, resolve_folium_lyrics_result,
    resolve_folium_source_lyrics_result,
};
use serde_json::{json, Value};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/lyricssource-fixture.json")).expect("fixture")
}
fn norm(raw: Value, source: bool) -> Value {
    let result = if source { normalize_folium_source_lyrics_track(&raw) } else { normalize_folium_lyrics_track(&raw) };
    match result {
        Ok(track) => json!({"track":track}),
        Err(reason) => json!({"reason":reason}),
    }
}
fn close(actual: &Value, expected: &Value) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => assert!((a.as_f64().unwrap()-b.as_f64().unwrap()).abs()<1e-10,"{actual} != {expected}"),
        (Value::Array(a), Value::Array(b)) => { assert_eq!(a.len(),b.len(),"{actual} != {expected}"); for x in a.iter().zip(b) { close(x.0,x.1) } }
        (Value::Object(a), Value::Object(b)) => { assert_eq!(a.len(),b.len(),"{actual} != {expected}"); for (k,x) in a { close(x,b.get(k).unwrap_or(&Value::Null)) } }
        _ => assert_eq!(actual,expected),
    }
}

#[test]
fn lyrics_source_matches_upstream_fixture() {
    let fixture = fixture();
    close(&json!([FOLIUM_LYRIC_FORMATS,FOLIUM_SOURCE_LYRIC_FORMATS,json!(FOLIUM_LYRIC_TEXT_LIMIT),json!(FOLIUM_CHORUS_RANGE_LIMIT)]), &fixture["formats"]);
    let normalize = vec![
        norm(Value::Null,false),
        norm(json!({"format":"bad","text":"x"}),false),
        norm(json!({"format":"lrc","text":""}),false),
        norm(json!({"format":"lrc","text":"x","translationText":2}),false),
        norm(json!({"format":"lrc","text":"x","translationText":"","romanizationText":"r"}),false),
        norm(json!({"format":"folia","text":"x","translationText":"t","translationFormat":"krc","romanizationText":"r","romanizationFormat":"bad"}),true),
        norm(json!({"format":"folia","text":"x","translationText":"t","translationFormat":"krc","romanizationText":"r","romanizationFormat":"lrc"}),true),
    ];
    close(&json!(normalize), &fixture["normalize"]);
    let lrc = "[00:01.00]第一句\n[00:03.50]第二句";
    let tlrc = "[00:01.00]one\n[00:03.50]two";
    let legacy = vec![
        resolve_folium_lyrics_result(&json!({"lrc":lrc,"translationLrc":tlrc})),
        resolve_folium_lyrics_result(&json!({"lrc":"  "})),
    ];
    close(&json!(legacy), &fixture["legacy"]);
    let folium1 = vec![
        resolve_folium_lyrics_result(&Value::Null),
        resolve_folium_lyrics_result(&json!({"isPureMusic":true})),
        resolve_folium_lyrics_result(&json!({"main":{"format":"lrc","text":lrc,"translationText":tlrc},"chorusRanges":[{"startTime":0.5,"endTime":2},{"startTime":9,"endTime":1},{"startTime":-1,"endTime":2}]})),
        resolve_folium_lyrics_result(&json!({"main":{"format":"bad","text":lrc}})),
    ];
    close(&json!(folium1), &fixture["folium1"]);
    let qrc = "[0,2000]主(0,1000)歌(1000,1000)\n[2000,2000]副(2000,1000)歌(3000,1000)\n[4000,2000]副(4000,1000)歌(5000,1000)";
    let qtrans = "[00:00.00]verse\n[00:02.00]chorus\n[00:04.00]chorus";
    let source = vec![
        resolve_folium_source_lyrics_result(&json!({"wordByWord":{"format":"qrc","text":qrc,"translationText":qtrans}})),
        resolve_folium_source_lyrics_result(&json!({"main":{"format":"lrc","text":lrc,"translationText":tlrc},"isPureMusic":true})),
        resolve_folium_source_lyrics_result(&json!({"main":{"format":"lrc","text":""},"wordByWord":{"format":"bad","text":"x"}})),
    ];
    close(&json!(source), &fixture["source"]);
}
