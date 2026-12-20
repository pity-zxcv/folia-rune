use folia_core::{
    LocalLyricSearchAsk, LocalLyricSearchStopState, apply_stored_lyric_search_misses, has_stopping_lyric_search_misses,
    is_lyric_search_stopped_for, local_lyric_search_inputs, lyric_search_misses_for, next_lyric_search_misses,
};
use serde_json::{Value, json};

fn normalize(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.iter().map(normalize).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize(value))).collect())
        }
        Value::Number(number) => number
            .as_f64()
            .filter(|number| number.fract() == 0.0 && *number >= 0.0 && *number <= u64::MAX as f64)
            .map(|number| json!(number as u64))
            .unwrap_or_else(|| value.clone()),
        _ => value.clone(),
    }
}

fn song(misses: Value) -> Value {
    if misses.is_null() { json!({"lyricSearchMisses":null}) } else { json!({"lyricSearchMisses":misses}) }
}

#[test]
fn local_lyric_search_stop_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/local-lyric-stop-fixture.json")).unwrap();
    let context = json!({"title":"T","artist":"A","album":"Al","durationMs":1000,"metadataCandidate":{"source":"netease","songId":42}});
    let inputs = local_lyric_search_inputs(&context, &json!({"fileSignature":"sig"}));
    assert_eq!(inputs, fixture["inputs"].as_str().unwrap());
    let no_candidate_context =
        json!({"title":"T","artist":"A","album":"Al","durationMs":1000,"metadataCandidate":null});
    assert_eq!(
        local_lyric_search_inputs(&no_candidate_context, &json!({})),
        fixture["inputsNoCandidate"].as_str().unwrap()
    );
    let ask = LocalLyricSearchAsk { inputs: inputs.clone(), sources: vec!["a".into(), "b".into()], best_lyric: false };
    let valid = json!({"inputs":inputs,"count":1,"sources":["a","b"],"bestLyric":false,"at":1000});
    let rows = vec![
        json!([
            "malformed-null",
            lyric_search_misses_for(&song(Value::Null), &ask),
            has_stopping_lyric_search_misses(&song(Value::Null))
        ]),
        json!([
            "malformed-count",
            lyric_search_misses_for(
                &song(json!({"inputs":inputs,"count":1.5,"sources":["a","b"],"bestLyric":false,"at":1000})),
                &ask
            ),
            has_stopping_lyric_search_misses(&song(
                json!({"inputs":inputs,"count":2,"sources":["a","b"],"bestLyric":false,"at":1000})
            ))
        ]),
        json!([
            "same",
            lyric_search_misses_for(&song(valid.clone()), &ask),
            is_lyric_search_stopped_for(
                &song(json!({"inputs":inputs,"count":2,"sources":["a","b"],"bestLyric":false,"at":1000})),
                &ask
            )
        ]),
        json!([
            "changed-input",
            lyric_search_misses_for(
                &song(valid.clone()),
                &LocalLyricSearchAsk { inputs: "other".into(), ..ask.clone() }
            ),
            0
        ]),
        json!([
            "source-added",
            lyric_search_misses_for(
                &song(valid.clone()),
                &LocalLyricSearchAsk { sources: vec!["a".into(), "b".into(), "c".into()], ..ask.clone() }
            ),
            0
        ]),
        json!([
            "source-removed",
            lyric_search_misses_for(
                &song(valid.clone()),
                &LocalLyricSearchAsk { sources: vec!["a".into()], ..ask.clone() }
            ),
            0
        ]),
        json!([
            "best-on",
            lyric_search_misses_for(&song(valid.clone()), &LocalLyricSearchAsk { best_lyric: true, ..ask.clone() }),
            0
        ]),
        json!([
            "best-off-against-on",
            lyric_search_misses_for(
                &song(json!({"inputs":inputs,"count":1,"sources":["a","b"],"bestLyric":true,"at":1000})),
                &ask
            ),
            0
        ]),
        json!([
            "legacy-no-sources",
            lyric_search_misses_for(
                &song(json!({"inputs":inputs,"count":2})),
                &LocalLyricSearchAsk { sources: vec!["z".into()], best_lyric: true, ..ask.clone() }
            ),
            0
        ]),
    ];
    assert_eq!(json!(rows), fixture["rows"]);

    let next_rows = vec![
        json!(["first", next_lyric_search_misses(&song(Value::Null), &ask, 1000.0)]),
        json!([
            "second-after-gap",
            next_lyric_search_misses(&song(valid.clone()), &ask, 1000.0 + 30.0 * 60.0 * 1000.0)
        ]),
        json!([
            "inside-gap",
            next_lyric_search_misses(&song(valid.clone()), &ask, 1000.0 + 30.0 * 60.0 * 1000.0 - 1.0)
        ]),
        json!(["clock-back", next_lyric_search_misses(&song(valid.clone()), &ask, 500.0)]),
        json!([
            "changed-input",
            next_lyric_search_misses(
                &song(valid.clone()),
                &LocalLyricSearchAsk { inputs: "other".into(), ..ask.clone() },
                1001.0
            )
        ]),
    ];
    assert_eq!(normalize(&json!(next_rows)), normalize(&fixture["nextRows"]));

    let mut copies = vec![
        json!({"id":"one","lyricSearchMisses":{"inputs":"old","count":1},"keep":true}),
        json!({"id":"two","lyricSearchMisses":{"inputs":"old","count":1},"keep":true}),
        json!({"id":"three","keep":true}),
    ];
    apply_stored_lyric_search_misses(
        &mut copies,
        &[json!({"id":"one","lyricSearchMisses":valid}), json!({"id":"two"})],
    );
    assert_eq!(normalize(&json!(copies)), normalize(&fixture["copies"]));

    let mut state = LocalLyricSearchStopState::default();
    let mut epochs = vec![state.clear_epoch_of("x")];
    state.note_songs_cleared(&["x".into()]);
    epochs.extend([state.clear_epoch_of("x"), state.clear_epoch_of("y")]);
    state.note_songs_cleared(&["y".into()]);
    epochs.extend([state.clear_epoch_of("x"), state.clear_epoch_of("y")]);
    assert_eq!(json!(epochs), fixture["epochs"]);
}

