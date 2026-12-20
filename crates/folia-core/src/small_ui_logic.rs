//! Small upstream UI/service helpers grouped only by their shared lack of host state.

use serde_json::Value;
use std::collections::HashMap;

pub const NEUTRAL_PLATFORM_MARK_COLOR: &str = "#5d5d66";

pub fn external_source_name(translate: impl Fn(&str) -> Option<String>, source_id: &str) -> String {
    translate(&format!("externalSources.sourceNames.{source_id}")).unwrap_or_else(|| source_id.to_owned())
}

pub fn login_method_icon(icon_key: &str, asset_url: impl Fn(&str) -> Option<String>) -> String {
    if icon_key.starts_with("folia-mod://") || icon_key.starts_with("https://") || icon_key.starts_with("data:image/") {
        return icon_key.to_owned();
    }
    asset_url(&format!("../../assets/providers/{icon_key}.svg")).unwrap_or_default()
}

pub fn resolve_platform_mark(
    declared_letter: Option<&str>,
    declared_color: Option<&str>,
    label: &str,
) -> (String, String) {
    if let (Some(letter), Some(color)) = (declared_letter, declared_color) {
        return (letter.to_owned(), color.to_owned());
    }
    (
        label.trim().chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_else(|| "?".to_owned()),
        NEUTRAL_PLATFORM_MARK_COLOR.to_owned(),
    )
}

pub fn folium_provider_id(id: &str) -> String {
    format!("folium.{}", id.replace(':', "."))
}

pub fn is_folium_provider_id(provider_id: &str) -> bool {
    provider_id.starts_with("folium.")
}

#[derive(Clone, Copy)]
pub struct PerfCheckSettings<'a> {
    pub frame_rate: &'a str,
    pub scale: f64,
    pub antialias: &'a str,
}

pub fn perf_setting_labels(
    settings: PerfCheckSettings<'_>,
    translate: impl Fn(&str, Option<Value>) -> String,
) -> Vec<String> {
    let frame = if settings.frame_rate == "off" {
        translate("perfCheck.frameRateOff", None)
    } else {
        translate("perfCheck.frameRateCap", Some(serde_json::json!({"fps":settings.frame_rate})))
    };
    vec![
        frame,
        translate("perfCheck.scale", Some(serde_json::json!({"percent":(settings.scale * 100.0).round() as i64}))),
        translate(&format!("perfCheck.antialias_{}", settings.antialias), None),
    ]
}

pub fn perf_settings_line(
    settings: PerfCheckSettings<'_>,
    translate: impl Fn(&str, Option<Value>) -> String,
) -> String {
    perf_setting_labels(settings, &translate).join(&translate("perfCheck.listSeparator", None))
}

/// Host-object-identity adaptation of upstream's WeakMap. The host supplies a stable identity for
/// each exact queue object rather than serializing or comparing songs by value.
pub struct PersonalFmLandings {
    callbacks: HashMap<usize, Box<dyn FnOnce()>>,
}

impl Default for PersonalFmLandings {
    fn default() -> Self {
        Self { callbacks: HashMap::new() }
    }
}

impl PersonalFmLandings {
    pub fn register(&mut self, queue_identity: usize, callback: Box<dyn FnOnce()>) {
        self.callbacks.insert(queue_identity, callback);
    }

    pub fn take(&mut self, queue_identity: usize) -> Option<Box<dyn FnOnce()>> {
        self.callbacks.remove(&queue_identity)
    }
}

pub fn ponder_timeline_seeks(iteration_current_time: f64, at_ms: f64) -> Vec<(f64, bool)> {
    let mut seeks = Vec::new();
    if at_ms < iteration_current_time {
        seeks.push((0.0, true));
    }
    seeks.push((at_ms, true));
    seeks
}

pub fn loop_mode_icon_name(loop_mode: &str) -> &'static str {
    match loop_mode {
        "off" => "off",
        "one" => "one",
        _ => "all",
    }
}

pub fn loop_mode_label_name(loop_mode: &str) -> &'static str {
    match loop_mode {
        "off" => "loopOff",
        "one" => "loopOne",
        _ => "loopAll",
    }
}

pub fn playback_route_summary(hifi_verdict: Option<&str>, web_transcode: &str) -> Option<&'static str> {
    if let Some(verdict) = hifi_verdict {
        if verdict == "bit-perfect" || verdict == "dop" {
            return Some("nativePassthrough");
        }
        return Some(if verdict == "unknown" { "nativeUnconfirmed" } else { "nativeProcessed" });
    }
    match web_transcode {
        "transcoded" => Some("transcoded"),
        "notTranscoded" => Some("webEngine"),
        _ => None,
    }
}

pub fn normalize_search_text(value: &str) -> String {
    value.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn split_words(value: &str) -> Vec<String> {
    if value.is_empty() {
        Vec::new()
    } else {
        value.split(' ').filter(|word| !word.is_empty()).map(str::to_owned).collect()
    }
}

pub fn filter_remote_queue(search_texts: &[&str], query: &str) -> Vec<usize> {
    let normalized = normalize_search_text(query);
    let words = split_words(&normalized);
    search_texts
        .iter()
        .enumerate()
        .filter_map(|(index, text)| words.iter().all(|word| text.contains(word)).then_some(index))
        .collect()
}

pub fn parse_number_text(text: &str) -> Option<f64> {
    let normalized: String =
        text.trim().chars().map(|ch| if matches!(ch, ',' | '，' | '。' | '．') { '.' } else { ch }).collect();
    let unsigned = normalized.strip_prefix(['+', '-']).unwrap_or(&normalized);
    let valid = if let Some((before, after)) = unsigned.split_once('.') {
        (!before.is_empty() || !after.is_empty())
            && before.chars().all(|ch| ch.is_ascii_digit())
            && after.chars().all(|ch| ch.is_ascii_digit())
    } else {
        !unsigned.is_empty() && unsigned.chars().all(|ch| ch.is_ascii_digit())
    };
    if !valid {
        return None;
    }
    normalized.parse::<f64>().ok().filter(|value| value.is_finite())
}
