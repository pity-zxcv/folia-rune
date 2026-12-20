use folia_mods::{
    FoliumSongRefPool, from_folium_lines, to_folium_lines, to_folium_playback_failure_reason, to_folium_song,
    to_folium_song_from_meta, to_folium_theme,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/folium-dto-fixture.json")).expect("fixture")
}

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64)))
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect()),
        _ => value.clone(),
    }
}

fn assert_json_close(actual: &Value, expected: &Value) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().expect("number");
            let b = b.as_f64().expect("number");
            assert!((a - b).abs() < 1e-12, "{actual} != {expected}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{actual} != {expected}");
            for (a, b) in a.iter().zip(b) {
                assert_json_close(a, b);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len(), "{actual} != {expected}");
            for (key, a) in a {
                assert_json_close(a, b.get(key).unwrap_or(&Value::Null));
            }
        }
        _ => assert_eq!(actual, expected),
    }
}

fn syllable() -> Value {
    json!({"text":"he","startTime":0,"endTime":0.2,"endsWithSpace":true,"ruby":[{"text":"r","startTime":0,"endTime":0.1}],"obscene":false,"emptyBeat":1})
}
fn word() -> Value {
    json!({"text":"hello","startTime":0,"endTime":0.45,"syllables":[syllable()]})
}
fn alternate() -> Value {
    json!({"role":"translation","language":"en","text":"alt","syllables":[syllable()]})
}
fn vocal() -> Value {
    json!({"text":"back","startTime":0.1,"endTime":0.4,"words":[word()],"agentId":"a","translation":"bt","romanization":"br","alternateTexts":[alternate()]})
}
fn original_lines() -> Value {
    json!([
        {"words":[word()],"startTime":0,"endTime":0.5,"fullText":"hello","translation":"tr","romanization":"ro","alternateTexts":[alternate()],"id":"lineid","agentId":"agent","songPart":"verse","blockIndex":2,"isChorus":false,"chorusEffect":"bars","backgroundVocals":[vocal()],"wordSegments":["hello"]},
        {"words":[{"text":"x","startTime":1,"endTime":1.05}],"startTime":1,"endTime":1.05,"isChorus":true,"chorusOrigin":"ranges","backgroundVocal":vocal()},
    ])
}

fn valid_new() -> Value {
    json!({
        "fullText":"new words","startTime":2,"endTime":2.3,
        "words":[{"text":"new","startTime":2,"endTime":2.1,"syllables":[syllable()]},{"text":"","startTime":2,"endTime":2.1},{"text":"words","startTime":2.1,"endTime":2.3}],
        "translation":"tr","romanization":"ro","alternateTexts":[alternate(),{"role":2,"text":"bad"}],"id":"id","agentId":"agent","songPart":"chorus","blockIndex":1,
        "isChorus":true,"chorusEffect":"beams","backgroundVocals":[vocal()],"wordSegments":["new ","words"],"chorusEffectBad":"drop","renderHints":{"evil":true},
    })
}

fn invalid_segments() -> Value {
    let mut value = valid_new();
    let object = value.as_object_mut().expect("object");
    object.insert("fullText".to_owned(), json!("abc"));
    object.insert("startTime".to_owned(), json!(3));
    object.insert("endTime".to_owned(), json!(3.2));
    object.insert("wordSegments".to_owned(), json!(["x"]));
    object.insert("isChorus".to_owned(), json!(false));
    object.insert("chorusEffect".to_owned(), json!("bad"));
    value
}

#[test]
fn folium_dto_matches_upstream_fixture() {
    let fixture = fixture();
    let original = original_lines();
    let projected = to_folium_lines(Some(&original));
    assert_json_close(&projected, &fixture["lines"]);
    assert_eq!(json!([to_folium_lines(None), to_folium_lines(Some(&json!([])))]), fixture["linesEmpty"]);

    let themes = vec![
        to_folium_theme(None, true),
        to_folium_theme(Some(&json!({"name":"n","backgroundColor":"bg","primaryColor":"p","accentColor":"a","secondaryColor":"s","fontStyle":"serif","fontFamily":"","fontFamilyStack":[],"fontWeight":500,"animationIntensity":"low","wordColors":[{"word":"x","color":"red"}],"lyricsIcons":[],"provider":"","description":"","extra":"drop"})), false),
        to_folium_theme(Some(&json!({"fontFamily":"Font","fontFamilyStack":["A"],"lyricsIcons":["i"],"provider":"p","description":"d","wordColors":[]})), true),
    ];
    assert_json_close(&json!(themes), &fixture["theme"]);

    let mut pool = FoliumSongRefPool::default();
    let songs = vec![
        to_folium_song(Some(&json!({"id":123,"name":"Song","artists":[{"name":"A"},{"name":""},null,{"name":"B"}],"album":{"name":"Al"},"providerId":"kugou"})), &mut pool),
        to_folium_song(Some(&json!({"id":"l","name":"Local","artists":[],"isLocal":true,"localRef":{"songId":"ls"}})), &mut pool),
        to_folium_song(Some(&json!({"id":"st","name":"Stage","artists":[{}],"isStage":true})), &mut pool),
        to_folium_song(Some(&json!({"id":null,"name":"X","artists":null,"sourceRef":{"kind":"navidrome","mediaId":"n"}})), &mut pool),
        to_folium_song(None, &mut pool),
    ];
    assert_json_close(&json!(songs), &fixture["songs"]);
    assert_eq!(folia_mods::FOLIUM_SONG_REF_PREFIX, fixture["refPrefix"].as_str().expect("prefix"));
    assert_eq!(
        json!([to_folium_song_from_meta(Some("T"), Some("A"), Some("Al")), to_folium_song_from_meta(Some(""), Some(""), None), to_folium_song_from_meta(None, Some("A"), None)]),
        fixture["songMeta"]
    );
    let reasons = [
        "sign-in-needed", "account-refused", "subscription-required", "purchase-required", "entitlement-required", "preview-only", "region-restricted", "not-public",
        "taken-down", "unreachable", "local-service-stopped", "retry-later", "not-configured", "no-audio", "audio-unplayable", "refused", "unknown", "nonsense",
    ];
    let mut mapped: Vec<Value> = reasons.iter().map(|reason| json!(to_folium_playback_failure_reason(Some(reason)))).collect();
    mapped.push(json!(to_folium_playback_failure_reason(None)));
    mapped.push(json!(to_folium_playback_failure_reason(None)));
    assert_eq!(json!(mapped), fixture["failureReasons"]);

    let next = json!([projected[0].clone(), valid_new(), {"fullText":"bad","startTime":"x","endTime":3}, invalid_segments()]);
    let converted = from_folium_lines(&original, &projected, &next);
    assert_eq!(converted.as_array().expect("lines").len(), fixture["fromLines"]["count"].as_u64().expect("count") as usize);
    assert_eq!(converted[0], original[0]);
    assert_json_close(&converted, &fixture["fromLines"]["converted"]);
    assert_eq!(from_folium_lines(&original, &projected, &json!([])), fixture["fromEmpty"]);
}
