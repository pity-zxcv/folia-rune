//! Fixture tests for the theme cache core, replicating upstream `test/unit/cache/themeCache.test.ts`
//! and `test/unit/sync/syncFingerprint.test.ts` vectors verbatim. The cache itself is a scripted
//! in-memory key-value store standing in for upstream's IndexedDB.

use std::collections::HashMap;

use folia_ai::theme_cache::{
    CachedThemeState, Effect, cached_theme_state, cached_theme_state_for_song,
    create_song_sync_fingerprint, create_song_sync_fingerprint_candidates, fallback_ai_dual_theme,
    last_dual_theme, last_legacy_theme, normalize_theme_hex_color, playback_song_key, sanitize_dual_theme,
    sanitize_theme,
};
use serde_json::{Value, json};

fn store(entries: &[(&str, Value)]) -> impl Fn(&str) -> Option<Value> + use<> {
    let map: HashMap<String, Value> =
        entries.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<HashMap<_, _>>();
    move |key: &str| map.get(key).cloned()
}


fn legacy_theme() -> Value {
    json!({
        "name": "Legacy Theme",
        "backgroundColor": "#111111",
        "primaryColor": "#ffffff",
        "accentColor": "#ff6600",
        "secondaryColor": "#999999",
        "fontStyle": "sans",
        "animationIntensity": "normal",
    })
}

fn dual_theme() -> Value {
    let legacy = legacy_theme();
    let mut light = legacy.clone();
    light.as_object_mut().unwrap().insert("name".to_owned(), json!("Light Theme"));
    light.as_object_mut().unwrap().insert("backgroundColor".to_owned(), json!("#ffffff"));
    light.as_object_mut().unwrap().insert("primaryColor".to_owned(), json!("#111111"));
    let mut dark = legacy;
    dark.as_object_mut().unwrap().insert("name".to_owned(), json!("Dark Theme"));
    json!({ "light": light, "dark": dark })
}

#[test]
fn prefers_dual_themes_over_legacy_entries() {
    let dual = dual_theme();
    let get = store(&[("dual_theme_42", dual.clone())]);
    let expected = sanitize_dual_theme(&dual);
    assert_eq!(cached_theme_state("42", &get), CachedThemeState::Dual(expected));
}

#[test]
fn falls_back_to_legacy_when_dual_is_missing() {
    let legacy = legacy_theme();
    let get = store(&[("theme_7", legacy.clone())]);
    let fallback = fallback_ai_dual_theme();
    let expected = sanitize_theme(&legacy, fallback.get("dark").unwrap());
    match cached_theme_state("7", &get) {
        CachedThemeState::Legacy(theme) => assert_eq!(theme, expected),
        other => panic!("expected legacy, got {other:?}"),
    }
    assert_eq!(cached_theme_state("9", &store(&[])), CachedThemeState::None);
}

#[test]
fn last_dual_theme_reads_its_own_key() {
    let dual = dual_theme();
    let get = store(&[("last_dual_theme", dual.clone())]);
    assert_eq!(last_dual_theme(&get), Some(sanitize_dual_theme(&dual)));
}

