use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub const BUILTIN_VISUALIZER_MODES: [&str; 19] = [
    "cadenza", "cappella", "claddagh", "classic", "diorama", "nebbia", "fume", "hanabi", "lumiere", "machi",
    "metaphor", "monet", "partita", "pendolo", "sonnet", "still", "tempera", "tilt", "tune",
];

pub fn builtin_visualizer_modes() -> &'static [&'static str; 19] {
    &BUILTIN_VISUALIZER_MODES
}

pub fn normalize_random_visualizer_modes(value: &Value) -> Vec<String> {
    let selected: Vec<&str> =
        value.as_array().map(|items| items.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let modes: Vec<String> = BUILTIN_VISUALIZER_MODES
        .iter()
        .filter(|mode| selected.contains(*mode))
        .map(|mode| (*mode).to_owned())
        .collect();
    if modes.is_empty() { BUILTIN_VISUALIZER_MODES.iter().map(|mode| (*mode).to_owned()).collect() } else { modes }
}

/// `pickRandomVisualizerMode` with the random source injected, exactly like upstream's testable default.
pub fn pick_random_visualizer_mode_with(modes: &[String], current: &str, mut random: impl FnMut() -> f64) -> String {
    let selected = normalize_random_visualizer_modes(&json!(modes));
    let alternatives: Vec<&String> = selected.iter().filter(|mode| mode.as_str() != current).collect();
    let candidates: Vec<&String> = if alternatives.is_empty() { selected.iter().collect() } else { alternatives };
    let index = (random() * candidates.len() as f64).floor() as usize;
    candidates.get(index).map_or_else(|| "classic".to_owned(), |mode| (*mode).clone())
}

fn number_is(value: Option<&Value>, expected: f64) -> bool {
    value.and_then(Value::as_f64).is_some_and(|actual| actual == expected)
}

fn numeric_scale(value: Option<&Value>) -> Option<f64> {
    const SCALES: [f64; 5] = [0.5, 0.75, 1.0, 1.5, 2.0];
    let number = value?.as_f64()?;
    SCALES.into_iter().find(|scale| *scale == number)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LyricRenderQuality {
    pub scale: f64,
    pub antialias: &'static str,
}

pub fn normalize_lyric_render_quality(raw: &Value) -> Value {
    let input = raw.as_object();
    let scale = numeric_scale(input.and_then(|object| object.get("scale"))).unwrap_or(1.0);
    let antialias = input
        .and_then(|object| object.get("antialias"))
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "auto" | "on" | "off"))
        .unwrap_or("auto");
    json!({ "scale": scale, "antialias": antialias })
}

pub fn normalize_lyric_render_override(raw: &Value) -> Value {
    let input = raw.as_object();
    let scale = numeric_scale(input.and_then(|object| object.get("scale"))).map_or(Value::from("global"), Value::from);
    let antialias = input
        .and_then(|object| object.get("antialias"))
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "on" | "off"))
        .unwrap_or("global");
    json!({ "scale": scale, "antialias": antialias })
}

pub fn resolve_lyric_render_quality(global: &Value, override_value: Option<&Value>) -> Value {
    let global_scale = global.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
    let global_antialias = global.get("antialias").and_then(Value::as_str).unwrap_or("auto");
    let scale = override_value
        .and_then(|value| value.get("scale"))
        .filter(|value| !value.is_string() || value.as_str() != Some("global"))
        .and_then(Value::as_f64)
        .unwrap_or(global_scale);
    let antialias = override_value
        .and_then(|value| value.get("antialias"))
        .and_then(Value::as_str)
        .filter(|value| *value != "global")
        .unwrap_or(global_antialias);
    json!({ "scale": scale, "antialias": antialias })
}

pub fn resolve_lyric_pixel_ratio(base: f64, scale: f64, max: f64) -> f64 {
    let safe_base = if base.is_finite() && base > 0.0 { base } else { 1.0 };
    let ratio = safe_base * scale;
    if scale > 1.0 { safe_base.max(ratio.min(max)) } else { ratio }
}

pub fn resolve_lyric_antialias(antialias: &str, style_default: bool) -> bool {
    if antialias == "auto" { style_default } else { antialias == "on" }
}

fn clamp_number(value: Option<&Value>, fallback: f64, min: f64, max: f64) -> f64 {
    value.and_then(Value::as_f64).filter(|number| number.is_finite()).map_or(fallback, |number| number.clamp(min, max))
}

fn pick_boolean(value: Option<&Value>, fallback: bool) -> bool {
    value.and_then(Value::as_bool).unwrap_or(fallback)
}

