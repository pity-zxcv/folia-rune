use folia_core::{
    HifiPanelState, NEW_FEATURES_RELEASE_CODENAME, NEW_FEATURES_RELEASE_FEATURE_IDS, NEW_FEATURES_RELEASE_I18N_KEY,
    NEW_FEATURES_RELEASE_SERVICE_PACK, OnlineId, Track, can_switch_to_provider_directly, describe_daily_style,
    local_metadata_fill_idle_status_key, resolve_online_provider_account_view, same_daily_style,
    settings_card_class_for, settings_divider_class_for, settings_toggle_off_class_for, toggle_daily_style_tag,
    web_audio_signal,
};
use folia_hifi::{HifiRouteContext, PlaybackKind, playback_kind_of_track, resolve_playback_route};
use folia_omni::{note_personal_fm_ended_with, online_failure_toast_with, personal_fm_endings_so_far};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::rc::Rc;

fn normalize_numbers(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(normalize_numbers),
        Value::Object(items) => items.values_mut().for_each(normalize_numbers),
        Value::Number(number) => {
            if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 {
                    *value = json!(float as i64);
                }
            }
        }
        _ => {}
    }
}

fn translate(key: &str, values: Option<&Map<String, Value>>) -> String {
    match values {
        Some(values) => format!("{}:{}", key, serde_json::to_string(values).unwrap()),
        None => key.to_owned(),
    }
}

fn route_context(
    supported: bool,
    enabled: bool,
    navidrome: bool,
    runtime: bool,
    circuit: bool,
    forced: bool,
) -> HifiRouteContext {
    HifiRouteContext {
        supported,
        enabled,
        navidrome_enabled: navidrome,
        runtime_available: runtime,
        circuit_open: circuit,
        forced_web: forced,
    }
}

