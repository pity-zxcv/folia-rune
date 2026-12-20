use folia_omni::{
    OnlineMusicProviderRegistry, can_shuffle_queue, fm_needs_top_up_at, fm_next_is_unfetched_at, has_track_after,
    has_track_to_skip_to, next_playable_queue_index, next_playable_queue_song, next_queue_index, next_transition_song,
    prev_queue_index, queue_index_of, queue_index_of_key, queue_loop_mode, resolve_playback_neighbors,
};
use serde_json::{Value, json};

fn song(id: i64, name: &str, extra: Value) -> Value {
    let mut song =
        json!({"id":id,"name":name,"artists":[{"name":format!("a{id}")}],"album":{"coverUrl":format!("c{id}")}});
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            song[key] = value;
        }
    }
    song
}

fn songs() -> (Vec<Value>, Value, Value, Value, Value) {
    let a = song(1, "one", json!({}));
    let b = song(2, "two", json!({}));
    let c = song(3, "three", json!({}));
    let a2 = song(1, "one-copy", json!({}));
    (vec![a.clone(), b.clone(), c.clone()], a, b, c, a2)
}

fn values(input: &Value) -> Vec<Value> {
    input.as_array().unwrap().clone()
}

#[test]
fn playback_neighbors_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/playback-neighbors-fixture.json")).unwrap();
    let registry = OnlineMusicProviderRegistry::default();
    let (queue, a, b, c, a2) = songs();
    for row in fixture["scalar"]["queueIndexOf"].as_array().unwrap() {
        let missing = song(9, "s9", json!({}));
        let input = match row[0].as_str() {
            None => None,
            Some("one") => Some(&a),
            Some("two") => Some(&b),
            Some("one-copy") => Some(&a2),
            _ => Some(&missing),
        };
        assert_eq!(queue_index_of(&queue, input), row[1].as_i64().unwrap() as isize, "queueIndexOf {row}");
    }
    for row in fixture["scalar"]["queueIndexOfKey"].as_array().unwrap() {
        assert_eq!(queue_index_of_key(&queue, row[0].as_str()), row[1].as_i64().unwrap() as isize, "key {row}");
    }
    for row in fixture["scalar"]["next"].as_array().unwrap() {
        assert_eq!(
            next_queue_index(row[0].as_u64().unwrap() as usize, row[1].as_i64().unwrap() as isize, row[2].as_str().unwrap()),
            row[3].as_i64().unwrap() as isize,
            "next {row}"
        );
    }
    for row in fixture["scalar"]["prev"].as_array().unwrap() {
        assert_eq!(
            prev_queue_index(row[0].as_u64().unwrap() as usize, row[1].as_i64().unwrap() as isize, row[2].as_str().unwrap()),
            row[3].as_i64().unwrap() as isize,
            "prev {row}"
        );
    }
    for row in fixture["scalar"]["loop"].as_array().unwrap() {
        let mode = row[0].as_str().unwrap();
        assert_eq!(queue_loop_mode(mode, false), row[1].as_str().unwrap());
        assert_eq!(queue_loop_mode(mode, true), row[2].as_str().unwrap());
    }
    for row in fixture["scalar"]["after"].as_array().unwrap() {
        assert_eq!(
            has_track_after(row[0].as_u64().unwrap() as usize, row[1].as_i64().unwrap() as isize, row[2].as_str().unwrap()),
            row[3].as_bool().unwrap()
        );
    }
    for row in fixture["scalar"]["fmNeeds"].as_array().unwrap() {
        assert_eq!(
            fm_needs_top_up_at(row[0].as_u64().unwrap() as usize, row[1].as_i64().unwrap() as isize),
            row[2].as_bool().unwrap()
        );
    }
    for row in fixture["scalar"]["fmUnfetched"].as_array().unwrap() {
        assert_eq!(
            fm_next_is_unfetched_at(row[0].as_u64().unwrap() as usize, row[1].as_i64().unwrap() as isize),
            row[2].as_bool().unwrap()
        );
    }
    for row in fixture["scalar"]["skip"].as_array().unwrap() {
        assert_eq!(
            has_track_to_skip_to(
                row[0].as_i64().unwrap() as isize,
                row[1].as_i64().unwrap() as isize,
                row[2].as_str().unwrap(),
                row[3].as_bool().unwrap(),
            ),
            row[4].as_bool().unwrap()
        );
    }
    for row in fixture["scalar"]["shuffle"].as_array().unwrap() {
        assert_eq!(
            can_shuffle_queue(row[0].as_u64().unwrap() as usize, row[1].as_bool().unwrap(), row[2].as_bool().unwrap()),
            row[3].as_bool().unwrap()
        );
    }

    for (position, row) in fixture["playable"]["index"].as_array().unwrap().iter().enumerate() {
        let q = values(&row[0]);
        let actual = match position {
            0 => next_playable_queue_index(&q, 0, "off", |v| v.as_str() != Some("y")),
            1 => next_playable_queue_index(&q, 0, "off", |_| false),
            2 => next_playable_queue_index(&q, 2, "all", |v| v.as_str() == Some("x")),
            _ => next_playable_queue_index(&q, 0, "all", |v| v.as_str() == Some("x")),
        };
        assert_eq!(actual, row[3].as_i64().unwrap() as isize, "playable index {row}");
    }
    for (position, row) in fixture["playable"]["song"].as_array().unwrap().iter().enumerate() {
        let q = values(&row[0]);
        let actual = match position {
            0 => next_playable_queue_song(&q, 0, "off", |v| v.as_str() == Some("z")),
            1 => next_playable_queue_song(&q, 0, "off", |_| false),
            2 => next_playable_queue_song(&q, -1, "all", |_| true),
            _ => next_playable_queue_song(&q, 2, "all", |v| v.as_str() == Some("x")),
        };
        assert_eq!(serde_json::to_value(actual).unwrap(), row[3], "playable song {row}");
    }

    for row in fixture["transitions"].as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        let (q, current, mode, fm) = match name {
            "normal" => (queue.clone(), a.clone(), "off", false),
            "last-off" => (queue.clone(), c.clone(), "off", false),
            "last-all" => (queue.clone(), c.clone(), "all", false),
            "duplicate-next" => (vec![a.clone(), a2.clone(), b.clone()], a.clone(), "off", false),
            "fm-last" => (queue.clone(), c.clone(), "all", true),
            _ => (queue.clone(), song(9, "s9", json!({})), "all", false),
        };
        assert_eq!(
            next_transition_song(&q, &current, mode, fm).and_then(|song| song.get("name")).and_then(Value::as_str),
            row[1].as_str(),
            "transition {name}"
        );
    }

    for row in fixture["neighbors"].as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        let missing = song(9, "s9", json!({}));
        let (q, current, mode, fm, stage, meta) = match name {
            "normal" => (queue.as_slice(), Some(&a), "off", false, false, false),
            "middle-meta" => (queue.as_slice(), Some(&b), "off", false, false, true),
            "last-off" => (queue.as_slice(), Some(&c), "off", false, false, true),
            "last-all" => (queue.as_slice(), Some(&c), "all", false, false, true),
            "first-off" => (queue.as_slice(), Some(&a), "off", false, false, true),
            "first-all" => (queue.as_slice(), Some(&a), "all", false, false, true),
            "one-loop" => (queue.as_slice(), Some(&c), "one", false, false, true),
            "fm-last" => (queue.as_slice(), Some(&c), "all", true, false, true),
            "fm-first" => (queue.as_slice(), Some(&a), "all", true, false, true),
            "stage" => (queue.as_slice(), Some(&a), "off", false, true, true),
            "missing-current" => (queue.as_slice(), Some(&missing), "off", false, false, true),
            _ => (&[][..], Some(&a), "off", false, false, true),
        };
        let actual = resolve_playback_neighbors(&registry, q, current, mode, fm, stage, meta);
        assert_eq!(serde_json::to_value(actual).unwrap(), row[1], "neighbors {name}");
    }
}
