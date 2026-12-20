use crate::{OWN_STREAM_MARK, SYSTEM_DEVICE_UNKNOWN, is_system_device_unknown, lists_own_stream};
use serde_json::{Value, json};

const SNIPPET_RATES: [f64; 6] = [44100.0, 48000.0, 88200.0, 96000.0, 176400.0, 192000.0];
pub const PIPEWIRE_UNFORCE_RATE_COMMAND: &str = "pw-metadata -n settings 0 clock.force-rate 0";
fn rate_text(rate: f64) -> String {
    let text = if rate.fract() == 0.0 { format!("{}", rate as i64) } else { format!("{rate}") };
    text
}
pub fn pipewire_allowed_rates_snippet(rate: Option<f64>) -> String {
    let mut rates = SNIPPET_RATES.to_vec();
    if rate.is_some_and(|rate| rate.is_finite() && rate > 0.0 && !rates.contains(&rate)) {
        rates.push(rate.unwrap());
        rates.sort_by(f64::total_cmp)
    }
    format!(
        "context.properties = {{ default.clock.allowed-rates = [ {} ] }}",
        rates.iter().map(|rate| rate_text(*rate)).collect::<Vec<_>>().join(" ")
    )
}
fn stage_format<'a>(path: &'a Value, id: &str) -> Option<&'a Value> {
    path.get("stages")
        .and_then(Value::as_array)?
        .iter()
        .find(|stage| stage.get("id").and_then(Value::as_str) == Some(id))
        .and_then(|stage| stage.get("format"))
        .filter(|format| !format.is_null())
}
fn find_check<'a>(path: &'a Value, id: &str) -> Option<&'a Value> {
    path.pointer("/system/checks")?.as_array()?.iter().find(|check| check.get("id").and_then(Value::as_str) == Some(id))
}
fn number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|number| number.is_finite() && *number > 0.0)
}
fn sample_rate(hz: Option<f64>, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    hz.map(|hz| translate("hifi.signal.sampleRate", json!({"value":rate_text(hz/1000.0)})))
}
fn stream_names(detail: Option<&str>, translate: &impl Fn(&str, Value) -> String) -> String {
    detail
        .unwrap_or("")
        .split(", ")
        .filter(|name| !name.is_empty())
        .map(|name| {
            if let Some(base) = name.strip_suffix(OWN_STREAM_MARK) {
                if base.to_ascii_lowercase().contains("folia") {
                    base.to_owned()
                } else {
                    translate("hifi.signal.system.ownStream", json!({"name":base}))
                }
            } else {
                name.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
fn positive(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value > 0.0)
}
fn channels_text(count: Option<f64>, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    let count = positive(count)?;
    if count == 1.0 {
        Some(translate("hifi.signal.channelsMono", json!({})))
    } else if count == 2.0 {
        Some(translate("hifi.signal.channelsStereo", json!({})))
    } else {
        Some(translate(
            "hifi.signal.channelsCount",
            json!({"count":if count.fract()==0.0{json!(count as i64)}else{json!(count)}}),
        ))
    }
}
pub fn describe_system_check(check: &Value, path: &Value, translate: &impl Fn(&str, Value) -> String) -> String {
    let output = stage_format(path, "output");
    let device = stage_format(path, "system");
    let detail = check.get("detail").and_then(Value::as_str);
    let ok = check.get("ok").is_some_and(|value| value == &Value::Bool(true));
    match check.get("id").and_then(Value::as_str) {
        Some("rate") => {
            if detail == Some(SYSTEM_DEVICE_UNKNOWN) {
                let name = path
                    .get("stages")
                    .and_then(Value::as_array)
                    .and_then(|stages| {
                        stages.iter().find(|stage| stage.get("id").and_then(Value::as_str) == Some("system"))
                    })
                    .and_then(|stage| stage.get("detail"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                return translate("hifi.signal.system.rateVirtual", json!({"name":name}));
            }
            let from = positive(output.and_then(|format| format.get("sampleRate")).and_then(Value::as_f64))
                .map(|rate| translate("hifi.signal.sampleRate", json!({"value":rate_text(rate/1000.0)})));
            let device_rate = path
                .get("system")
                .and_then(|system| system.get("deviceRate"))
                .filter(|rate| !rate.is_null())
                .or_else(|| device.and_then(|format| format.get("sampleRate")))
                .and_then(Value::as_f64);
            let to = positive(device_rate)
                .map(|rate| translate("hifi.signal.sampleRate", json!({"value":rate_text(rate/1000.0)})));
            if ok {
                return translate("hifi.signal.system.rateOk", json!({"rate":to.or(from).unwrap_or_default()}));
            }
            if let (Some(from), Some(to)) = (from, to) {
                translate("hifi.signal.system.rateWarn", json!({"from":from,"to":to}))
            } else {
                translate("hifi.signal.system.rateUnknown", json!({}))
            }
        }
        Some("filters") => {
            if ok {
                translate("hifi.signal.system.filtersOk", json!({}))
            } else {
                translate("hifi.signal.system.filtersWarn", json!({"names":detail.unwrap_or("")}))
            }
        }
        Some("streamVolume") => {
            if ok {
                translate("hifi.signal.system.streamVolumeOk", json!({}))
            } else {
                translate("hifi.signal.system.streamVolumeWarn", json!({"volume":detail.unwrap_or("")}))
            }
        }
        Some("deviceVolume") => {
            if ok {
                translate("hifi.signal.system.deviceVolumeOk", json!({}))
            } else {
                translate("hifi.signal.system.deviceVolumeWarn", json!({"volume":detail.unwrap_or("")}))
            }
        }
        Some("otherStreams") => {
            if ok {
                translate("hifi.signal.system.otherStreamsOk", json!({}))
            } else {
                translate("hifi.signal.system.otherStreamsWarn", json!({"names":stream_names(detail,translate)}))
            }
        }
        Some("channels") => {
            if ok {
                return translate("hifi.signal.system.channelsOk", json!({}));
            }
            let from =
                channels_text(output.and_then(|format| format.get("channels")).and_then(Value::as_f64), translate);
            let to = channels_text(device.and_then(|format| format.get("channels")).and_then(Value::as_f64), translate);
            if let (Some(from), Some(to)) = (from, to) {
                translate("hifi.signal.system.channelsWarn", json!({"from":from,"to":to}))
            } else {
                translate("hifi.signal.system.channelsWarnPlain", json!({}))
            }
        }
        _ => String::new(),
    }
}
pub fn system_rate_hints(path: &Value, translate: &impl Fn(&str, Value) -> String) -> Vec<Value> {
    let Some(report) = path.get("system").filter(|report| report.is_object()) else { return Vec::new() };
    let Some(rate_check) = find_check(path, "rate") else { return Vec::new() };
    if rate_check.get("ok").and_then(Value::as_bool) != Some(false) {
        return Vec::new();
    }
    let mpv_rate = number(stage_format(path, "output").and_then(|format| format.get("sampleRate")));
    let rate = sample_rate(mpv_rate, translate).unwrap_or_default();
    let force_rate = number(report.get("forceRate"));
    if mpv_rate.is_some() && force_rate.is_some() && force_rate != mpv_rate {
        return vec![
            json!({"id":"forced","text":translate("hifi.signal.system.hintForced",json!({"forced":sample_rate(force_rate,translate).unwrap_or_default(),"rate":rate})),"snippet":null,"command":PIPEWIRE_UNFORCE_RATE_COMMAND}),
        ];
    }
    if is_system_device_unknown(report) || report.get("deviceRate").is_none_or(Value::is_null) {
        return Vec::new();
    }
    let allowed = report.get("allowedRates").and_then(Value::as_array).cloned().unwrap_or_default();
    if mpv_rate.is_some()
        && !allowed.is_empty()
        && !allowed.iter().filter_map(Value::as_f64).any(|allowed| Some(allowed) == mpv_rate)
    {
        return vec![
            json!({"id":"notAllowed","text":translate("hifi.signal.system.hintNotAllowed",json!({"rate":rate})),"snippet":pipewire_allowed_rates_snippet(mpv_rate),"command":null}),
        ];
    }
    if let Some(others) =
        find_check(path, "otherStreams").filter(|check| check.get("ok").and_then(Value::as_bool) == Some(false))
    {
        let detail = others.get("detail").and_then(Value::as_str);
        let busy = translate("hifi.signal.system.hintBusy", json!({"names":stream_names(detail,translate)}));
        let text = if lists_own_stream(detail) {
            translate(
                "hifi.signal.system.hintJoin",
                json!({"first":busy,"second":translate("hifi.signal.system.hintBusyOwn",json!({}))}),
            )
        } else {
            busy
        };
        return vec![json!({"id":"busy","text":text,"snippet":null,"command":null})];
    }
    vec![
        json!({"id":"noSwitch","text":translate("hifi.signal.system.hintNoSwitch",json!({"rate":rate})),"snippet":if allowed.is_empty(){json!(pipewire_allowed_rates_snippet(mpv_rate))}else{Value::Null},"command":null}),
    ]
}
