use folia_omni::{
    get_online_lyrics_source_label, mark_online_lyrics_pure_music, resolve_online_lyrics,
    resolve_online_lyrics_pure_music,
};
use serde_json::{Value, json};

fn states() -> Value {
    let online = json!({"lines":[{"fullText":"online"}]});
    let imported = json!({"lines":[{"fullText":"imported"}]});
    json!({
        "missing": null,
        "undefined": null,
        "empty": {},
        "online-override": {"lyricsSource":"online","hasOnlineOverride":true,"onlineOverrideLyrics":online},
        "online-null-override": {"lyricsSource":"online","hasOnlineOverride":true,"onlineOverrideLyrics":null},
        "online-no-override": {"lyricsSource":"online","hasOnlineOverride":false,"onlineOverrideLyrics":online},
        "imported": {"lyricsSource":"imported","importedLyrics":imported,"hasOnlineOverride":true,"onlineOverrideLyrics":online},
        "imported-null": {"lyricsSource":"imported","importedLyrics":null,"hasOnlineOverride":true,"onlineOverrideLyrics":online}
    })
}

fn state<'a>(states: &'a Value, name: &str) -> Option<&'a Value> {
    states.get(name).filter(|value| !value.is_null())
}

#[test]
fn online_lyrics_state_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-lyrics-state-fixture.json")).unwrap();
    let states = states();
    let fallback = json!({"lines":[{"fullText":"fallback"}]});
    for row in fixture["resolve"].as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        assert_eq!(resolve_online_lyrics(state(&states, name), Some(&fallback)), row[1], "resolve {name}");
    }
    for row in fixture["resolveNoFallback"].as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        assert_eq!(resolve_online_lyrics(state(&states, name), None), row[1], "resolve-none {name}");
    }
    for row in fixture["labels"].as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        assert_eq!(get_online_lyrics_source_label(state(&states, name)), row[1].as_str().unwrap(), "label {name}");
    }
    for row in fixture["pure"].as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        let (input, text) = match name {
            "online-true" => (Some(json!({"lyricsSource":"online","matchedIsPureMusic":true})), "anything"),
            "online-false" => (Some(json!({"lyricsSource":"online","matchedIsPureMusic":false})), "纯音乐，请欣赏"),
            "imported-true" => (Some(json!({"lyricsSource":"imported","matchedIsPureMusic":true})), "纯音乐，请欣赏"),
            "online-missing" => (Some(json!({"lyricsSource":"online"})), "纯音乐，请欣赏"),
            "online-missing-real" => (Some(json!({"lyricsSource":"online"})), "real lyric text"),
            _ => (None, "纯音乐，请欣赏"),
        };
        let actual = resolve_online_lyrics_pure_music(input.as_ref(), text, |text| text == "纯音乐，请欣赏");
        assert_eq!(actual, row[1].as_bool().unwrap(), "pure {name}");
    }
    for row in fixture["mark"].as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        let input = match name {
            "missing" => None,
            "empty" => Some(json!({})),
            "imported" => Some(
                json!({"lyricsSource":"imported","importedLyrics":{"lines":[{"fullText":"imported"}]},"importedLyricsName":"mine.lrc","extra":1}),
            ),
            _ => Some(
                json!({"lyricsSource":"online","onlineOverrideLyrics":{"lines":[{"fullText":"online"}]},"matchedSongId":"x"}),
            ),
        };
        assert_eq!(mark_online_lyrics_pure_music(input.as_ref()), row[1], "mark {name}");
    }
}
