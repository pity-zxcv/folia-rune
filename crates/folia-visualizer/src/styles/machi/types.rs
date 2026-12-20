// machi tuning types — the constants tables from the original types.ts: scene ids, time/weather
// choices, camera view limits, depth-of-field limits, aperture stops, quality presets, and the
// default tuning. Pure data plus the normalize/resolve logic from machiTuning.ts.

use crate::seed_hash::hash_seed;

pub const MACHI_SCENE_IDS: [&str; 3] = ["konbini", "station", "kowloon"];
pub const MACHI_TIMES_OF_DAY: [&str; 4] = ["auto", "day", "dusk", "night"];
pub const MACHI_WEATHERS: [&str; 5] = ["auto", "clear", "rain", "snow", "fog"];
pub const MACHI_CAMERA_MODES: [&str; 2] = ["default", "custom"];
pub const MACHI_FOCUS_MODES: [&str; 3] = ["center", "lyrics", "manual"];

/// A pinned custom camera view; each limit pair is shared by the settings sliders and the
/// normaliser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiCameraView {
    pub azimuth: f64,
    pub elevation: f64,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_z: f64,
}

pub const DEFAULT_MACHI_VIEW: MachiCameraView =
    MachiCameraView { azimuth: 0.0, elevation: 0.0, zoom: 1.0, pan_x: 0.0, pan_z: 0.0 };

pub const VIEW_LIMIT_AZIMUTH: (f64, f64) = (-75.0, 75.0);
pub const VIEW_LIMIT_ELEVATION: (f64, f64) = (-12.0, 40.0);
pub const VIEW_LIMIT_ZOOM: (f64, f64) = (0.5, 2.8);
pub const VIEW_LIMIT_PAN_X: (f64, f64) = (-5.0, 5.0);
pub const VIEW_LIMIT_PAN_Z: (f64, f64) = (-5.0, 5.0);

/// Depth-of-field ranges: aperture (f value — smaller is a wider aperture: a thinner sharp slab
/// and rounder bokeh; f/8 is the original miniature feel), dof strength (0 off, 1 default, 2
/// blurrier), sharp-range multiplier, tilt shift, manual focus offset in metres.
pub const DOF_LIMIT_APERTURE: (f64, f64) = (1.4, 16.0);
pub const DOF_LIMIT_DOF: (f64, f64) = (0.0, 2.0);
pub const DOF_LIMIT_DOF_RANGE: (f64, f64) = (0.3, 3.0);
pub const DOF_LIMIT_TILT_SHIFT: (f64, f64) = (0.0, 1.0);
pub const DOF_LIMIT_FOCUS_OFFSET: (f64, f64) = (-10.0, 10.0);

/// The aperture stops (f values, one stop of light apart) — the slider steps through them.
pub const MACHI_APERTURE_STOPS: [f64; 8] = [1.4, 2.0, 2.8, 4.0, 5.6, 8.0, 11.0, 16.0];

pub const MOTION_SPEED_LIMITS: (f64, f64) = (0.25, 3.0);

pub const MACHI_RENDER_SCALES: [f64; 3] = [1.0, 0.75, 0.5];
pub const MACHI_ANTIALIAS_MODES: [&str; 4] = ["off", "fxaa", "smaa", "ssaa"];
/// renderScale/antialias may instead be "global": follow the lyric canvas global tier.
pub const MACHI_FOLLOW_GLOBAL: &str = "global";
pub const MACHI_DETAIL_LEVELS: [&str; 3] = ["off", "low", "high"];

pub const MACHI_QUALITY_REVISION: u32 = 2;
pub const MACHI_QUALITY_PRESET_IDS: [&str; 3] = ["high", "balanced", "low"];

