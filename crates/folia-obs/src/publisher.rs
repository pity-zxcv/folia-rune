use serde_json::{Map, Value};

use crate::browser_source::downsample_obs_spectrum;
use crate::browser_source::{
    ObsBrowserSourceConfigPublicationTracker, build_legacy_obs_browser_source_background_config,
    resolve_obs_browser_source_clock_time,
};
use crate::server::ObsServerHandle;

pub const OBS_CLOCK_INTERVAL_MS: u64 = 250;
pub const OBS_AUDIO_INTERVAL_MS: u64 = 50;
pub const OBS_CLOCK_JUMP_THRESHOLD_SEC: f64 = 0.35;
pub const OBS_CLOCK_JUMP_MIN_INTERVAL_MS: u64 = 80;

fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn insert_defined(out: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        out.insert(key.to_owned(), value);
    }
}

/// Inputs after host/provider/media boundaries have been resolved. `Option::None` means JavaScript
/// `undefined` (the key is omitted); `Some(Value::Null)` means explicit null.
#[derive(Debug, Clone)]
pub struct ObsBrowserSourceConfigParts {
    pub active_playback_context: Value,
    pub stage_source: Value,
    pub current_song: Option<Value>,
    pub song_artist: Option<String>,
    pub song_album: Option<String>,
    pub cover_url: Option<String>,
    pub lyrics: Option<Value>,
    pub theme: Value,
    pub subtitle_theme: Option<Value>,
    pub is_daylight: bool,
    pub visualizer_mode: Value,
    pub visualizer_tunings: Option<Value>,
    pub background: Value,
    pub resolved_monet_background_image: Option<Value>,
    pub lyrics_font_scale: Value,
    pub subtitle_font_scale: Value,
    pub visualizer_opacity: Value,
    pub subtitle_overlay_opacity: Value,
    pub subtitle_overlay_background: Value,
    pub subtitle_upcoming_lyrics_blur: Value,
    pub show_harmony_subtitle: Value,
    pub harmony_subtitle_background: Value,
    pub static_mode: bool,
    pub hide_translation_subtitle: bool,
    pub show_subtitle_translation: Value,
    pub subtitle_content_mode: Value,
    pub subtitle_overlay_layout: Value,
    pub seed: Value,
    pub cappella_custom_emoji_images: Vec<Value>,
    pub cappella_custom_avatar_images: Vec<Value>,
    pub monet_portrait_image: Option<Value>,
    pub tempera_layer_image_assets: Vec<Value>,
    pub now_playing_card: Value,
    pub language: String,
    pub updated_at_ms: f64,
}

fn js_number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

