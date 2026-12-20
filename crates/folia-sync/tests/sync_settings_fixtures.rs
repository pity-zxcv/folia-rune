use folia_sync::{
    SyncedVisualSettings, build_synced_settings_record, build_synced_visual_settings, get_synced_settings_signature,
    plan_apply_synced_visual_settings,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/sync-settings-fixtures.json")).unwrap_or(Value::Null)
}

fn input_state(fixture: &Value) -> Value {
    let mut state = fixture.get("built").cloned().unwrap_or(Value::Null);
    if let Some(object) = state.as_object_mut() {
        if let Some(tunings) = object.get("visualizerTunings").and_then(Value::as_object).cloned() {
            for (mode, tuning) in tunings {
                object.insert(format!("{mode}Tuning"), tuning);
            }
        }
        object.remove("visualizerTunings");
        if let Some(smart_beat) = object.get_mut("smartBeat").and_then(Value::as_object_mut) {
            smart_beat.remove("enabled");
        }
    }
    state
}

fn tuning(id: &str) -> Value {
    json!({
        "id": id,
        "nested": { "value": id.len() },
        "enabled": true,
    })
}

fn ops_json(settings: &Value) -> Value {
    let parsed = serde_json::from_value::<SyncedVisualSettings>(settings.clone()).unwrap_or_default();
    serde_json::to_value(plan_apply_synced_visual_settings(&parsed)).unwrap_or(Value::Null)
}

#[test]
fn build_record_and_signature_match_upstream() {
    let fixture = fixture();
    let state = input_state(&fixture);
    let built = build_synced_visual_settings(&state);
    assert_eq!(serde_json::to_value(&built).unwrap_or(Value::Null), *fixture.get("built").unwrap());

    let record = build_synced_settings_record(&state, "2024-01-02T03:04:05.000Z");
    assert_eq!(serde_json::to_value(&record).unwrap_or(Value::Null), *fixture.get("record").unwrap());
    assert_eq!(
        get_synced_settings_signature(&state),
        fixture.get("signature").and_then(Value::as_str).unwrap_or_default()
    );
}

#[test]
fn apply_plans_match_upstream_setter_sequences() {
    let fixture = fixture();
    let mut bundle_settings = fixture.get("built").cloned().unwrap_or(Value::Null);
    bundle_settings["visualizerTunings"] = json!({
        "tune": tuning("tune-remote"),
        "classic": tuning("classic-remote"),
    });
    assert_eq!(ops_json(&bundle_settings), *fixture.get("applyWithBundle").unwrap());

    let mut legacy_settings = fixture.get("built").cloned().unwrap_or(Value::Null);
    if let Some(object) = legacy_settings.as_object_mut() {
        object.remove("visualizerTunings");
    }
    assert_eq!(ops_json(&legacy_settings), *fixture.get("applyLegacyTunings").unwrap());
}
