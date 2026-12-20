use folia_core::{ThemeSyncAction, ThemeSyncStart};
use serde_json::{Value, json};

#[test]
fn theme_sync_action_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/theme-sync-fixture.json")).unwrap();
    let mut action = ThemeSyncAction::default();
    let mut calls = Vec::new();
    let mut statuses = Vec::new();
    let mut rows = Vec::new();
    let mut row = |label: &str, action: &ThemeSyncAction, calls: &[Value], statuses: &[Value]| {
        rows.push(json!([label, action.state().as_str(), calls, statuses]));
    };
    row("initial", &action, &calls, &statuses);
    if action.start(false) == ThemeSyncStart::Unconfigured {
        statuses.push(ThemeSyncAction::unconfigured_status());
    }
    row("unconfigured", &action, &calls, &statuses);
    assert_eq!(action.start(true), ThemeSyncStart::Start);
    calls.push(json!(["syncNow", ThemeSyncAction::sync_options()]));
    row("syncing", &action, &calls, &statuses);
    action.finish(true);
    row("complete", &action, &calls, &statuses);
    action.advance(900.0);
    row("complete-held", &action, &calls, &statuses);
    action.advance(750.0);
    row("complete-expired", &action, &calls, &statuses);
    assert_eq!(action.start(true), ThemeSyncStart::Start);
    calls.push(json!(["syncNow", ThemeSyncAction::sync_options()]));
    action.finish(false);
    row("failed-result", &action, &calls, &statuses);
    assert_eq!(json!(rows), fixture);
}