/// The `useMemo<ObsBrowserSourceConfig>` object construction in `useObsBrowserSourcePublisher`.
/// Provider song metadata, blob inlining, React store reads, and `Date.now()` are explicit inputs;
/// object shape, truthiness, background replacement, flattened legacy keys, and insertion order are exact.
pub fn build_obs_browser_source_config(parts: &ObsBrowserSourceConfigParts) -> Value {
    let mut background = parts.background.as_object().cloned().unwrap_or_default();
    background.insert("customImage".to_owned(), parts.resolved_monet_background_image.clone().unwrap_or(Value::Null));
    let background = Value::Object(background);

    let mut out = Map::new();
    out.insert("activePlaybackContext".to_owned(), parts.active_playback_context.clone());
    out.insert("stageSource".to_owned(), parts.stage_source.clone());
    let has_track = parts.current_song.as_ref().is_some_and(js_truthy) || parts.lyrics.as_ref().is_some_and(js_truthy);
    out.insert("hasTrack".to_owned(), Value::from(has_track));
    if let Some(song) = &parts.current_song {
        let mut published_song = Map::new();
        insert_defined(&mut published_song, "id", song.get("id").cloned());
        insert_defined(&mut published_song, "name", song.get("name").cloned());
        out.insert("song".to_owned(), Value::Object(published_song));
    } else {
        out.insert("song".to_owned(), Value::Null);
    }
    out.insert(
        "songArtist".to_owned(),
        parts
            .song_artist
            .as_ref()
            .filter(|value| !value.is_empty())
            .map_or(Value::Null, |value| Value::from(value.clone())),
    );
    out.insert(
        "songAlbum".to_owned(),
        parts
            .song_album
            .as_ref()
            .filter(|value| !value.is_empty())
            .map_or(Value::Null, |value| Value::from(value.clone())),
    );
    out.insert("coverUrl".to_owned(), parts.cover_url.as_ref().map_or(Value::Null, |value| Value::from(value.clone())));
    out.insert("lyrics".to_owned(), parts.lyrics.clone().unwrap_or(Value::Null));
    out.insert("theme".to_owned(), parts.theme.clone());
    insert_defined(&mut out, "subtitleTheme", parts.subtitle_theme.clone());
    out.insert("isDaylight".to_owned(), Value::from(parts.is_daylight));
    out.insert("visualizerMode".to_owned(), parts.visualizer_mode.clone());
    insert_defined(&mut out, "visualizerTunings", parts.visualizer_tunings.clone());
    out.insert("background".to_owned(), background.clone());
    if let Some(legacy) = build_legacy_obs_browser_source_background_config(&background).as_object() {
        for (key, value) in legacy {
            out.insert(key.clone(), value.clone());
        }
    }
    out.insert("lyricsFontScale".to_owned(), parts.lyrics_font_scale.clone());
    out.insert("subtitleFontScale".to_owned(), parts.subtitle_font_scale.clone());
    out.insert("visualizerOpacity".to_owned(), parts.visualizer_opacity.clone());
    out.insert("subtitleOverlayOpacity".to_owned(), parts.subtitle_overlay_opacity.clone());
    out.insert("subtitleOverlayBackground".to_owned(), parts.subtitle_overlay_background.clone());
    out.insert("subtitleUpcomingLyricsBlur".to_owned(), parts.subtitle_upcoming_lyrics_blur.clone());
    out.insert("showHarmonySubtitle".to_owned(), parts.show_harmony_subtitle.clone());
    out.insert("harmonySubtitleBackground".to_owned(), parts.harmony_subtitle_background.clone());
    out.insert("staticMode".to_owned(), Value::from(parts.static_mode));
    out.insert("hideTranslationSubtitle".to_owned(), Value::from(parts.hide_translation_subtitle));
    out.insert("showSubtitleTranslation".to_owned(), parts.show_subtitle_translation.clone());
    out.insert("subtitleContentMode".to_owned(), parts.subtitle_content_mode.clone());
    out.insert("subtitleOverlayLayout".to_owned(), parts.subtitle_overlay_layout.clone());
    out.insert("seed".to_owned(), parts.seed.clone());
    out.insert("cappellaCustomEmojiImages".to_owned(), Value::Array(parts.cappella_custom_emoji_images.clone()));
    out.insert("cappellaCustomAvatarImages".to_owned(), Value::Array(parts.cappella_custom_avatar_images.clone()));
    out.insert("monetPortraitImage".to_owned(), parts.monet_portrait_image.clone().unwrap_or(Value::Null));
    out.insert("temperaLayerImageAssets".to_owned(), Value::Array(parts.tempera_layer_image_assets.clone()));
    out.insert("nowPlayingCard".to_owned(), parts.now_playing_card.clone());
    out.insert("language".to_owned(), Value::from(parts.language.clone()));
    out.insert("updatedAt".to_owned(), js_number(parts.updated_at_ms));
    Value::Object(out)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObsBrowserSourceAudioBands {
    pub bass: f64,
    pub low_mid: f64,
    pub mid: f64,
    pub vocal: f64,
    pub treble: f64,
}

/// `buildAudio` in the publisher hook. The spectrum input is already bytes; downsampling remains exact.
pub fn build_obs_browser_source_audio(
    audio_power: f64,
    bands: &ObsBrowserSourceAudioBands,
    spectrum: Option<&[u8]>,
    sent_at_ms: f64,
) -> Value {
    let mut band_object = Map::new();
    band_object.insert("bass".to_owned(), Value::from(bands.bass));
    band_object.insert("lowMid".to_owned(), Value::from(bands.low_mid));
    band_object.insert("mid".to_owned(), Value::from(bands.mid));
    band_object.insert("vocal".to_owned(), Value::from(bands.vocal));
    band_object.insert("treble".to_owned(), Value::from(bands.treble));
    let mut out = Map::new();
    out.insert("audioPower".to_owned(), Value::from(audio_power));
    out.insert("bands".to_owned(), Value::Object(band_object));
    out.insert(
        "spectrum".to_owned(),
        Value::Array(
            downsample_obs_spectrum(spectrum.unwrap_or(&[]), crate::browser_source::OBS_SPECTRUM_BIN_LIMIT)
                .into_iter()
                .map(Value::from)
                .collect(),
        ),
    );
    out.insert("sentAtMs".to_owned(), js_number(sent_at_ms));
    Value::Object(out)
}

/// Seek-jump predicate in the publisher hook: compare media time with media time by adding the
/// published lyric offset back to the extrapolated lyric clock.
pub fn should_publish_obs_clock_jump(
    last_clock: Option<&Value>,
    next_time: f64,
    now_ms: f64,
    last_clock_publish_ms: u64,
) -> bool {
    let Some(last_clock) = last_clock else { return false };
    if now_ms < last_clock_publish_ms as f64 + OBS_CLOCK_JUMP_MIN_INTERVAL_MS as f64 {
        return false;
    }
    let expected_time = resolve_obs_browser_source_clock_time(Some(last_clock), now_ms)
        + last_clock.get("lyricOffsetMs").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
    (next_time - expected_time).abs() >= OBS_CLOCK_JUMP_THRESHOLD_SEC
}

/// Direct native replacement for the renderer-to-main publication path: the dedupe tracker is the
/// upstream renderer contract, while `ObsServerHandle` is the already-local main-process sink.
pub struct ObsBrowserSourcePublisher<'a> {
    server: &'a ObsServerHandle,
    tracker: ObsBrowserSourceConfigPublicationTracker,
}

impl<'a> ObsBrowserSourcePublisher<'a> {
    pub fn new(server: &'a ObsServerHandle) -> Self {
        Self { server, tracker: ObsBrowserSourceConfigPublicationTracker::default() }
    }

    /// Returns true when this config was not already pending/published and was sent to the server.
    pub fn publish_config_if_changed(&mut self, enabled: bool, config: Value) -> bool {
        let Some(publication) = self.tracker.prepare(enabled, config) else { return false };
        self.server.publish_config(publication.config);
        self.tracker.mark_published(&publication.signature);
        true
    }

    pub fn publish_clock(&self, clock: Value) {
        self.server.publish_clock(clock);
    }

    pub fn publish_audio(&self, audio: Value) {
        self.server.publish_audio(audio);
    }

    pub fn reset_config_publication(&mut self) {
        self.tracker.reset();
    }
}