struct FakeSongStore {
    songs: std::collections::BTreeMap<String, Value>,
    order: Vec<String>,
    events: Vec<Value>,
}

impl FakeSongStore {
    fn insert_initial(&mut self, song: Value) {
        let id = song["id"].as_str().unwrap().to_owned();
        if !self.songs.contains_key(&id) {
            self.order.push(id.clone());
        }
        self.songs.insert(id, song);
    }
}

impl folia_core::LocalLyricSearchSongStore for FakeSongStore {
    fn get_song(&mut self, song_id: &str) -> Option<Value> {
        self.songs.get(song_id).cloned()
    }

    fn put_song(&mut self, song: &Value) {
        self.events.push(json!(["put", song]));
        let id = song["id"].as_str().unwrap().to_owned();
        if !self.songs.contains_key(&id) {
            self.order.push(id.clone());
        }
        self.songs.insert(id, song.clone());
    }

    fn bulk_get_songs(&mut self, song_ids: &[String]) -> Vec<Option<Value>> {
        song_ids.iter().map(|id| self.songs.get(id).cloned()).collect()
    }

    fn bulk_put_songs(&mut self, songs: &[Value]) {
        self.events.push(json!(["bulkPut", songs]));
        for song in songs {
            let id = song["id"].as_str().unwrap().to_owned();
            if !self.songs.contains_key(&id) {
                self.order.push(id.clone());
            }
            self.songs.insert(id, song.clone());
        }
    }

    fn all_songs(&mut self) -> Vec<Value> {
        self.order.iter().filter_map(|id| self.songs.get(id).cloned()).collect()
    }

    fn notify_stop_changed(&mut self, song_ids: &[String]) {
        self.events.push(json!(["event", "folia-local-lyric-search-stop", {"songIds": song_ids}]));
    }
}

#[test]
fn local_lyric_search_stop_store_flow_matches_upstream_fixture() {
    use folia_core::{forget_local_song_lyric_search_misses, record_local_song_lyric_search_miss};
    let fixture: Value = serde_json::from_str(include_str!("fixtures/local-lyric-stop-db-fixture.json")).unwrap();
    let mut state = LocalLyricSearchStopState::default();
    let mut store = FakeSongStore { songs: Default::default(), order: Vec::new(), events: Vec::new() };
    let ask = LocalLyricSearchAsk { inputs: "in".into(), sources: vec!["a".into()], best_lyric: false };
    let misses1 = json!({"inputs":"in","count":1,"sources":["a"],"bestLyric":false,"at":0});
    store.insert_initial(json!({"id":"s1","lyricSearchMisses":misses1}));
    let epoch1 = state.clear_epoch_of("s1");
    let record1 = record_local_song_lyric_search_miss(&state, &mut store, "s1", &ask, epoch1, 2_000_000.0);
    assert_eq!(normalize(&json!(record1)), normalize(&fixture["record1"]));

    state.note_songs_cleared(&["s2".into()]);
    let epoch_for_s2 = state.clear_epoch_of("s2");
    let record_epoch = record_local_song_lyric_search_miss(&state, &mut store, "s1", &ask, epoch_for_s2, 2_000_000.0);
    assert!(record_epoch.is_none());
    store.insert_initial(json!({"id":"matched","matchedLyrics":{"lines":[]},"lyricSearchMisses":misses1}));
    let epoch_matched = state.clear_epoch_of("matched");
    assert!(
        record_local_song_lyric_search_miss(&state, &mut store, "matched", &ask, epoch_matched, 2_000_000.0).is_none()
    );
    store.insert_initial(json!({"id":"gap","lyricSearchMisses":{"inputs":"in","count":1,"sources":["a"],"bestLyric":false,"at":2_000_000}}));
    let epoch_gap = state.clear_epoch_of("gap");
    assert!(record_local_song_lyric_search_miss(&state, &mut store, "gap", &ask, epoch_gap, 2_000_001.0).is_none());

    store.insert_initial(json!({"id":"f1","lyricSearchMisses":misses1,"keep":1}));
    store.insert_initial(json!({"id":"f2","lyricSearchMisses":null,"keep":2}));
    store.insert_initial(json!({"id":"f3","keep":3}));
    let forget_ids = forget_local_song_lyric_search_misses(
        &mut state,
        &mut store,
        Some(&["f1".into(), "f2".into(), "f1".into(), "missing".into()]),
    );
    assert_eq!(json!(forget_ids), fixture["forgetIds"]);
    let after = ["f1", "f2", "f3"].iter().map(|id| store.songs.get(*id).cloned().unwrap()).collect::<Vec<_>>();
    assert_eq!(normalize(&json!(after)), normalize(&fixture["afterForgetIds"]));
    let forget_all = forget_local_song_lyric_search_misses(&mut state, &mut store, None);
    assert_eq!(json!(forget_all), fixture["forgetAll"]);
    let epochs = [
        state.clear_epoch_of("s1"),
        state.clear_epoch_of("f1"),
        state.clear_epoch_of("f2"),
        state.clear_epoch_of("zzz"),
    ];
    assert_eq!(json!(epochs), fixture["epochs"]);
    assert_eq!(normalize(&json!(store.events)), normalize(&fixture["events"]));
}