#[test]
fn small_logic_batch2_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/small-logic2-fixture.json")).unwrap();
    let mut rows = Vec::new();

    rows.push(json!([
        "web-audio",
        [
            web_audio_signal(None, None),
            web_audio_signal(Some("file:///a"), None),
            web_audio_signal(
                Some("file:///a"),
                Some(&json!({"url":"file:///a","kind":"original","mimeType":"audio/flac"}))
            ),
            web_audio_signal(
                Some("file:///a"),
                Some(&json!({"url":"file:///a","kind":"transcoded","mimeType":"audio/mp4"}))
            ),
            web_audio_signal(Some("folia-transcode:x"), None),
            web_audio_signal(
                Some("file:///a"),
                Some(&json!({"url":"file:///other","kind":"transcoded","mimeType":"audio/mp4"}))
            ),
        ],
    ]));
    let settings_classes = [true, false]
        .map(|day| [settings_card_class_for(day), settings_toggle_off_class_for(day), settings_divider_class_for(day)]);
    rows.push(json!(["settings-classes", settings_classes]));
    rows.push(json!([
        "fill-status",
        [
            local_metadata_fill_idle_status_key(None, None),
            local_metadata_fill_idle_status_key(Some(1.0), Some("stopped")),
            local_metadata_fill_idle_status_key(Some(1.0), Some("unreachable")),
            local_metadata_fill_idle_status_key(Some(1.0), Some("done")),
        ],
    ]));
    let groups = json!([
        {"id":"g1","tags":[{"id":"a","name":"电音"},{"id":"b","name":"二次元"}]},
        {"id":"g2","tags":[{"id":"x","name":"摇滚"}]},
    ]);
    let sel = json!({"groupId":"g1","tagIds":["a","b","unknown"]});
    rows.push(json!([
        "daily-style",
        {
            "describe":[
                describe_daily_style(&groups,None),
                describe_daily_style(&groups,Some(&sel)),
                describe_daily_style(&groups,Some(&json!({"groupId":"none","tagIds":["a"]}))),
            ],
            "toggles":[
                toggle_daily_style_tag(Some(&sel),"g1","a"),
                toggle_daily_style_tag(Some(&sel),"g1","c"),
                toggle_daily_style_tag(Some(&sel),"g2","x"),
                toggle_daily_style_tag(None,"g2","x"),
            ],
            "same":[
                same_daily_style(Some(&sel),Some(&json!({"groupId":"g1","tagIds":["b","a","unknown"]}))),
                same_daily_style(Some(&sel),Some(&json!({"groupId":"g1","tagIds":["a"]}))),
                same_daily_style(None,None),
            ],
        },
    ]));
    rows.push(json!([
        "account-view",
        [
            json!(resolve_online_provider_account_view(Some(false), false, true, None, Some("unknown"))),
            json!(resolve_online_provider_account_view(Some(true), true, true, None, Some("authenticated"))),
            json!(resolve_online_provider_account_view(Some(true), false, true, Some("loading"), Some("unknown"))),
            json!(resolve_online_provider_account_view(Some(true), false, false, Some("loading"), Some("unknown"))),
            json!(resolve_online_provider_account_view(Some(true), false, true, None, Some("error"))),
            json!([
                can_switch_to_provider_directly("authenticated", Some(true)),
                can_switch_to_provider_directly("unknown", Some(false)),
                can_switch_to_provider_directly("unknown", Some(true)),
            ]),
        ],
    ]));
    let stage = Track { online: Some(OnlineId { provider: "stage".into(), id: "s".into() }), ..Default::default() };
    let local = Track { path: "l".into(), ..Default::default() };
    let navidrome =
        Track { online: Some(OnlineId { provider: "navidrome".into(), id: "n".into() }), ..Default::default() };
    let online = Track { online: Some(OnlineId { provider: "netease".into(), id: "o".into() }), ..Default::default() };
    let kind_name = |kind: PlaybackKind| match kind {
        PlaybackKind::Stage => "stage",
        PlaybackKind::Local => "local",
        PlaybackKind::Navidrome => "navidrome",
        PlaybackKind::Online => "online",
    };
    let routes = [
        route_context(false, true, true, true, false, false),
        route_context(true, false, true, true, false, false),
        route_context(true, true, true, false, false, false),
        route_context(true, true, true, true, true, false),
        route_context(true, true, true, true, false, true),
        route_context(true, true, true, true, false, false),
        route_context(true, true, false, true, false, false),
        route_context(true, true, true, true, false, false),
        route_context(true, true, true, true, false, false),
    ];
    let route_results = [
        resolve_playback_route(PlaybackKind::Local, routes[0]),
        resolve_playback_route(PlaybackKind::Local, routes[1]),
        resolve_playback_route(PlaybackKind::Local, routes[2]),
        resolve_playback_route(PlaybackKind::Local, routes[3]),
        resolve_playback_route(PlaybackKind::Local, routes[4]),
        resolve_playback_route(PlaybackKind::Local, routes[5]),
        resolve_playback_route(PlaybackKind::Navidrome, routes[6]),
        resolve_playback_route(PlaybackKind::Navidrome, routes[7]),
        resolve_playback_route(PlaybackKind::Online, routes[8]),
    ];
    let kind_names = [stage, local, navidrome, online].map(|track| kind_name(playback_kind_of_track(&track)));
    rows.push(json!([
        "hifi-eligibility",
        {
            "kinds":kind_names,
            "routes":route_results,
        },
    ]));
    let panel = {
        let mut state = HifiPanelState::default();
        let mut out = vec![state.is_signal_path_open];
        state.open_signal_path();
        out.push(state.is_signal_path_open);
        state.close_signal_path();
        out.push(state.is_signal_path_open);
        out
    };
    rows.push(json!(["hifi-panel", panel]));
    let failure = json!({"case":"preview-only","operation":"playback","providerId":"netease","facts":{}});
    rows.push(json!([
        "failure-toast",
        [
            online_failure_toast_with(&failure, translate, |id| if id == "netease" { "NetEase".into() } else { id.into() }),
            online_failure_toast_with(
                &json!({"case":"unreachable","operation":"playback","providerId":"netease","facts":{"message":"down","code":"E"}}),
                translate,
                |id| if id == "netease" { "NetEase".into() } else { id.into() },
            ),
            online_failure_toast_with(
                &json!({"case":"unknown","operation":"playback","facts":{"likelyCause":"sign-in"}}),
                translate,
                |id| id.into(),
            ),
        ],
    ]));
    rows.push(json!([
        "release",
        {
            "i18nKey":NEW_FEATURES_RELEASE_I18N_KEY,
            "majorUpdate":{"codename":NEW_FEATURES_RELEASE_CODENAME,"servicePack":NEW_FEATURES_RELEASE_SERVICE_PACK},
            "features":NEW_FEATURES_RELEASE_FEATURE_IDS,
        },
    ]));
    let resets = Rc::new(RefCell::new(0_u64));
    let before = personal_fm_endings_so_far();
    for _ in 0..2 {
        let resets_in = Rc::clone(&resets);
        note_personal_fm_ended_with(move || *resets_in.borrow_mut() += 1);
    }
    rows.push(json!([
        "fm-endings",
        {"before":before,"after":personal_fm_endings_so_far(),"resets":*resets.borrow()},
    ]));

    let mut actual = json!(rows);
    let mut expected = fixture;
    normalize_numbers(&mut actual);
    normalize_numbers(&mut expected);
    assert_eq!(actual, expected);
}
