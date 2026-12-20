use serde_json::{Value, json};

fn usable(value: Option<f64>) -> bool {
    value.is_some_and(|value| value.is_finite() && value > 0.0)
}
fn number_text(value: f64) -> String {
    if value.fract() == 0.0 { format!("{}", value as i64) } else { format!("{value}") }
}
fn jnum(value: f64) -> Value {
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}
pub fn format_sample_rate(hz: Option<f64>, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    usable(hz).then(|| translate("hifi.signal.sampleRate", json!({"value":number_text(hz.unwrap()/1000.0)})))
}
pub fn format_dsd_rate(rate: Option<f64>, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    if !usable(rate) {
        return None;
    }
    let rate = rate.unwrap();
    if rate % 44100.0 == 0.0 {
        return Some(translate("hifi.signal.dsdRate", json!({"multiple":jnum(rate/44100.0)})));
    }
    if rate % 48000.0 == 0.0 {
        return Some(translate("hifi.signal.dsdRate", json!({"multiple":jnum(rate/48000.0)})));
    }
    Some(translate("hifi.signal.dsdRateMhz", json!({"value":number_text(rate/1_000_000.0)})))
}
pub fn format_bit_depth(bits: Option<f64>, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    usable(bits).then(|| translate("hifi.signal.bitDepth", json!({"bits":jnum(bits.unwrap())})))
}
fn is_float_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "float" || lower == "floatp" || lower == "double" || lower == "doublep"
}
pub fn format_sample_depth(format: &Value, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    if format.is_null() {
        return None;
    }
    let name = format.get("sampleFormat").and_then(Value::as_str).unwrap_or("").trim().to_owned();
    if is_float_name(&name) {
        let bits = if usable(format.get("bitDepth").and_then(Value::as_f64)) {
            format.get("bitDepth").and_then(Value::as_f64).unwrap()
        } else if name.to_ascii_lowercase().starts_with("double") {
            64.0
        } else {
            32.0
        };
        return Some(translate("hifi.signal.floatDepth", json!({"bits":jnum(bits)})));
    }
    let lower = name.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'f'
        && (lower[1..].starts_with("32") || lower[1..].starts_with("64"))
        && (lower.len() == 3 || lower.ends_with("le") || lower.ends_with("be") || lower.ends_with('p'))
    {
        return Some(translate(
            "hifi.signal.floatDepth",
            json!({"bits":jnum(lower[1..3].parse::<f64>().unwrap_or(32.0))}),
        ));
    }
    format_bit_depth(format.get("bitDepth").and_then(Value::as_f64), translate).or(if name.is_empty() {
        None
    } else {
        Some(name)
    })
}
pub fn format_channels(count: Option<f64>, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    if !usable(count) {
        return None;
    }
    let count = count.unwrap();
    if count == 1.0 {
        Some(translate("hifi.signal.channelsMono", json!({})))
    } else if count == 2.0 {
        Some(translate("hifi.signal.channelsStereo", json!({})))
    } else {
        Some(translate("hifi.signal.channelsCount", json!({"count":jnum(count)})))
    }
}
fn find_stage<'a>(path: &'a Value, id: &str) -> Option<&'a Value> {
    path.get("stages")
        .and_then(Value::as_array)?
        .iter()
        .find(|stage| stage.get("id").and_then(Value::as_str) == Some(id))
}
pub fn format_stage_format(stage: &Value, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    let format = stage.get("format")?;
    if format.is_null() {
        return None;
    }
    let dsd = format_dsd_rate(format.get("dsdRate").and_then(Value::as_f64), translate);
    let mut parts: Vec<Option<String>> = if stage.get("id").and_then(Value::as_str) == Some("source") {
        if dsd.is_some() {
            vec![dsd]
        } else {
            vec![
                format_sample_rate(format.get("sampleRate").and_then(Value::as_f64), translate),
                format_bit_depth(format.get("bitDepth").and_then(Value::as_f64), translate),
            ]
        }
    } else {
        vec![
            dsd,
            format_sample_rate(format.get("sampleRate").and_then(Value::as_f64), translate),
            format_sample_depth(format, translate),
        ]
    };
    parts.push(format_channels(format.get("channels").and_then(Value::as_f64), translate));
    let text = parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    (!text.is_empty()).then_some(text)
}
pub fn format_badge_format(path: &Value, translate: &impl Fn(&str, Value) -> String) -> Option<String> {
    let source = find_stage(path, "source").and_then(|stage| stage.get("format"));
    let output = find_stage(path, "output").and_then(|stage| stage.get("format"));
    if path.get("verdict").and_then(Value::as_str) == Some("dop") {
        if let Some(dsd) = format_dsd_rate(
            output
                .and_then(|format| format.get("dsdRate"))
                .and_then(Value::as_f64)
                .or_else(|| source.and_then(|format| format.get("dsdRate")).and_then(Value::as_f64)),
            translate,
        ) {
            return Some(dsd);
        }
    }
    let output = output.filter(|format| !format.is_null())?;
    let rate = format_sample_rate(output.get("sampleRate").and_then(Value::as_f64), translate);
    let source_bits = source
        .filter(|format| {
            !usable(format.get("dsdRate").and_then(Value::as_f64))
                && format.get("bitDepth").and_then(Value::as_f64).is_some_and(|bits| bits.is_finite() && bits > 1.0)
        })
        .and_then(|format| format_bit_depth(format.get("bitDepth").and_then(Value::as_f64), translate));
    let depth = if path.get("verdict").and_then(Value::as_str) == Some("converted") {
        format_sample_depth(output, translate)
    } else {
        source_bits
    };
    let text = [rate, depth].into_iter().flatten().collect::<Vec<_>>().join(" / ");
    (!text.is_empty()).then_some(text)
}
fn stage_conversions<'a>(path: &'a Value, id: &str) -> Vec<&'a str> {
    find_stage(path, id)
        .and_then(|stage| stage.get("conversions"))
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}
fn only_mpv_conversions(path: &Value, value_preserving_only: bool) -> bool {
    let conversions = path
        .get("stages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|stage| stage.get("id").and_then(Value::as_str) != Some("system"))
        .flat_map(|stage| {
            stage
                .get("conversions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    !conversions.is_empty()
        && conversions
            .iter()
            .all(|conversion| !value_preserving_only || matches!(conversion.as_str(), "float-to-int" | "to-float"))
}
pub fn is_value_preserving_path(path: &Value) -> bool {
    path.get("verdict").and_then(Value::as_str) == Some("converted")
        && only_mpv_conversions(path, true)
        && stage_conversions(path, "system").is_empty()
}
pub fn verdict_tone(verdict: &str) -> &'static str {
    if matches!(verdict, "bit-perfect" | "dop" | "rate-passthrough") { "accent" } else { "muted" }
}
pub fn signal_path_tone(path: &Value) -> &'static str {
    let value_preserving = is_value_preserving_path(path);
    if (path.get("verdict").and_then(Value::as_str) == Some("rate-passthrough") || value_preserving)
        && path
            .pointer("/system/checks")
            .and_then(Value::as_array)
            .is_some_and(|checks| checks.iter().any(|check| check.get("ok").and_then(Value::as_bool) != Some(true)))
    {
        return "muted";
    }
    if value_preserving { "accent" } else { verdict_tone(path.get("verdict").and_then(Value::as_str).unwrap_or("")) }
}
pub fn verdict_key(verdict: &str) -> &'static str {
    match verdict {
        "bit-perfect" => "bitPerfect",
        "dop" => "dop",
        "rate-passthrough" => "ratePassthrough",
        "converted" => "converted",
        "shared-mixer" => "sharedMixer",
        _ => "unknown",
    }
}
pub fn is_conversion_lossless(conversion: &str) -> bool {
    matches!(conversion, "dop" | "float-to-int" | "to-float")
}

pub fn verdict_label(verdict: &str, translate: &impl Fn(&str, Value) -> String) -> String {
    translate(&format!("hifi.signal.verdictShort.{}", verdict_key(verdict)), json!({}))
}
pub fn verdict_title(verdict: &str, translate: &impl Fn(&str, Value) -> String) -> String {
    translate(&format!("hifi.signal.verdict.{}", verdict_key(verdict)), json!({}))
}

fn only_mpv_conversion_kind(path: &Value, kind: &str) -> bool {
    let conversions = path
        .get("stages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|stage| stage.get("id").and_then(Value::as_str) != Some("system"))
        .flat_map(|stage| {
            stage
                .get("conversions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    !conversions.is_empty() && conversions.iter().all(|conversion| conversion == kind)
}

pub fn verdict_description(path: &Value, translate: &impl Fn(&str, Value) -> String, platform: Option<&str>) -> String {
    let verdict = path.get("verdict").and_then(Value::as_str).unwrap_or("");
    if verdict == "shared-mixer" {
        let system = path.get("system").filter(|system| system.is_object());
        if system.is_some_and(crate::is_system_device_unknown) {
            return translate("hifi.signal.verdictDesc.sharedMixerVirtual", json!({}));
        }
        if system.is_some() && system.and_then(|system| system.get("deviceRate")).is_none_or(Value::is_null) {
            return translate("hifi.signal.verdictDesc.sharedMixerUnknownRate", json!({}));
        }
        if system.is_some() {
            return translate("hifi.signal.verdictDesc.sharedMixerPipewire", json!({}));
        }
        if platform == Some("linux") {
            return translate("hifi.signal.verdictDesc.sharedMixerLinux", json!({}));
        }
        if path.pointer("/output/exclusive").is_some_and(|value| value == &Value::Bool(true)) {
            return translate("hifi.signal.verdictDesc.sharedMixerExclusiveOn", json!({}));
        }
    }
    if verdict == "converted" {
        if only_mpv_conversion_kind(path, "float-to-int") {
            return translate("hifi.signal.verdictDesc.convertedFloatToInt", json!({}));
        }
        if only_mpv_conversion_kind(path, "to-float") {
            return translate("hifi.signal.verdictDesc.convertedToFloat", json!({}));
        }
    }
    translate(&format!("hifi.signal.verdictDesc.{}", verdict_key(verdict)), json!({}))
}

pub fn stage_label(id: &str, translate: &impl Fn(&str, Value) -> String) -> String {
    let key = match id {
        "source" => "source",
        "transport" => "transport",
        "decode" => "decode",
        "process" => "process",
        "output" => "output",
        "system" => "system",
        _ => id,
    };
    translate(&format!("hifi.signal.stage.{key}"), json!({}))
}
pub fn stage_status_label(status: &str, translate: &impl Fn(&str, Value) -> String) -> String {
    let key = match status {
        "passthrough" => "passthrough",
        "converted" => "converted",
        "bypassed" => "bypassed",
        _ => "unknown",
    };
    translate(&format!("hifi.signal.status.{key}"), json!({}))
}

pub fn format_hifi_badge(path: &Value, translate: &impl Fn(&str, Value) -> String, deferred: bool) -> Value {
    let chip = translate("hifi.player.badgeChip", json!({}));
    if deferred {
        return json!({"text":chip,"shortText":chip,"chipText":chip});
    }
    let verdict = verdict_label(path.get("verdict").and_then(Value::as_str).unwrap_or(""), translate);
    let format = format_badge_format(path, translate);
    let short = translate("hifi.player.badge", json!({"verdict":verdict}));
    let text = format.as_ref().map_or_else(
        || short.clone(),
        |format| translate("hifi.player.badgeWithFormat", json!({"verdict":verdict,"format":format})),
    );
    json!({"text":text,"shortText":short,"chipText":chip})
}

fn format_of_stage<'a>(path: &'a Value, id: &str) -> Option<&'a Value> {
    find_stage(path, id).and_then(|stage| stage.get("format")).filter(|format| !format.is_null())
}
fn find_check<'a>(path: &'a Value, id: &str) -> Option<&'a Value> {
    path.pointer("/system/checks")?.as_array()?.iter().find(|check| check.get("id").and_then(Value::as_str) == Some(id))
}

pub fn describe_conversion(
    conversion: &str,
    path: &Value,
    translate: &impl Fn(&str, Value) -> String,
    stage_id: Option<&str>,
) -> String {
    let in_system = stage_id == Some("system");
    let decoded = format_of_stage(path, if in_system { "output" } else { "decode" });
    let output = format_of_stage(path, if in_system { "system" } else { "output" });
    let between = |key: &str, from: Option<String>, to: Option<String>| {
        if let (Some(from), Some(to)) = (from, to) {
            translate(&format!("hifi.signal.conversion.{key}"), json!({"from":from,"to":to}))
        } else {
            translate(&format!("hifi.signal.conversion.{key}Plain"), json!({}))
        }
    };
    match conversion {
        "resample" => between(
            "resample",
            decoded.and_then(|format| format_sample_rate(format.get("sampleRate").and_then(Value::as_f64), translate)),
            output.and_then(|format| format_sample_rate(format.get("sampleRate").and_then(Value::as_f64), translate)),
        ),
        "format" => between(
            "format",
            decoded.map(|format| format_sample_depth(format, translate)).flatten(),
            output.map(|format| format_sample_depth(format, translate)).flatten(),
        ),
        "float-to-int" => translate("hifi.signal.conversion.floatToInt", json!({})),
        "to-float" => between(
            "toFloat",
            decoded.map(|format| format_sample_depth(format, translate)).flatten(),
            output.map(|format| format_sample_depth(format, translate)).flatten(),
        ),
        "channels" => between(
            "channels",
            decoded.and_then(|format| format_channels(format.get("channels").and_then(Value::as_f64), translate)),
            output.and_then(|format| format_channels(format.get("channels").and_then(Value::as_f64), translate)),
        ),
        "dsd-to-pcm" => translate("hifi.signal.conversion.dsdToPcm", json!({})),
        "dop" => translate("hifi.signal.conversion.dop", json!({})),
        "volume" => {
            if in_system {
                let volume = ["streamVolume", "deviceVolume"]
                    .iter()
                    .filter_map(|id| find_check(path, id))
                    .filter(|check| {
                        check.get("ok").and_then(Value::as_bool) != Some(true)
                            && check.get("detail").and_then(Value::as_str).is_some_and(|detail| !detail.is_empty())
                    })
                    .filter_map(|check| check.get("detail").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(", ");
                if volume.is_empty() {
                    translate("hifi.signal.conversion.volumePipewirePlain", json!({}))
                } else {
                    translate("hifi.signal.conversion.volumePipewire", json!({"volume":volume}))
                }
            } else {
                let volume = find_stage(path, "process")
                    .and_then(|stage| stage.get("detail"))
                    .and_then(Value::as_str)
                    .filter(|detail| !detail.is_empty());
                volume.map_or_else(
                    || translate("hifi.signal.conversion.volumePlain", json!({})),
                    |volume| translate("hifi.signal.conversion.volume", json!({"volume":volume})),
                )
            }
        }
        "shared-mixer" => translate("hifi.signal.conversion.sharedMixer", json!({})),
        "filter" => {
            let names = find_check(path, "filters")
                .and_then(|check| check.get("detail"))
                .and_then(Value::as_str)
                .filter(|detail| !detail.is_empty());
            names.map_or_else(
                || translate("hifi.signal.conversion.filterPlain", json!({})),
                |names| translate("hifi.signal.conversion.filter", json!({"names":names})),
            )
        }
        _ => translate(&format!("hifi.signal.conversion.{conversion}"), json!({})),
    }
}

pub fn describe_stage(
    stage: &Value,
    path: &Value,
    origin: Option<&str>,
    translate: &impl Fn(&str, Value) -> String,
    platform: Option<&str>,
) -> Value {
    let id = stage.get("id").and_then(Value::as_str).unwrap_or("");
    if id == "transport" && origin.is_some() {
        return json!(translate(
            if origin == Some("navidrome") { "hifi.signal.transportNavidrome" } else { "hifi.signal.transportLocal" },
            json!({})
        ));
    }
    if id == "process" && stage.get("status").and_then(Value::as_str) == Some("bypassed") {
        return json!(translate("hifi.signal.processBypassed", json!({})));
    }
    if id == "output" && stage.get("status").and_then(Value::as_str) != Some("unknown") {
        let shared = stage
            .get("conversions")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some("shared-mixer")))
            || path.get("system").is_some_and(|system| system.is_object());
        return json!(translate(
            if shared {
                "hifi.signal.outputShared"
            } else if platform == Some("linux") {
                "hifi.signal.outputDirect"
            } else {
                "hifi.signal.outputExclusive"
            },
            json!({})
        ));
    }
    if id == "system" {
        return json!(translate("hifi.signal.systemReported", json!({})));
    }
    Value::Null
}
