use folia_mods::{derive_folium_source_capabilities_with, derive_folium_source_declaration, read_folium_source_parts_with};
use serde_json::{Value, json};

fn is_fn(value: &Value, member: &str) -> bool {
    value.get(member) == Some(&Value::Bool(true))
}
fn summarize(parts: &folia_mods::FoliumSourceParts) -> Value {
    json!({"keys":parts.parts.keys().cloned().collect::<Vec<_>>() ,"custom":parts.custom.iter().map(|(key,_)|key).collect::<Vec<_>>() ,"routes":parts.routes})
}

#[test]
fn source_parts_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-parts-fixture.json")).expect("fixture");
    let f = Value::Bool(true);
    let capabilities = json!({
        "search@1":{"access":"account","searchSongs":f,"getSongDetail":f},
        "songs@1":{"access":"account","metadataMatch":true,"getSongDetail":f},
        "playback.audio@1":{"getAudio":f},
        "playback.external@2":{"launch":f},
        "playback.surface@1":{"mount":f},
        "lyrics@1":{"access":"account","crossSource":{"linesOnly":true},"getLyrics":f},
        "auth@1":{"backend":"cookie","getAccount":f},
        "catalog@1":{"getPlaylistTracks":f,"getAlbumTracks":f,"getArtistDetail":f},
        "recommendations@1":{"personalFmModes":true,"getRecommendations":f,"getHistoryDates":f,"getDailyStyleGroups":f,"getRecommendationPreferences":f,"saveRecommendationPreferences":f},
        "mutations@1":{"subscribePlaylist":f,"updatePlaylistTracks":f,"likeSong":f},
        "library@1":{"getUserAlbums":f},
        "reports@1":{"reportPlay":f},
        "explore@1":{"getExploreFeed":f},
        "covers@1":{"hosts":["example.com"],"sized":f,"identity":f},
        "raw@1":{"request":f},
        "x.demo.cap@1":{"anything":true},
        "x.other.cap@1":{"no":true},
        "x.bad":{"no":true},
        "unknown@1":{},
        "search@99":{},
        "auth@1x":{}
    });
    let mut warnings = Vec::new();
    let parts = read_folium_source_parts_with("demo", &capabilities, |message| warnings.push(message), is_fn);
    assert_eq!(summarize(&parts), fixture["parts"]);
    assert_eq!(json!(warnings), fixture["warnings"]);
    assert_eq!(derive_folium_source_capabilities_with(&parts, is_fn), fixture["capabilities"]);
    assert_eq!(derive_folium_source_declaration(&parts, true), fixture["declaration"]);
    assert_eq!(derive_folium_source_declaration(&parts, false), fixture["declarationNoAvailability"]);

    let sparse_caps = json!({
        "search@1":{"access":"anonymous","searchSongs":f},
        "songs@1":{"access":"anonymous","metadataMatch":true,"getSongDetail":f},
        "lyrics@1":{"access":"weird","crossSource":{"linesOnly":false},"getLyrics":f},
        "auth@1":{"getAccount":f},
        "catalog@1":{},
        "mutations@1":null
    });
    let mut sparse_warnings = Vec::new();
    let sparse = read_folium_source_parts_with("demo", &sparse_caps, |message| sparse_warnings.push(message), is_fn);
    assert_eq!(summarize(&sparse), fixture["sparse"]);
    assert_eq!(json!(sparse_warnings), fixture["sparseWarnings"]);
    assert_eq!(derive_folium_source_capabilities_with(&sparse, is_fn), fixture["sparseCapabilities"]);
    assert_eq!(derive_folium_source_declaration(&sparse, false), fixture["sparseDeclaration"]);

    let playback = json!({"play":f,"pause":f,"resume":f,"seek":f,"getStatus":f,"isStatusForSong":f});
    let mut surface = playback.as_object().unwrap().clone();
    surface.insert("mount".into(), f.clone());
    let complete_caps = json!({
        "songs@1":{"access":"account","metadataMatch":true,"getSong":f},
        "playback.audio@1":{"getAudioSource":f},
        "playback.external@1":playback,
        "playback.surface@1":surface,
        "auth@1":{"getLoginStatus":f,"logout":f},
        "library@1":{"getUserPlaylists":f,"getUserAlbums":f},
        "reports@1":{"report":f},
        "explore@1":{"getFeed":f},
        "raw@1":{"backend":"x","reservedParams":[],"describeEndpoint":f,"request":f}
    });
    let mut complete_warnings = Vec::new();
    let complete = read_folium_source_parts_with("demo", &complete_caps, |message| complete_warnings.push(message), is_fn);
    assert_eq!(summarize(&complete), fixture["complete"]);
    assert_eq!(json!(complete_warnings), fixture["completeWarnings"]);
    assert_eq!(derive_folium_source_capabilities_with(&complete, is_fn), fixture["completeCapabilities"]);
    assert_eq!(derive_folium_source_declaration(&complete, false), fixture["completeDeclaration"]);
    let mut with_search = complete.clone();
    with_search.parts.insert("search".into(), json!({"access":"anonymous"}));
    assert_eq!(derive_folium_source_declaration(&with_search, false), fixture["completeDeclarationWithSearch"]);
}
