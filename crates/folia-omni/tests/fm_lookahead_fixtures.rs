use folia_omni::{
    PersonalFmLookaheadController, PersonalFmSelection, PersonalFmTopUpLiveState, PersonalFmTopUpResolution,
    begin_personal_fm_top_up, fm_lookahead_wanted, fresh_fm_songs, resolve_personal_fm_top_up,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/fm-lookahead-fixture.json")).expect("fixture")
}

fn song(id: &str) -> Value {
    json!({"id":id,"name":id,"providerId":"netease"})
}

fn selection(mode: &str) -> PersonalFmSelection {
    PersonalFmSelection { mode: mode.to_owned(), scene: None }
}

fn live(
    is_fm_mode: bool,
    current: Option<Value>,
    queue: Vec<Value>,
    endings: u64,
    mode: &str,
) -> PersonalFmTopUpLiveState {
    PersonalFmTopUpLiveState {
        is_fm_mode,
        current_song: current,
        play_queue: queue,
        writes_now: 0,
        starts_now: 0,
        endings_now: endings,
        selection_now: selection(mode),
        station_now: None,
    }
}

fn ids(queue: &[Value]) -> Vec<&str> {
    queue.iter().filter_map(|song| song.get("id").and_then(Value::as_str)).collect()
}

fn outcome(resolution: PersonalFmTopUpResolution) -> Value {
    match resolution {
        PersonalFmTopUpResolution::Dropped => json!({"appended":0,"writes":[],"queue":null}),
        PersonalFmTopUpResolution::Append { appended_count, queue } => {
            json!({"appended":appended_count,"writes":[ids(&queue)],"queue":ids(&queue)})
        }
    }
}

#[test]
fn personal_fm_lookahead_matches_upstream_fixture() {
    let fixture = fixture();
    let wanted_rows = fixture[0][1].as_array().unwrap().iter().filter_map(Value::as_bool).collect::<Vec<_>>();
    let (a, b, c, d) = (song("a"), song("b"), song("c"), song("d"));
    let wanted = vec![
        fm_lookahead_wanted(false, &[a.clone(), b.clone(), c.clone()], Some(&a)),
        fm_lookahead_wanted(true, &[a.clone(), b.clone(), c.clone()], None),
        fm_lookahead_wanted(true, &[a.clone(), b.clone(), c.clone()], Some(&d)),
        fm_lookahead_wanted(true, &[a.clone(), b.clone(), c.clone()], Some(&a)),
        fm_lookahead_wanted(true, &[a.clone(), b.clone(), c.clone()], Some(&b)),
        fm_lookahead_wanted(true, &[a.clone(), b.clone(), c.clone()], Some(&c)),
    ];
    assert_eq!(wanted, wanted_rows);

    assert_eq!(
        fresh_fm_songs(&[a.clone(), b.clone()], &[b.clone(), c.clone(), c.clone(), d.clone()]),
        vec![c.clone(), d.clone()]
    );

    let cases =
        fixture.as_array().unwrap().iter().skip(1).map(|row| (row[0].as_str().unwrap(), &row[1])).collect::<Vec<_>>();
    for (case, expected) in cases {
        let queue = vec![a.clone(), b.clone()];
        let batch = match case {
            "success" => vec![b.clone(), c.clone(), c.clone(), d.clone()],
            _ => vec![c.clone()],
        };
        let start = begin_personal_fm_top_up(&a, 0, 0, 0, selection("default"), None);
        let (endings, mode, current, result_batch) = match case {
            "success" => (0, "default", Some(a.clone()), Ok(batch)),
            "stale-ending" => (1, "default", Some(a.clone()), Ok(batch)),
            "stale-mode" => (0, "changed", Some(a.clone()), Ok(batch)),
            "stale-song" => (0, "default", Some(b.clone()), Ok(batch)),
            "fetch-failed" => (0, "default", Some(a.clone()), Err(())),
            _ => panic!("unknown case"),
        };
        let live = live(true, current, queue.clone(), endings, mode);
        let actual = outcome(resolve_personal_fm_top_up(start, live, result_batch));
        let appended = expected.get("appended").and_then(Value::as_u64).unwrap() as usize;
        assert_eq!(actual.get("appended").and_then(Value::as_u64).unwrap() as usize, appended, "{case}");
        if appended == 0 {
            assert_eq!(actual.get("writes").and_then(Value::as_array).unwrap(), &Vec::<Value>::new(), "{case}");
        } else {
            assert_eq!(actual.get("writes").unwrap(), &json!([["a", "b", "c", "d"]]), "{case}");
            assert_eq!(actual.get("queue").unwrap(), &json!(["a", "b", "c", "d"]), "{case}");
        }
    }
}

#[test]
fn personal_fm_lookahead_controller_tries_each_song_once() {
    let (a, b, c) = (song("a"), song("b"), song("c"));
    let queue = vec![a.clone(), b.clone(), c.clone()];
    let mut controller = PersonalFmLookaheadController::new();
    assert!(controller.apply_effect(true, true, &queue, Some(&b)).is_none());
    assert!(controller.apply_effect(false, false, &queue, Some(&b)).is_none());
    assert_eq!(controller.apply_effect(false, true, &queue, Some(&a)), None);
    assert_eq!(controller.apply_effect(false, true, &queue, Some(&b)), Some(b.clone()));
    assert_eq!(controller.apply_effect(false, true, &queue, Some(&b)), None);
    controller.finish();
    assert_eq!(controller.apply_effect(false, true, &queue, Some(&b)), None);
    controller.finish();
    assert_eq!(controller.apply_effect(false, true, &queue, Some(&c)), Some(c));
}
