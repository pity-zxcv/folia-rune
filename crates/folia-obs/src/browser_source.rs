use base64::Engine;
use serde_json::{Map, Value};

pub const OBS_SPECTRUM_BIN_LIMIT: usize = 256;
const FINGERPRINT_SEED: i32 = 2166136261u32 as i32;
const FNV_PRIME: i32 = 16777619;

fn fold_string(mut hash: i32, value: &str) -> i32 {
    for unit in value.encode_utf16() {
        hash = (hash ^ i32::from(unit)).wrapping_mul(FNV_PRIME);
    }
    hash
}

/// ECMAScript `String(number)` formatting. `{:e}` supplies the same shortest significant digits;
/// the branches below are the spec's fixed-versus-exponent layout rules.
fn js_number_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value == f64::INFINITY {
        return "Infinity".to_owned();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }

    let negative = value.is_sign_negative();
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap();
    let digits: String = mantissa.chars().filter(|character| *character != '.').collect();
    let digit_count = digits.len() as i32;
    let decimal_point = exponent.parse::<i32>().unwrap() + 1;
    let sign = if negative { "-" } else { "" };

    let body = if digit_count <= decimal_point && decimal_point <= 21 {
        let mut out = digits.clone();
        out.push_str(&"0".repeat((decimal_point - digit_count) as usize));
        out
    } else if 0 < decimal_point && decimal_point <= 21 {
        format!("{}.{}", &digits[..decimal_point as usize], &digits[decimal_point as usize..])
    } else if -6 < decimal_point && decimal_point <= 0 {
        format!("0.{}{}", "0".repeat((-decimal_point) as usize), digits)
    } else {
        let coefficient = if digit_count == 1 { digits.clone() } else { format!("{}.{}", &digits[..1], &digits[1..]) };
        let exponent_sign = if decimal_point - 1 >= 0 { "+" } else { "" };
        format!("{coefficient}e{exponent_sign}{}", decimal_point - 1)
    };
    format!("{sign}{body}")
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.as_f64().map_or_else(|| value.to_string(), js_number_string),
        Value::String(value) => value.clone(),
        Value::Array(_) | Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn sorted_keys_utf16(object: &Map<String, Value>) -> Vec<&str> {
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
    keys
}

fn fingerprint_node(value: &Value) -> i32 {
    match value {
        Value::Array(entries) => {
            let mut hash = fold_string(FINGERPRINT_SEED, "\0[");
            for entry in entries {
                hash = fold_value(hash, entry);
            }
            fold_string(hash, "\0]")
        }
        Value::Object(object) => {
            let mut hash = fold_string(FINGERPRINT_SEED, "\0{");
            for key in sorted_keys_utf16(object) {
                hash = fold_value(fold_string(hash, key), &object[key]);
            }
            fold_string(hash, "\0}")
        }
        _ => unreachable!("fingerprintNode is only called for objects"),
    }
}

fn fold_value(hash: i32, value: &Value) -> i32 {
    match value {
        Value::Null => fold_string(hash, "\0null"),
        Value::Array(_) | Value::Object(_) => (hash ^ fingerprint_node(value)).wrapping_mul(FNV_PRIME),
        primitive => {
            if let Value::String(text) = primitive {
                if text.encode_utf16().count() >= 4096 {
                    let fingerprint = fold_string(FINGERPRINT_SEED, text);
                    return (hash ^ fingerprint).wrapping_mul(FNV_PRIME);
                }
            }
            let kind = match primitive {
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Null | Value::Array(_) | Value::Object(_) => unreachable!(),
            };
            fold_string(fold_string(hash, &format!("\0{kind}")), &js_string(primitive))
        }
    }
}

/// `buildObsBrowserSourceConfigSignature`: deterministic FNV folding, ignoring `updatedAt` and object key order.
pub fn build_obs_browser_source_config_signature(config: &Value) -> String {
    let mut hash = FINGERPRINT_SEED;
    if let Some(object) = config.as_object() {
        for key in sorted_keys_utf16(object) {
            if key == "updatedAt" {
                continue;
            }
            hash = fold_value(fold_string(hash, key), &object[key]);
        }
    }
    radix36(hash as u32)
}

