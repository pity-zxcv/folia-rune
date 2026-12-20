use folia_mods::{
    FOLIUM_OLD_CLIENT_NAMES, FoliumOldNameStore, folium_old_name_advice, folium_old_name_pattern_matches,
    folium_old_registry_names_json,
};
use serde_json::{Value, json};

#[test]
fn folium_old_names_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/oldnames-fixture.json")).expect("fixture");
    let samples = json!({
        "subscribe":["ctx.subscribe(x)","ctx?.subscribe(x)","ctx.onChange(x)"],
        "currentTime":["ctx.currentTime","ctx?.currentTime","ctx.playbackTime"],
        "clockOn":["currentTime.on(x)","currentTime?.on(x)","other.on(x)"],
        "onTime":["ctx.onTime(x)","ctx?.onTime(x)","ctx.onLyricTime(x)"],
        "params":["x.params.get()","x.params?.schema()","params.get()"],
        "settingsSubscribe":["params.subscribe(x)","params?.subscribe(x)","settings.subscribe(x)"],
        "controlButtons":["registries.controlButtons","registries?.controlButtons","registries.progressButtons"],
        "tuningParams":["tunings.register({ params: {} })","tunings.register({ settings: {} })"],
        "controlButtonMount":["data-folium-kind=\"control-button\"","data-folium-kind=\"progress-button\""],
        "internals":["folium.internals","folium?.internals","internals"],
        "lyricsLrc":["anything"],
        "unknownEvent":["anything"],
    });
    let rows: Vec<_> = FOLIUM_OLD_CLIENT_NAMES
        .iter()
        .map(|row| {
            let matches: Vec<Value> = samples[row.key]
                .as_array()
                .expect("samples")
                .iter()
                .map(|text| {
                    folium_old_name_pattern_matches(row, text.as_str().expect("text")).map_or(Value::Null, Value::Bool)
                })
                .collect();
            json!({
                "key":row.key,
                "old":row.old,
                "now":row.now,
                "adviceText":folium_old_name_advice(row.now,row.advice),
                "inStrings":if row.in_strings { Value::Bool(true) } else { Value::Null },
                "matches":matches,
            })
        })
        .collect();
    assert_eq!(json!(rows), fixture["rows"]);
    assert_eq!(folium_old_registry_names_json(), fixture["registry"]);

    let mut store = FoliumOldNameStore::default();
    let mut sequence = Vec::new();
    store.note("a", "one");
    sequence.push(store.by_mod_json());
    store.note("a", "two");
    sequence.push(store.by_mod_json());
    store.note("b", "other");
    sequence.push(store.by_mod_json());
    store.clear("a");
    sequence.push(store.by_mod_json());
    store.clear("missing");
    sequence.push(store.by_mod_json());
    let first = store.say_once("m", &FOLIUM_OLD_CLIENT_NAMES[0]);
    let second = store.say_once("m", &FOLIUM_OLD_CLIENT_NAMES[0]);
    assert!(first.is_some());
    assert!(second.is_none());
    sequence.push(json!({
        "afterSay":store.by_mod_json(),
        "warnings":[[format!("[Folium:m] {}",first.expect("first warning"))]],
    }));
    assert_eq!(json!(sequence), fixture["sequence"]);
}
