use folia_omni::{
    is_playback_report_offered, is_playback_report_ready, playback_report_provider_ids,
    playback_report_setting_provider_id,
};
use serde_json::{Value, json};

fn summaries() -> Vec<Value> {
    vec![
        json!({"providerId":"a","availability":{"configured":true}}),
        json!({"providerId":"b","availability":{"configured":false,"reason":"not-configured"}}),
        json!({"providerId":"c","availability":{"configured":true}}),
        json!({"providerId":"d","availability":{"configured":true}}),
    ]
}

fn capabilities(id: &str) -> Value {
    match id {
        "a" | "b" => json!({"playbackReports":true}),
        "c" => json!({"playbackReports":false}),
        "d" => json!({"playbackReports":true}),
        _ => json!({}),
    }
}

fn online_song(provider_id: &str, media_id: &str) -> Value {
    json!({"sourceRef":{"kind":"online","providerId":provider_id,"mediaId":media_id}})
}

#[test]
fn playback_report_selection_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/playback-report-select-fixture.json")).unwrap();
    let ids = playback_report_provider_ids(&summaries(), capabilities);
    let mut output = json!({
        "ids": ids,
        "offered": is_playback_report_offered(&ids),
    });
    let ids: Vec<String> = serde_json::from_value(output["ids"].clone()).unwrap();
    let mut accounts = json!({"a":{"status":"authenticated"},"d":{"status":"error"}});
    output["readyNoSong"] = json!(is_playback_report_ready(&accounts, None, &ids));
    output["readySongA"] = json!(is_playback_report_ready(&accounts, Some(&online_song("a", "1")), &ids));
    output["readySongD"] = json!(is_playback_report_ready(&accounts, Some(&online_song("d", "2")), &ids));
    output["readySongC"] = json!(is_playback_report_ready(&accounts, Some(&online_song("c", "3")), &ids));
    output["readyLocal"] =
        json!(is_playback_report_ready(&accounts, Some(&json!({"sourceRef":{"kind":"local"}})), &ids));
    output["settingProvider"] = json!(playback_report_setting_provider_id(&accounts, &ids));
    accounts = json!({"d":{"status":"authenticated"}});
    output["settingProviderD"] = json!(playback_report_setting_provider_id(&accounts, &ids));
    output["readySongASignedOut"] = json!(is_playback_report_ready(&accounts, Some(&online_song("a", "1")), &ids));
    accounts = json!({});
    output["settingProviderAnonymous"] = json!(playback_report_setting_provider_id(&accounts, &ids));
    output["readyAnonymous"] = json!(is_playback_report_ready(&accounts, None, &ids));
    let empty: Vec<String> = playback_report_provider_ids(&[], capabilities);
    output["emptyIds"] = json!(empty);
    output["emptyOffered"] = json!(is_playback_report_offered(&empty));
    output["emptySetting"] = json!(playback_report_setting_provider_id(&accounts, &empty));
    assert_eq!(output, fixture);
}