fn radix36(mut value: u32) -> String {
    if value == 0 {
        return "0".to_owned();
    }
    let mut chars = Vec::new();
    while value != 0 {
        let digit = (value % 36) as u8;
        chars.push(if digit < 10 { b'0' + digit } else { b'a' + digit - 10 } as char);
        value /= 36;
    }
    chars.iter().rev().collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObsBrowserSourceConfigPublication {
    pub config: Value,
    pub signature: String,
}

#[derive(Debug, Default)]
pub struct ObsBrowserSourceConfigPublicationTracker {
    last_published_signature: Option<String>,
    pending_signature: Option<String>,
}

impl ObsBrowserSourceConfigPublicationTracker {
    pub fn prepare(&mut self, enabled: bool, config: Value) -> Option<ObsBrowserSourceConfigPublication> {
        if !enabled {
            self.reset();
            return None;
        }
        let signature = build_obs_browser_source_config_signature(&config);
        if Some(&signature) == self.last_published_signature.as_ref()
            || Some(&signature) == self.pending_signature.as_ref()
        {
            return None;
        }
        self.pending_signature = Some(signature.clone());
        Some(ObsBrowserSourceConfigPublication { config, signature })
    }

    pub fn mark_published(&mut self, signature: &str) {
        if self.pending_signature.as_deref() == Some(signature) {
            self.pending_signature = None;
            self.last_published_signature = Some(signature.to_owned());
        }
    }

    pub fn mark_failed(&mut self, signature: &str) {
        if self.pending_signature.as_deref() == Some(signature) {
            self.pending_signature = None;
        }
    }

    pub fn reset(&mut self) {
        self.last_published_signature = None;
        self.pending_signature = None;
    }
}

fn insert_if_present(out: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    if let Some(value) = value {
        out.insert(key.to_owned(), value.clone());
    }
}

/// `buildLegacyObsBrowserSourceBackgroundConfig`; absent optional branches are omitted as upstream undefined.
pub fn build_legacy_obs_browser_source_background_config(background: &Value) -> Value {
    let mut out = Map::new();
    insert_if_present(&mut out, "visualizerBackgroundMode", background.get("mode"));
    insert_if_present(&mut out, "backgroundOpacity", background.get("common").and_then(|value| value.get("opacity")));
    insert_if_present(&mut out, "transparentBackground", background.get("transparent"));
    insert_if_present(
        &mut out,
        "useCoverColorBg",
        background.get("common").and_then(|value| value.get("useCoverColorBg")),
    );
    insert_if_present(
        &mut out,
        "disableGeometricBackground",
        background.get("common").and_then(|value| value.get("disableGeometricBackground")),
    );
    insert_if_present(
        &mut out,
        "disableVignette",
        background.get("common").and_then(|value| value.get("disableVignette")),
    );
    insert_if_present(&mut out, "monetBackgroundTuning", background.get("monet").and_then(|value| value.get("tuning")));
    insert_if_present(&mut out, "monetBackgroundImage", background.get("customImage"));
    insert_if_present(&mut out, "urlBackgroundList", background.get("url").and_then(|value| value.get("items")));
    insert_if_present(
        &mut out,
        "urlBackgroundSelectedId",
        background.get("url").and_then(|value| value.get("selectedId")),
    );
    out.into()
}

fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

/// `buildObsBrowserSourceClock`: only the published lyric offset is shifted; the media clock itself is unchanged.
pub fn build_obs_browser_source_clock(clock: &Value, clip_start_ms: f64) -> Value {
    let mut out = clock.as_object().cloned().unwrap_or_default();
    let offset = clock.get("lyricOffsetMs").and_then(Value::as_f64).unwrap_or(0.0) - clip_start_ms;
    out.insert("lyricOffsetMs".to_owned(), number(offset));
    out.into()
}

/// `resolveObsBrowserSourceClockTime` with `nowMs` explicit.
pub fn resolve_obs_browser_source_clock_time(clock: Option<&Value>, now_ms: f64) -> f64 {
    let Some(clock) = clock else { return 0.0 };
    let offset_sec = clock.get("lyricOffsetMs").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
    let current_time = clock.get("currentTime").and_then(Value::as_f64).unwrap_or(0.0);
    if clock.get("playerState").and_then(Value::as_str) != Some("PLAYING") {
        return current_time - offset_sec;
    }
    let elapsed = ((now_ms - clock.get("sentAtMs").and_then(Value::as_f64).unwrap_or(0.0)) / 1000.0).max(0.0);
    let playback_rate = clock.get("playbackRate").and_then(Value::as_f64).filter(|value| *value != 0.0).unwrap_or(1.0);
    let next_time = current_time + elapsed * playback_rate;
    let duration = clock.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
    (if duration > 0.0 { duration.min(next_time) } else { next_time }) - offset_sec
}

/// `resolveMainWindowVisualizerMode`.
pub fn resolve_main_window_visualizer_mode<'a>(
    visualizer_mode: &'a str,
    is_obs_browser_source_rendering: bool,
    keep_main_window_animation: bool,
) -> &'a str {
    if is_obs_browser_source_rendering && !keep_main_window_animation { "still" } else { visualizer_mode }
}

