use folia_mods::{
    ExternalSourceNoticeItem, ExternalSourcesNotice, ExternalSourcesNoticeState, external_sources_footer_hint,
    has_used_external_source, held_by_row, listed_unheld_external_sources, replacement_installed,
    unheld_external_sources,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/external-source-fixture.json")).expect("fixture")
}

fn close_fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/external-source-close-fixture.json")).expect("fixture")
}

fn mods(entries: &[(&str, &[&str])]) -> Vec<Value> {
    entries
        .iter()
        .map(|(id, claims)| {
            json!({"id":id,"enabled":true,"sources":claims.iter().map(|claim| json!({"id":format!("run-{claim}"),"claims":claim})).collect::<Vec<_>>()})
        })
        .collect()
}

fn external_sources() -> Value {
    json!({
        "first":{"awesome":"awe-first"},
        "noawesome":{},
        "heldrow":{"awesome":"awe-held"},
        "heldmod":{"awesome":"awe-heldmod"},
        "last":{"awesome":"awe-last"}
    })
}

fn trace(page_store: &[&str], recorded_state: Option<&str>, chosen: bool, queued: bool) -> Value {
    json!({"pageStore":page_store,"recordedState":recorded_state,"chosen":chosen,"queued":queued})
}

#[test]
fn external_source_helpers_match_upstream_fixture() {
    let fixture = fixture();
    assert_eq!(
        vec![
            held_by_row(&[], "x"),
            held_by_row(&[json!({"sourceId":"y"})], "x"),
            held_by_row(&[json!({"sourceId":"x"})], "x"),
        ],
        fixture[0][1].as_array().unwrap().iter().filter_map(Value::as_bool).collect::<Vec<_>>()
    );
    assert_eq!(
        vec![
            replacement_installed(&[], "x", "awe"),
            replacement_installed(&mods(&[("other", &[])]), "x", "awe"),
            replacement_installed(&mods(&[("awe", &[])]), "x", "awe"),
            replacement_installed(&mods(&[("other", &["x"])]), "x", "awe"),
            replacement_installed(&mods(&[("other", &["y"])]), "x", "awe"),
        ],
        fixture[1][1].as_array().unwrap().iter().filter_map(Value::as_bool).collect::<Vec<_>>()
    );
    let external = external_sources();
    assert_eq!(
        unheld_external_sources(&external, &[json!({"sourceId":"heldrow"})], &mods(&[("awe-heldmod", &[])])),
        fixture[2][1].as_array().unwrap().clone()
    );
    let listed = vec![
        json!(listed_unheld_external_sources(false, true, &external, &[], &[])),
        json!(listed_unheld_external_sources(true, false, &external, &[], &[])),
        json!(listed_unheld_external_sources(true, true, &external, &[], &[])),
    ];
    assert_eq!(json!(listed), fixture[3][1]);
    let usage = vec![
        has_used_external_source(&trace(&[], None, false, false)),
        has_used_external_source(&trace(&["anonymous"], Some("matching"), false, false)),
        has_used_external_source(&trace(&["cookie"], Some("matching"), false, false)),
        has_used_external_source(&trace(&["anonymous"], None, false, false)),
        has_used_external_source(&trace(&[], Some("enabled"), false, false)),
        has_used_external_source(&trace(&[], Some("disabled"), true, false)),
        has_used_external_source(&trace(&[], Some("disabled"), false, true)),
    ];
    assert_eq!(usage, fixture[4][1].as_array().unwrap().iter().filter_map(Value::as_bool).collect::<Vec<_>>());
    let hints = vec![
        external_sources_footer_hint(true, false, Some("used")),
        external_sources_footer_hint(false, true, Some("used")),
        external_sources_footer_hint(false, true, Some("onboarding")),
        external_sources_footer_hint(false, true, None),
        external_sources_footer_hint(false, false, Some("used")),
    ];
    assert_eq!(json!(hints), fixture[5][1]);
}

fn item(id: &str, reason: &str) -> ExternalSourceNoticeItem {
    ExternalSourceNoticeItem { source_id: id.to_owned(), awesome: format!("awe-{id}"), reason: reason.to_owned() }
}

fn reset(
    notice: &mut ExternalSourcesNotice,
    items: Vec<ExternalSourceNoticeItem>,
    patch: impl FnOnce(&mut ExternalSourcesNoticeState),
) {
    notice.clear_answers();
    notice.state = ExternalSourcesNoticeState {
        status: if items.is_empty() { "none" } else { "owed" }.to_owned(),
        items,
        is_open: false,
        installing: false,
        error: None,
        removing: false,
        remove_error: None,
    };
    patch(&mut notice.state);
}

fn snap(notice: &ExternalSourcesNotice) -> Value {
    let state = serde_json::to_value(&notice.state).unwrap();
    let answers = if notice.answers_json() == "{}" { Value::Null } else { json!(notice.answers_json()) };
    json!({"state":state,"answers":answers})
}

#[test]
fn external_source_notice_transitions_match_upstream_fixture() {
    let fixture = close_fixture();
    let mut notice = ExternalSourcesNotice::new();
    reset(&mut notice, Vec::new(), |_| {});
    notice.report_install_failure("x", "awe-x", "err-x");
    notice.report_install_failure("x", "awe-x", "err-x2");
    notice.report_install_failure("y", "awe-y", "err-y");
    assert_eq!(snap(&notice), fixture[0][1]);
    notice.close();
    assert_eq!(snap(&notice), fixture[1][1]);
    notice.close();
    assert_eq!(snap(&notice), fixture[2][1]);

    reset(&mut notice, vec![item("x", "used"), item("y", "used")], |_| {});
    notice.close();
    assert_eq!(snap(&notice), fixture[3][1]);
    notice.close();
    assert_eq!(snap(&notice), fixture[4][1]);

    reset(&mut notice, vec![item("x", "used")], |state| state.installing = true);
    notice.close();
    assert!(notice.installing_unseen_contains("x"));
    assert_eq!(snap(&notice), fixture[5][1]);

    reset(&mut notice, vec![item("x", "used")], |state| state.removing = true);
    notice.close();
    assert_eq!(snap(&notice), fixture[6][1]);

    reset(&mut notice, vec![item("x", "used")], |_| {});
    notice.open();
    assert_eq!(snap(&notice), fixture[7][1]);
}