/// `normalizeLumiereTuning`; the output object follows the upstream literal's key order.
pub fn normalize_lumiere_tuning(value: &Value) -> Value {
    let empty = Map::new();
    let raw = value.as_object().unwrap_or(&empty);
    let fog_octaves = clamp_number(raw.get("fogOctaves"), 5.0, 2.0, 6.0).round();
    let render_quality = raw
        .get("renderQuality")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "full" | "balanced" | "low"))
        .unwrap_or("full");
    json!({
        "render": normalize_lyric_render_override(raw.get("render").unwrap_or(&Value::Null)),
        "lightIntensity": clamp_number(raw.get("lightIntensity"), 1.0, 0.3, 2.0),
        "audioResponse": clamp_number(raw.get("audioResponse"), 1.0, 0.0, 2.0),
        "fogDensity": clamp_number(raw.get("fogDensity"), 1.0, 0.0, 2.0),
        "darkField": clamp_number(raw.get("darkField"), 0.75, 0.0, 1.0),
        "moteAmount": clamp_number(raw.get("moteAmount"), 1.0, 0.0, 2.0),
        "bloom": clamp_number(raw.get("bloom"), 1.0, 0.0, 2.0),
        "textBloom": clamp_number(raw.get("textBloom"), 1.0, 0.0, 2.0),
        "unlitOpacity": clamp_number(raw.get("unlitOpacity"), 0.22, 0.05, 0.6),
        "windowNeighbors": if number_is(raw.get("windowNeighbors"), 1.0) { 1.0 } else if number_is(raw.get("windowNeighbors"), 2.0) { 2.0 } else { 2.0 },
        "decay": clamp_number(raw.get("decay"), 1.0, 0.0, 2.0),
        "echo": clamp_number(raw.get("echo"), 1.0, 0.0, 2.0),
        "fogOctaves": fog_octaves,
        "lineArt": pick_boolean(raw.get("lineArt"), true),
        "frontBokeh": pick_boolean(raw.get("frontBokeh"), true),
        "trails": pick_boolean(raw.get("trails"), true),
        "hideTrails": pick_boolean(raw.get("hideTrails"), false),
        "seamlessTransitions": pick_boolean(raw.get("seamlessTransitions"), true),
        "overlayFrame": pick_boolean(raw.get("overlayFrame"), true),
        "textOnly": pick_boolean(raw.get("textOnly"), false),
        "keywordColors": pick_boolean(raw.get("keywordColors"), true),
        "themeIcons": pick_boolean(raw.get("themeIcons"), true),
        "themeColorMix": clamp_number(raw.get("themeColorMix"), 0.3, 0.0, 1.0),
        "renderQuality": render_quality,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CardPosition {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CardViewport {
    pub width: f64,
    pub height: f64,
    pub card_width: f64,
    pub card_height: f64,
}

const MARGIN: f64 = 24.0;

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.clamp(min, max)
}

pub fn normalize_card_position(value: &Value) -> Option<CardPosition> {
    let object = value.as_object()?;
    let x = object.get("x")?.as_f64()?;
    let y = object.get("y")?.as_f64()?;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    Some(CardPosition { x: clamp(x, 0.0, 1.0), y: clamp(y, 0.0, 1.0) })
}

pub fn card_position_bounds(viewport: CardViewport) -> [f64; 4] {
    let left = MARGIN.min(((viewport.width - viewport.card_width) / 2.0).max(0.0));
    let top = MARGIN.min(((viewport.height - viewport.card_height) / 2.0).max(0.0));
    let right = left.max(viewport.width - viewport.card_width - MARGIN);
    let bottom = top.max(viewport.height - viewport.card_height - MARGIN);
    [left, top, right, bottom]
}

pub fn clamp_card_point(point: CardPosition, viewport: CardViewport) -> CardPosition {
    let [left, top, right, bottom] = card_position_bounds(viewport);
    CardPosition { x: clamp(point.x, left, right), y: clamp(point.y, top, bottom) }
}

pub fn resolve_card_point(position: Option<CardPosition>, viewport: CardViewport, bottom: f64) -> CardPosition {
    let [left, top, right, bottom_bound] = card_position_bounds(viewport);
    if let Some(position) = position {
        CardPosition { x: left + position.x * (right - left), y: top + position.y * (bottom_bound - top) }
    } else {
        clamp_card_point(CardPosition { x: MARGIN, y: viewport.height - viewport.card_height - bottom }, viewport)
    }
}

pub fn relative_card_position(point: CardPosition, viewport: CardViewport) -> CardPosition {
    let [left, top, right, bottom] = card_position_bounds(viewport);
    let clamped = clamp_card_point(point, viewport);
    CardPosition {
        x: if right > left { (clamped.x - left) / (right - left) } else { 0.0 },
        y: if bottom > top { (clamped.y - top) / (bottom - top) } else { 0.0 },
    }
}
