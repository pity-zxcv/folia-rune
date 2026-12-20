use folia_omni::{AutomaticMetadataSearchPlan, AutomaticMetadataStep, MetadataCandidate, MetadataTarget};
use serde_json::Value;

fn row<'a>(f: &'a Value, label: &str) -> &'a Value {
    f["rows"].as_array().unwrap().iter().find(|r| r["label"] == label).unwrap()
}

fn target() -> MetadataTarget {
    MetadataTarget { title: "Song".into(), artist: "A".into(), album: "X".into(), duration_ms: 123000 }
}

fn candidate(score: u32) -> MetadataCandidate {
    MetadataCandidate {
        source: "netease".into(),
        song_id: "1".into(),
        title: "Song".into(),
        artists: vec![("1".into(), "A".into())],
        album: Some(("2".into(), "X".into())),
        cover_url: None,
        duration_ms: 0,
        score,
        title_matched: true,
        artist_matched: true,
        duration_matched: None,
        track: Default::default(),
    }
}

fn request(step: AutomaticMetadataStep) -> (String, String) {
    match step {
        AutomaticMetadataStep::Request(r) => (r.source, r.query),
        other => panic!("not request: {other:?}"),
    }
}

#[test]
fn automatic_metadata_source_query_flow_matches_upstream_fixture() {
    let f: Value = serde_json::from_str(include_str!("fixtures/auto-metadata-fixture.json")).unwrap();
    let mut plan = AutomaticMetadataSearchPlan::new(target(), vec!["netease".into(), "qq".into()]);
    assert_eq!(request(plan.next_step()), ("netease".into(), "Song - A - X".into()));
    let step = plan.note_success(&[]);
    assert_eq!(request(step), ("netease".into(), "Song - A".into()));
    let accepted = match plan.note_success(&[candidate(90)]) {
        AutomaticMetadataStep::Accepted(c) => c,
        other => panic!("not accepted: {other:?}"),
    };
    assert_eq!(accepted.score, row(&f, "albumlessRetry")["candidate"]["score"].as_u64().unwrap() as u32);
    let calls = row(&f, "albumlessRetry")["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["query"], "Song - A - X");
    assert_eq!(calls[1]["query"], "Song - A");

    let mut plan = AutomaticMetadataSearchPlan::new(target(), vec!["netease".into(), "qq".into()]);
    assert_eq!(request(plan.next_step()).0, "netease");
    assert_eq!(request(plan.note_failure(false)), ("qq".into(), "Song - A - X".into()));
    let accepted = match plan.note_success(&[candidate(90)]) {
        AutomaticMetadataStep::Accepted(c) => c,
        other => panic!("not accepted: {other:?}"),
    };
    assert_eq!(accepted.score, row(&f, "failureFallsThrough")["candidate"]["score"].as_u64().unwrap() as u32);

    let mut plan = AutomaticMetadataSearchPlan::new(target(), vec!["netease".into(), "qq".into()]);
    let mut requests = Vec::new();
    loop {
        match plan.next_step() {
            AutomaticMetadataStep::Request(r) => {
                requests.push((r.source.clone(), r.query.clone()));
                match plan.note_success(&[]) {
                    AutomaticMetadataStep::Request(_) => {}
                    end => {
                        assert!(matches!(end, AutomaticMetadataStep::NoMatch));
                        break;
                    }
                }
            }
            end => panic!("unexpected initial {end:?}"),
        }
    }
    assert_eq!(
        requests,
        vec![
            ("netease".into(), "Song - A - X".into()),
            ("netease".into(), "Song - A".into()),
            ("qq".into(), "Song - A - X".into()),
            ("qq".into(), "Song - A".into()),
        ]
    );
    assert_eq!(requests.len() as u64, row(&f, "noneAccepted")["callCount"].as_u64().unwrap());
}
