use folia_core::{
    PerfCheckSettings, PersonalFmLandings, external_source_name, filter_remote_queue, folium_provider_id,
    is_folium_provider_id, login_method_icon, loop_mode_icon_name, loop_mode_label_name, normalize_search_text,
    parse_number_text, perf_setting_labels, perf_settings_line, playback_route_summary, ponder_timeline_seeks,
    resolve_platform_mark, split_words,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

fn t(key: &str, options: Option<Value>) -> String {
    match options {
        Some(options) if !options.as_object().is_some_and(|object| object.is_empty()) => {
            format!("{}:{}", key, serde_json::to_string(&options).unwrap())
        }
        _ => key.to_owned(),
    }
}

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

#[test]
fn small_ui_logic_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/small-ui-logic-fixture.json")).unwrap();
    let mut rows = Vec::new();
    rows.push(json!([
        "external-known",
        external_source_name(
            |key| (key == "externalSources.sourceNames.netease").then(|| "网易云".to_owned()),
            "netease"
        ),
    ]));
    rows.push(json!(["external-missing", external_source_name(|_| None, "missing")]));
    let icons = ["folia-mod://x/a.png", "https://x/a.png", "data:image/png;base64,aa", "cookie", ""]
        .map(|icon| login_method_icon(icon, |_| None));
    rows.push(json!(["icons", icons]));
    let marks = [
        resolve_platform_mark(Some("N"), Some("#f00"), "netease"),
        resolve_platform_mark(None, None, "abc"),
        resolve_platform_mark(None, None, "  abc"),
        resolve_platform_mark(None, None, ""),
        resolve_platform_mark(None, None, "猫fm"),
    ]
    .map(|(letter, color)| json!({"letter":letter,"color":color}));
    rows.push(json!(["marks", marks]));
    rows.push(json!([
        "provider-ids",
        [
            json!(folium_provider_id("abc:def.ghi")),
            json!(["folium.abc", "netease", "foliumx.abc", ""].map(is_folium_provider_id)),
        ],
    ]));
    let perf = PerfCheckSettings { frame_rate: "120", scale: 0.755, antialias: "msaa" };
    rows.push(json!(["perf-labels", perf_setting_labels(perf, t)]));
    rows.push(json!(["perf-off", perf_setting_labels(PerfCheckSettings { frame_rate: "off", ..perf }, t)]));
    rows.push(json!([
        "perf-line",
        perf_settings_line(perf, |key, options| if key == "perfCheck.listSeparator" {
            " / ".to_owned()
        } else {
            t(key, options)
        }),
    ]));
    let landing = {
        let mut landings = PersonalFmLandings::default();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let calls_in = Rc::clone(&calls);
        landings.register(1, Box::new(move || calls_in.borrow_mut().push("one".to_owned())));
        let callback = landings.take(1);
        if let Some(callback) = callback {
            callback();
        }
        json!({"hit":calls.borrow().clone(),"repeat":landings.take(1).is_some(),"missing":landings.take(2).is_some()})
    };
    rows.push(json!(["landing", landing]));
    let mut timeline = Vec::new();
    timeline.extend(ponder_timeline_seeks(300.0, 100.0));
    timeline.extend(ponder_timeline_seeks(100.0, 100.0));
    timeline.extend(ponder_timeline_seeks(100.0, 400.0));
    rows.push(json!(["timeline", timeline]));
    let loop_icons = ["off", "one", "all"].map(|mode| {
        json!({
            "mode":mode,
            "icon":loop_mode_icon_name(mode),
            "label":loop_mode_label_name(mode),
        })
    });
    rows.push(json!(["loop-icons", loop_icons]));
    rows.push(json!([
        "routes",
        [
            playback_route_summary(Some("bit-perfect"), "unknown"),
            playback_route_summary(Some("dop"), "unknown"),
            playback_route_summary(Some("unknown"), "unknown"),
            playback_route_summary(Some("altered"), "unknown"),
            playback_route_summary(None, "transcoded"),
            playback_route_summary(None, "notTranscoded"),
            playback_route_summary(None, "unknown"),
        ],
    ]));
    let normalized = normalize_search_text("  Ab  CD\t\tEf  ");
    rows.push(json!([
        "queue-search",
        {
            "normalize":[normalized.clone(),split_words(&normalized)],
            "empty":filter_remote_queue(&["a x","b"], ""),
            "match":filter_remote_queue(&["a cat","cat b","dog"], " CAT  "),
            "every":filter_remote_queue(&["a cat black","a cat","black cat"], "cat black"),
        },
    ]));
    let number_texts = [
        "1", " 1.5 ", ".5", "1.", "+2", "-.25", "1,5", "1，5", "1。5", "1．5", "1e3", "0.7abc", "1,234.5", "",
        "Infinity", "NaN",
    ]
    .map(parse_number_text);
    rows.push(json!(["number-text", number_texts]));

    let mut actual = json!(rows);
    let mut expected = fixture;
    normalize_numbers(&mut actual);
    normalize_numbers(&mut expected);
    assert_eq!(actual, expected);
}
