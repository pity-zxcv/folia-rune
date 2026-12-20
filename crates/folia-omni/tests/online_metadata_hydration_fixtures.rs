use folia_omni::OnlineSongMetadataHydration;
use serde_json::{Value, json};

fn online(id: &str, album_name: &str, extra_album: bool) -> Value {
    let album = if extra_album {
        json!({"id":format!("album-{id}"),"name":album_name,"extra":"kept"})
    } else {
        json!({"id":format!("album-{id}"),"name":album_name})
    };
    json!({
        "id":id,
        "name":format!("song-{id}"),
        "album":album,
        "sourceRef":{"kind":"online","providerId":"netease","mediaId":id}
    })
}

fn song_or_null(song: &Option<Value>) -> Value {
    song.clone().unwrap_or(Value::Null)
}

#[test]
fn online_metadata_hydration_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-hydration-fixture.json")).unwrap();
    let mut hydration = OnlineSongMetadataHydration::default();
    let mut current = None;
    let mut calls = Vec::new();
    let mut rows = Vec::new();
    let mut row = |label: &str, current: &Option<Value>, calls: &[Value]| {
        rows.push(json!([label, song_or_null(current), calls]));
    };
    row("initial-null", &current, &calls);

    let a = {
        let mut song = online("a", "old", true);
        song["artist"] = json!("old-artist");
        song
    };
    current = Some(a.clone());
    let (generation_a, key_a) = hydration.begin_effect(current.as_ref(), true).unwrap();
    calls.push(json!("a"));
    row("song-a-requested", &current, &calls);

    let mut resolved_a = a.clone();
    resolved_a["album"] = json!({"id":"album-a","name":"new"});
    resolved_a["artist"] = json!("new-artist");
    resolved_a["hydrated"] = json!(true);
    current = hydration.resolve_success(generation_a, &key_a, current.as_ref(), &a, &resolved_a, false);
    row("song-a-resolved", &current, &calls);

    assert!(hydration.begin_effect(current.as_ref(), true).is_none());
    row("same-key-no-repeat", &current, &calls);

    let b = online("b", "album-b", false);
    current = Some(b.clone());
    let (generation_b, key_b) = hydration.begin_effect(current.as_ref(), true).unwrap();
    calls.push(json!("b"));
    row("song-b-requested", &current, &calls);

    let c = online("c", "album-c", false);
    current = Some(c.clone());
    let (_generation_c, _key_c) = hydration.begin_effect(current.as_ref(), true).unwrap();
    calls.push(json!("c"));
    row("song-c-supersedes-b", &current, &calls);

    let mut stale_b = b.clone();
    stale_b["hydrated"] = json!("stale-b");
    assert!(hydration.resolve_success(generation_b, &key_b, current.as_ref(), &b, &stale_b, false).is_none());
    row("stale-b-ignored", &current, &calls);

    current = Some(online("d", "album-d", false));
    assert!(hydration.begin_effect(current.as_ref(), false).is_none());
    row("uncatalogable-d", &current, &calls);

    assert_eq!(json!(rows), fixture);
}