#[test]
fn sanitizes_malformed_cached_ai_colors_before_returning() {
    let mut light = dual_theme().get("light").unwrap().clone();
    let light_map = light.as_object_mut().unwrap();
    light_map.insert("accentColor".to_owned(), json!("#e9b11"));
    light_map.insert(
        "wordColors".to_owned(),
        json!([
            { "word": "rain", "color": "#12" },
            { "word": "", "color": "#ffffff" },
            { "word": "sky", "color": "#abc" },
        ]),
    );
    light_map.insert("lyricsIcons".to_owned(), json!(["Moon", null, ""]));
    let mut dark = dual_theme().get("dark").unwrap().clone();
    dark.as_object_mut().unwrap().insert("backgroundColor".to_owned(), json!("blue"));
    dark.as_object_mut().unwrap().insert("primaryColor".to_owned(), json!("#DEF"));

    let get = store(&[("last_dual_theme", json!({ "light": light, "dark": dark }))]);
    let cached = last_dual_theme(&get).unwrap();
    let fallback = fallback_ai_dual_theme();
    assert_eq!(
        cached.pointer("/light/accentColor"),
        Some(fallback.pointer("/light/accentColor").unwrap()).map(|v| v as &Value)
    );
    assert_eq!(
        cached.get("light").unwrap().get("wordColors").unwrap(),
        &json!([
            { "word": "rain", "color": fallback.pointer("/light/accentColor").unwrap() },
            { "word": "sky", "color": "#aabbcc" },
        ])
    );
    assert_eq!(cached.pointer("/light/lyricsIcons"), Some(&json!(["Moon"])));
    assert_eq!(cached.pointer("/dark/backgroundColor"), fallback.pointer("/dark/backgroundColor"));
    assert_eq!(cached.pointer("/dark/primaryColor"), Some(&json!("#ddeeff")));
}

#[test]
fn normalizes_invalid_colors_without_trusting_malformed_fallbacks() {
    assert_eq!(normalize_theme_hex_color(&json!("#ABC"), "#000000", "#ffffff"), "#aabbcc");
    assert_eq!(normalize_theme_hex_color(&json!("#e9b11"), "#12345", "#ffffff"), "#ffffff");
    assert_eq!(normalize_theme_hex_color(&json!("#e9b11"), "#12345", "#111827"), "#111827");
}

#[test]
fn sanitizes_malformed_legacy_themes() {
    let mut legacy = legacy_theme();
    let map = legacy.as_object_mut().unwrap();
    map.insert("secondaryColor".to_owned(), json!("#12345"));
    map.insert("wordColors".to_owned(), json!([{ "word": "glow", "color": "orange" }]));

    let get = store(&[("last_theme", legacy)]);
    let cached = last_legacy_theme(&get).unwrap();
    let fallback = fallback_ai_dual_theme();
    assert_eq!(cached.get("secondaryColor"), fallback.pointer("/dark/secondaryColor"));
    assert_eq!(cached.get("wordColors"), Some(&json!([{ "word": "glow", "color": "#ff6600" }])));
}

#[test]
fn preserves_fallback_optional_arrays_when_input_omits_them() {
    let mut fallback = legacy_theme();
    let map = fallback.as_object_mut().unwrap();
    map.insert("wordColors".to_owned(), json!([{ "word": "keep", "color": "#123456" }]));
    map.insert("lyricsIcons".to_owned(), json!(["Sparkles"]));

    let mut partial = legacy_theme();
    partial.as_object_mut().unwrap().insert("name".to_owned(), json!("Partial Edit"));
    let sanitized = sanitize_theme(&partial, &fallback);
    assert_eq!(sanitized.get("name"), Some(&json!("Partial Edit")));
    assert_eq!(sanitized.get("wordColors"), Some(&json!([{ "word": "keep", "color": "#123456" }])));
    assert_eq!(sanitized.get("lyricsIcons"), Some(&json!(["Sparkles"])));
}

/* ---------- sync fingerprints ---------- */

fn base_song() -> Value {
    json!({
        "id": 123,
        "name": " Bad   Apple ",
        "artists": [{ "id": 1, "name": "Nomico" }],
        "album": { "id": 2, "name": "Lovelight" },
        "durationMs": 219321,
    })
}

#[test]
fn uses_stable_netease_song_ids_when_available() {
    assert_eq!(create_song_sync_fingerprint(&base_song()), Some("netease:id:123".to_owned()));
}