/// `downsampleObsSpectrum`, including bucket averaging and JavaScript rounding for byte values.
pub fn downsample_obs_spectrum(value: &[u8], limit: usize) -> Vec<u8> {
    if value.is_empty() {
        return Vec::new();
    }
    if value.len() <= limit {
        return value.to_vec();
    }
    let mut result = Vec::with_capacity(limit);
    let bucket_size = value.len() as f64 / limit as f64;
    for bucket in 0..limit {
        let start = (bucket as f64 * bucket_size).floor() as usize;
        let end = (start + 1).max(((bucket + 1) as f64 * bucket_size).floor() as usize);
        let mut sum = 0u32;
        let mut count = 0usize;
        for index in start..end.min(value.len()) {
            sum += u32::from(value[index]);
            count += 1;
        }
        result.push((sum as f64 / count.max(1) as f64).round() as u8);
    }
    result
}

pub fn is_obs_browser_source_blob_cover_url(cover_url: Option<&str>) -> bool {
    cover_url.is_some_and(|url| url.starts_with("blob:"))
}

/// `resolvePublishedObsCoverUrl`: only the inline copy made from this exact blob URL may answer for it.
pub fn resolve_published_obs_cover_url(
    cover_url: Option<&str>,
    inlined_source: Option<&str>,
    inlined_url: Option<&str>,
) -> Option<String> {
    if !is_obs_browser_source_blob_cover_url(cover_url) {
        return cover_url.map(str::to_owned);
    }
    if inlined_source == cover_url { inlined_url.map(str::to_owned) } else { None }
}

pub fn encode_obs_data_url(mime_type: &str, bytes: &[u8]) -> String {
    let mime = if mime_type.is_empty() { "application/octet-stream" } else { mime_type };
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Native host boundary for `resolveObsBrowserSourceCoverUrl`: blob bytes are supplied by the app host;
/// non-blob URLs pass through unchanged exactly as upstream.
pub fn resolve_obs_browser_source_cover_url(cover_url: Option<&str>, blob_data_url: Option<&str>) -> Option<String> {
    if !is_obs_browser_source_blob_cover_url(cover_url) {
        return cover_url.map(str::to_owned);
    }
    blob_data_url.map(str::to_owned)
}

/// `resolveObsBrowserSourceImageAsset` after the host has inlined blob bytes.
pub fn resolve_obs_browser_source_image_asset(image: &Value, blob_data_url: Option<&str>) -> Value {
    let mut out = image.as_object().cloned().unwrap_or_default();
    let original = image.get("url").and_then(Value::as_str);
    let resolved =
        resolve_obs_browser_source_cover_url(original, blob_data_url).or_else(|| original.map(str::to_owned));
    if let Some(resolved) = resolved {
        out.insert("url".to_owned(), Value::String(resolved));
    }
    out.into()
}

pub fn resolve_obs_browser_source_image_assets(
    images: Option<&[Value]>,
    blob_data_urls: &[Option<String>],
) -> Vec<Value> {
    images
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .map(|(index, image)| {
            resolve_obs_browser_source_image_asset(image, blob_data_urls.get(index).and_then(|value| value.as_deref()))
        })
        .collect()
}