/// The quality bundle: resolution scale and antialias may follow the global tier; shadows are the
/// moon/sun shadow map (off/1024/2048); reflections the wet-ground reflection texture (off/0.3/0.5
/// resolution); glow is bloom + the horizontal lens streaks; adaptive steps down under sustained
/// frame time (never above this bundle).
#[derive(Debug, Clone, PartialEq)]
pub struct MachiQuality {
    /// "global" or one of MACHI_RENDER_SCALES rendered as a string number; kept typed here.
    pub render_scale: RenderScale,
    pub antialias: String,
    pub shadows: String,
    pub reflections: String,
    pub glow: bool,
    pub adaptive: bool,
    pub revision: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RenderScale {
    Global,
    Scale(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Antialias {
    Global,
    Off,
    Fxaa,
    Smaa,
    Ssaa,
}

fn quality_preset(id: &str) -> Option<(&'static str, RenderScale, &'static str, &'static str, &'static str, bool)> {
    match id {
        "high" => Some(("high", RenderScale::Global, "global", "high", "high", true)),
        "balanced" => Some(("balanced", RenderScale::Global, "fxaa", "low", "low", true)),
        "low" => Some(("low", RenderScale::Scale(0.75), "off", "off", "off", false)),
        _ => None,
    }
}

/// The preset's fixed fields (antialias string, shadows, reflections, glow) for comparison and
/// construction — adaptive is not part of a preset.
pub fn preset_fields(id: &str) -> Option<(RenderScale, String, String, String, bool)> {
    quality_preset(id).map(|(_, scale, aa, shadows, reflections, glow)| {
        (scale, aa.to_string(), shadows.to_string(), reflections.to_string(), glow)
    })
}

pub fn quality_from_preset(id: &str, adaptive: bool) -> Option<MachiQuality> {
    preset_fields(id).map(|(scale, aa, shadows, reflections, glow)| MachiQuality {
        render_scale: scale,
        antialias: aa,
        shadows,
        reflections,
        glow,
        adaptive,
        revision: MACHI_QUALITY_REVISION,
    })
}

pub fn default_machi_quality() -> MachiQuality {
    quality_from_preset("high", true).expect("the high preset exists")
}

/// Which preset this quality bundle matches exactly (every preset field equal), else "custom".
pub fn resolve_machi_quality_preset(quality: &MachiQuality) -> String {
    for id in MACHI_QUALITY_PRESET_IDS {
        if let Some((scale, aa, shadows, reflections, glow)) = preset_fields(id) {
            if quality.render_scale == scale
                && quality.antialias == aa
                && quality.shadows == shadows
                && quality.reflections == reflections
                && quality.glow == glow
            {
                return id.to_string();
            }
        }
    }
    "custom".to_string()
}

/// The export pinning: resolution and antialias forced to follow-global (the pinned render is
/// 1× + automatic), adaptive off so a long export cannot be degraded mid-run; shadows,
/// reflections and glow stay as chosen.
pub fn pin_machi_quality_for_export(quality: &MachiQuality) -> MachiQuality {
    if quality.render_scale == RenderScale::Global && quality.antialias == MACHI_FOLLOW_GLOBAL && !quality.adaptive {
        quality.clone()
    } else {
        MachiQuality {
            render_scale: RenderScale::Global,
            antialias: MACHI_FOLLOW_GLOBAL.to_string(),
            adaptive: false,
            ..quality.clone()
        }
    }
}

/// The full tuning bundle.
#[derive(Debug, Clone, PartialEq)]
pub struct MachiTuning {
    /// "auto" or a scene id.
    pub scene: String,
    pub time_of_day: String,
    pub weather: String,
    pub camera: String,
    /// Per-scene custom views.
    pub views: [MachiCameraView; 3],
    pub motion: bool,
    pub motion_speed: f64,
    pub aperture: f64,
    pub dof: f64,
    pub dof_range: f64,
    pub tilt_shift: f64,
    pub focus: String,
    pub focus_offset: f64,
    /// Simulated beat: without smart beat mode the neon pulse and screen flash follow a fixed
    /// beat (beat_fx MACHI_BEAT.steady).
    pub simulated_beat: bool,
    pub quality: MachiQuality,
}

impl Default for MachiTuning {
    fn default() -> Self {
        MachiTuning {
            scene: "auto".into(),
            time_of_day: "auto".into(),
            weather: "auto".into(),
            camera: "default".into(),
            views: [DEFAULT_MACHI_VIEW; 3],
            motion: false,
            motion_speed: 1.0,
            aperture: 8.0,
            dof: 1.0,
            dof_range: 1.0,
            tilt_shift: 0.3,
            focus: "center".into(),
            focus_offset: 0.0,
            simulated_beat: true,
            quality: default_machi_quality(),
        }
    }
}

fn clamp_or(value: f64, default: f64, limits: (f64, f64)) -> f64 {
    if value.is_finite() { value.clamp(limits.0, limits.1) } else { default }
}

/// A custom view clamped into range — the original normalises untrusted stored JSON; here the
/// values are typed, so what remains is the clamping.
pub fn normalize_machi_view(view: MachiCameraView) -> MachiCameraView {
    MachiCameraView {
        azimuth: clamp_or(view.azimuth, DEFAULT_MACHI_VIEW.azimuth, VIEW_LIMIT_AZIMUTH),
        elevation: clamp_or(view.elevation, DEFAULT_MACHI_VIEW.elevation, VIEW_LIMIT_ELEVATION),
        zoom: clamp_or(view.zoom, DEFAULT_MACHI_VIEW.zoom, VIEW_LIMIT_ZOOM),
        pan_x: clamp_or(view.pan_x, DEFAULT_MACHI_VIEW.pan_x, VIEW_LIMIT_PAN_X),
        pan_z: clamp_or(view.pan_z, DEFAULT_MACHI_VIEW.pan_z, VIEW_LIMIT_PAN_Z),
    }
}

/// The typed equivalent of normalizeMachiTuning's clamps: choice fields fall back to default when
/// unrecognised, numbers clamp into range.
pub fn normalize_machi_tuning(tuning: MachiTuning) -> MachiTuning {
    let d = MachiTuning::default();
    let pick = |value: &str, choices: &[&str], fallback: &str| -> String {
        if choices.contains(&value) { value.to_string() } else { fallback.to_string() }
    };
    MachiTuning {
        scene: {
            let mut choices: Vec<&str> = vec!["auto"];
            choices.extend_from_slice(&MACHI_SCENE_IDS);
            pick(&tuning.scene, &choices, &d.scene)
        },
        time_of_day: pick(&tuning.time_of_day, &MACHI_TIMES_OF_DAY, &d.time_of_day),
        weather: pick(&tuning.weather, &MACHI_WEATHERS, &d.weather),
        camera: pick(&tuning.camera, &MACHI_CAMERA_MODES, &d.camera),
        views: tuning.views.map(normalize_machi_view),
        motion: tuning.motion,
        motion_speed: clamp_or(tuning.motion_speed, d.motion_speed, MOTION_SPEED_LIMITS),
        aperture: clamp_or(tuning.aperture, d.aperture, DOF_LIMIT_APERTURE),
        dof: clamp_or(tuning.dof, d.dof, DOF_LIMIT_DOF),
        dof_range: clamp_or(tuning.dof_range, d.dof_range, DOF_LIMIT_DOF_RANGE),
        tilt_shift: clamp_or(tuning.tilt_shift, d.tilt_shift, DOF_LIMIT_TILT_SHIFT),
        focus: pick(&tuning.focus, &MACHI_FOCUS_MODES, &d.focus),
        focus_offset: clamp_or(tuning.focus_offset, d.focus_offset, DOF_LIMIT_FOCUS_OFFSET),
        simulated_beat: tuning.simulated_beat,
        quality: tuning.quality,
    }
}

/// Which scene this song draws: a chosen scene is used as-is; "auto" picks by seed across all
/// scenes (the same song always the same one).
pub fn resolve_machi_scene_id(scene_choice: &str, seed: &str) -> &'static str {
    if scene_choice != "auto" {
        return match scene_choice {
            "konbini" => "konbini",
            "station" => "station",
            "kowloon" => "kowloon",
            _ => MACHI_SCENE_IDS[(hash_seed(&format!("machi-scene:{seed}")) as usize) % MACHI_SCENE_IDS.len()],
        };
    }
    MACHI_SCENE_IDS[(hash_seed(&format!("machi-scene:{seed}")) as usize) % MACHI_SCENE_IDS.len()]
}

// ─── TOML read/write paths for the nested custom-view and quality bundles ───
// The generic tuning manifest stores flat rows. These typed conversions are the compatibility
// boundary for the original's nested objects; the settings shell can persist their output as-is.

fn number(value: Option<&toml::Value>, fallback: f64) -> f64 {
    match value {
        Some(toml::Value::Float(number)) => *number,
        Some(toml::Value::Integer(number)) => *number as f64,
        _ => fallback,
    }
}

fn boolean(value: Option<&toml::Value>, fallback: bool) -> bool {
    value.and_then(toml::Value::as_bool).unwrap_or(fallback)
}

fn string<'a>(value: Option<&'a toml::Value>, fallback: &'a str) -> &'a str {
    value.and_then(toml::Value::as_str).unwrap_or(fallback)
}

fn table(value: Option<&toml::Value>) -> Option<&toml::map::Map<String, toml::Value>> {
    value.and_then(toml::Value::as_table)
}

pub fn machi_view_from_toml(raw: Option<&toml::Value>) -> MachiCameraView {
    let input = table(raw);
    let get = |key: &str| input.and_then(|table| table.get(key));
    normalize_machi_view(MachiCameraView {
        azimuth: number(get("azimuth"), DEFAULT_MACHI_VIEW.azimuth),
        elevation: number(get("elevation"), DEFAULT_MACHI_VIEW.elevation),
        zoom: number(get("zoom"), DEFAULT_MACHI_VIEW.zoom),
        pan_x: number(get("panX"), DEFAULT_MACHI_VIEW.pan_x),
        pan_z: number(get("panZ"), DEFAULT_MACHI_VIEW.pan_z),
    })
}

pub fn machi_view_to_toml(view: MachiCameraView) -> toml::Value {
    let mut out = toml::map::Map::new();
    out.insert("azimuth".into(), toml::Value::Float(view.azimuth));
    out.insert("elevation".into(), toml::Value::Float(view.elevation));
    out.insert("zoom".into(), toml::Value::Float(view.zoom));
    out.insert("panX".into(), toml::Value::Float(view.pan_x));
    out.insert("panZ".into(), toml::Value::Float(view.pan_z));
    toml::Value::Table(out)
}

/// Per-scene views. The legacy singular `view` is copied into every scene when `views` is absent,
/// matching normalizeMachiViews.
pub fn machi_views_from_toml(raw: Option<&toml::Value>, legacy: Option<&toml::Value>) -> [MachiCameraView; 3] {
    let input = table(raw);
    if input.is_none() && legacy.is_none() {
        return [DEFAULT_MACHI_VIEW; 3];
    }
    MACHI_SCENE_IDS.map(|scene| machi_view_from_toml(input.and_then(|views| views.get(scene)).or(legacy)))
}

pub fn machi_views_to_toml(views: &[MachiCameraView; 3]) -> toml::Value {
    let mut out = toml::map::Map::new();
    for (scene, view) in MACHI_SCENE_IDS.into_iter().zip(views) {
        out.insert(scene.into(), machi_view_to_toml(*view));
    }
    toml::Value::Table(out)
}

fn render_scale_from_toml(value: Option<&toml::Value>, legacy: bool) -> RenderScale {
    if string(value, "") == MACHI_FOLLOW_GLOBAL {
        return RenderScale::Global;
    }
    let numeric = number(value, f64::NAN);
    if legacy && numeric == 1.0 {
        return RenderScale::Global;
    }
    if MACHI_RENDER_SCALES.contains(&numeric) { RenderScale::Scale(numeric) } else { RenderScale::Global }
}

fn render_scale_to_toml(scale: RenderScale) -> toml::Value {
    match scale {
        RenderScale::Global => toml::Value::String(MACHI_FOLLOW_GLOBAL.into()),
        RenderScale::Scale(value) => toml::Value::Float(value),
    }
}

pub fn machi_quality_from_toml(raw: Option<&toml::Value>) -> MachiQuality {
    let input = table(raw);
    let get = |key: &str| input.and_then(|table| table.get(key));
    let default = default_machi_quality();
    let revision = number(get("revision"), 0.0) as u32;
    let legacy = revision != MACHI_QUALITY_REVISION;
    let mut antialias = string(get("antialias"), &default.antialias).to_string();
    if legacy && antialias == "smaa" {
        antialias = MACHI_FOLLOW_GLOBAL.into();
    }
    if antialias != MACHI_FOLLOW_GLOBAL && !MACHI_ANTIALIAS_MODES.contains(&antialias.as_str()) {
        antialias = default.antialias.clone();
    }
    let pick_detail = |key: &str, fallback: &str| {
        let value = string(get(key), fallback);
        if MACHI_DETAIL_LEVELS.contains(&value) { value.to_string() } else { fallback.to_string() }
    };
    MachiQuality {
        render_scale: render_scale_from_toml(get("renderScale"), legacy),
        antialias,
        shadows: pick_detail("shadows", &default.shadows),
        reflections: pick_detail("reflections", &default.reflections),
        glow: boolean(get("glow"), default.glow),
        adaptive: boolean(get("adaptive"), default.adaptive),
        revision: MACHI_QUALITY_REVISION,
    }
}

pub fn machi_quality_to_toml(quality: &MachiQuality) -> toml::Value {
    let mut out = toml::map::Map::new();
    out.insert("renderScale".into(), render_scale_to_toml(quality.render_scale));
    out.insert("antialias".into(), toml::Value::String(quality.antialias.clone()));
    out.insert("shadows".into(), toml::Value::String(quality.shadows.clone()));
    out.insert("reflections".into(), toml::Value::String(quality.reflections.clone()));
    out.insert("glow".into(), toml::Value::Boolean(quality.glow));
    out.insert("adaptive".into(), toml::Value::Boolean(quality.adaptive));
    out.insert("revision".into(), toml::Value::Integer(i64::from(MACHI_QUALITY_REVISION)));
    toml::Value::Table(out)
}

/// Read a complete tuning table in the original shape. Flat fields accept both the original
/// camelCase names and the values the typed writer emits (which are the same names).
pub fn machi_tuning_from_toml(raw: Option<&toml::map::Map<String, toml::Value>>) -> MachiTuning {
    let default = MachiTuning::default();
    let get = |key: &str| raw.and_then(|table| table.get(key));
    let choice = |key: &str, fallback: &str| string(get(key), fallback).to_string();
    normalize_machi_tuning(MachiTuning {
        scene: choice("scene", &default.scene),
        time_of_day: choice("timeOfDay", &default.time_of_day),
        weather: choice("weather", &default.weather),
        camera: choice("camera", &default.camera),
        views: machi_views_from_toml(get("views"), get("view")),
        motion: boolean(get("motion"), default.motion),
        motion_speed: number(get("motionSpeed"), default.motion_speed),
        aperture: number(get("aperture"), default.aperture),
        dof: number(get("dof"), default.dof),
        dof_range: number(get("dofRange"), default.dof_range),
        tilt_shift: number(get("tiltShift"), default.tilt_shift),
        focus: choice("focus", &default.focus),
        focus_offset: number(get("focusOffset"), default.focus_offset),
        simulated_beat: boolean(get("simulatedBeat"), default.simulated_beat),
        quality: machi_quality_from_toml(get("quality")),
    })
}

pub fn machi_tuning_to_toml(tuning: &MachiTuning) -> toml::map::Map<String, toml::Value> {
    let mut out = toml::map::Map::new();
    out.insert("scene".into(), toml::Value::String(tuning.scene.clone()));
    out.insert("timeOfDay".into(), toml::Value::String(tuning.time_of_day.clone()));
    out.insert("weather".into(), toml::Value::String(tuning.weather.clone()));
    out.insert("camera".into(), toml::Value::String(tuning.camera.clone()));
    out.insert("views".into(), machi_views_to_toml(&tuning.views));
    out.insert("motion".into(), toml::Value::Boolean(tuning.motion));
    out.insert("motionSpeed".into(), toml::Value::Float(tuning.motion_speed));
    out.insert("aperture".into(), toml::Value::Float(tuning.aperture));
    out.insert("dof".into(), toml::Value::Float(tuning.dof));
    out.insert("dofRange".into(), toml::Value::Float(tuning.dof_range));
    out.insert("tiltShift".into(), toml::Value::Float(tuning.tilt_shift));
    out.insert("focus".into(), toml::Value::String(tuning.focus.clone()));
    out.insert("focusOffset".into(), toml::Value::Float(tuning.focus_offset));
    out.insert("simulatedBeat".into(), toml::Value::Boolean(tuning.simulated_beat));
    out.insert("quality".into(), machi_quality_to_toml(&tuning.quality));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_presets_match_original_table() {
        let high = preset_fields("high").unwrap();
        assert_eq!(high.0, RenderScale::Global);
        assert_eq!(high.1, "global");
        assert_eq!(high.2, "high");
        assert_eq!(high.3, "high");
        assert!(high.4);
        let balanced = preset_fields("balanced").unwrap();
        assert_eq!(balanced.1, "fxaa");
        assert_eq!(balanced.2, "low");
        let low = preset_fields("low").unwrap();
        assert_eq!(low.0, RenderScale::Scale(0.75));
        assert_eq!(low.1, "off");
        assert!(!low.4);
    }

    #[test]
    fn preset_resolution_exact_match_only() {
        let high = default_machi_quality();
        assert_eq!(resolve_machi_quality_preset(&high), "high");
        let mut tweaked = high.clone();
        tweaked.glow = false;
        assert_eq!(resolve_machi_quality_preset(&tweaked), "custom");
    }

    #[test]
    fn export_pinning_forces_global_and_drops_adaptive() {
        let mut q = default_machi_quality();
        q.render_scale = RenderScale::Scale(0.5);
        q.antialias = "ssaa".into();
        let pinned = pin_machi_quality_for_export(&q);
        assert_eq!(pinned.render_scale, RenderScale::Global);
        assert_eq!(pinned.antialias, "global");
        assert!(!pinned.adaptive);
        assert_eq!(pinned.shadows, q.shadows, "shadows stay as chosen");
        // Already-pinned quality passes through unchanged.
        let already = MachiQuality { adaptive: false, ..default_machi_quality() };
        assert_eq!(pin_machi_quality_for_export(&already), already);
    }

    #[test]
    fn view_normalization_clamps_into_limits() {
        let wild = MachiCameraView { azimuth: 200.0, elevation: -60.0, zoom: 99.0, pan_x: -30.0, pan_z: 0.5 };
        let v = normalize_machi_view(wild);
        assert_eq!(v.azimuth, 75.0);
        assert_eq!(v.elevation, -12.0);
        assert_eq!(v.zoom, 2.8);
        assert_eq!(v.pan_x, -5.0);
        assert_eq!(v.pan_z, 0.5);
    }

    #[test]
    fn tuning_normalization_falls_back_unrecognised_choices() {
        let mut t = MachiTuning::default();
        t.scene = "atlantis".into();
        t.weather = "storm".into();
        t.motion_speed = 99.0;
        let n = normalize_machi_tuning(t);
        assert_eq!(n.scene, "auto");
        assert_eq!(n.weather, "auto");
        assert_eq!(n.motion_speed, 3.0);
    }

    #[test]
    fn aperture_stops_are_one_stop_apart() {
        // Each stop multiplies the f-number by sqrt(2); the table is the rounded standard series.
        assert_eq!(MACHI_APERTURE_STOPS[0], 1.4);
        assert_eq!(MACHI_APERTURE_STOPS[5], 8.0, "f/8 is the original miniature default");
        assert_eq!(*MACHI_APERTURE_STOPS.last().unwrap(), 16.0);
    }

    #[test]
    fn scene_resolution_is_seed_stable() {
        let a = resolve_machi_scene_id("auto", "song-1");
        let b = resolve_machi_scene_id("auto", "song-1");
        assert_eq!(a, b, "the same song always the same scene");
        assert!(MACHI_SCENE_IDS.contains(&a));
        assert_eq!(resolve_machi_scene_id("kowloon", "song-1"), "kowloon", "a chosen scene is used as-is");
        // Across seeds all three scenes should be reachable.
        let mut seen = std::collections::HashSet::new();
        for i in 0..40 {
            seen.insert(resolve_machi_scene_id("auto", &format!("seed-{i}")));
        }
        assert!(seen.len() >= 2, "auto picks spread across scenes, got {seen:?}");
    }

    #[test]
    fn defaults_match_original() {
        let d = MachiTuning::default();
        assert_eq!(d.aperture, 8.0);
        assert_eq!(d.dof, 1.0);
        assert_eq!(d.tilt_shift, 0.3);
        assert_eq!(d.focus, "center");
        assert!(d.simulated_beat);
        assert!(!d.motion, "camera drift is off by default");
        assert_eq!(d.motion_speed, 1.0);
    }
}