#[test]
fn uses_source_kinds_to_avoid_cross_source_collisions() {
    let local = json!({
        "id": 123,
        "name": " Bad   Apple ",
        "artists": [{ "id": 1, "name": "Nomico" }],
        "album": { "id": 2, "name": "Lovelight" },
        "durationMs": 219321,
        "isLocal": true,
        "localRef": { "songId": "local-1" },
        "sourceRef": { "kind": "local", "mediaId": "local-1" },
    });
    let navidrome = json!({
        "id": 123,
        "name": " Bad   Apple ",
        "artists": [{ "id": 1, "name": "Nomico" }],
        "album": { "id": 2, "name": "Lovelight" },
        "durationMs": 219321,
        "isNavidrome": true,
        "sourceRef": { "kind": "navidrome", "mediaId": "navidrome-1" },
        "navidromeData": { "title": "Bad Apple", "artist": "Nomico", "durationMs": 219321 },
    });
    assert_eq!(create_song_sync_fingerprint(&local), Some("local|bad apple|nomico|220".to_owned()));
    assert_eq!(create_song_sync_fingerprint(&navidrome), Some("navidrome|bad apple|nomico|220".to_owned()));
}

#[test]
fn keeps_metadata_candidates_for_old_netease_sync_keys() {
    assert_eq!(
        create_song_sync_fingerprint_candidates(&base_song()),
        vec!["netease:id:123".to_owned(), "netease|bad apple|nomico|220".to_owned()]
    );
}

/* ---------- the full read path ---------- */

#[test]
fn playback_keys_are_source_aware() {
    assert_eq!(playback_song_key(&base_song()), "online:netease:123");
    let local = json!({ "id": 9, "isLocal": true, "localRef": { "songId": "local-1" } });
    assert_eq!(playback_song_key(&local), "local:local-1");
    let qq = json!({ "id": "abc", "providerId": "qq" });
    assert_eq!(playback_song_key(&qq), "online:qq:abc");
}

#[test]
fn registry_fingerprints_win_over_local_keys() {
    let song = base_song();
    let synced = dual_theme();
    let registry: HashMap<String, String> =
        [("netease:id:123".to_owned(), "dual_theme_synced-key".to_owned())].into_iter().collect();
    let get = store(&[("dual_theme_synced-key", synced.clone())]);
    let (state, effects) = cached_theme_state_for_song(&song, &registry, &get);
    assert_eq!(state, CachedThemeState::Dual(sanitize_dual_theme(&synced)));
    assert!(effects.is_empty(), "a registry hit registers nothing");
}

#[test]
fn local_dual_themes_register_for_sync_and_legacy_ids_migrate_forward() {
    let song = base_song();
    let registry = HashMap::new();
    // A dual theme stored under the source-aware key wins and registers itself.
    let dual = dual_theme();
    let get = store(&[("dual_theme_online:netease:123", dual.clone())]);
    let (state, effects) = cached_theme_state_for_song(&song, &registry, &get);
    assert!(matches!(state, CachedThemeState::Dual(_)));
    assert_eq!(effects, vec![Effect::RegisterThemeSync { source: "manual" }]);

    // A theme stored only under the bare legacy id is copied forward to the source-aware key.
    let legacy = legacy_theme();
    let get = store(&[("theme_123", legacy)]);
    let (state, effects) = cached_theme_state_for_song(&song, &registry, &get);
    assert!(matches!(state, CachedThemeState::Legacy(_)));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::PutCache { key, .. } => assert_eq!(key, "theme_online:netease:123"),
        other => panic!("expected a migration copy, got {other:?}"),
    }

    // A dual under the bare id migrates as dual and registers.
    let dual = dual_theme();
    let get = store(&[("dual_theme_123", dual)]);
    let (state, effects) = cached_theme_state_for_song(&song, &registry, &get);
    assert!(matches!(state, CachedThemeState::Dual(_)));
    assert_eq!(
        effects.iter().map(|e| match e {
            Effect::PutCache { key, .. } => key.as_str(),
            Effect::RegisterThemeSync { .. } => "register",
        }).collect::<Vec<_>>(),
        vec!["dual_theme_online:netease:123", "register"]
    );

    // Nothing anywhere: none, no effects.
    let (state, effects) = cached_theme_state_for_song(&song, &registry, &store(&[]));
    assert_eq!(state, CachedThemeState::None);
    assert!(effects.is_empty());
}
