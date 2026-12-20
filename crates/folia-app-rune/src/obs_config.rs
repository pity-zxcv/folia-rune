//! Host-to-wire conversion for `useObsBrowserSourcePublisher`'s config input.
//!
//! Upstream's playback/visualizer stores already hold the overlay's JavaScript shapes. The rune
//! host stores typed values, so this module is the adaptation boundary: keys and optional-field
//! omission follow `src/types.ts`; rendering semantics stay in `folia-obs`'s fixture-verified core.

use folia_core::{
    AnimationIntensity, BackgroundVocal, LyricAlternateText, LyricRuby, LyricSyllable, Lyrics, Rgb, Theme,
    ThemeFontStyle, Word,
};
use serde_json::{Map, Value, json};

use crate::settings::AppSettings;
use crate::state::AppState;

/// Input revision cache for the host boundary. Upstream React rebuilds the config only when one
/// of its dependencies changes; the rune frame pump is pull-based, so it uses this fingerprint to
/// avoid re-reading and re-copying megabyte-scale image data URLs on every frame.
#[derive(Debug, Default)]
pub struct ObsConfigCache {
    input_signature: Option<u64>,
}

impl ObsConfigCache {
    pub fn reset(&mut self) {
        self.input_signature = None;
    }

    pub(crate) fn unchanged(&self, signature: u64) -> bool {
        self.input_signature == Some(signature)
    }

    pub(crate) fn mark_rebuilt(&mut self, signature: u64) {
        self.input_signature = Some(signature);
    }
}

fn number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

/// Rust's typed settings hold upstream JS numbers in f32. Transport them in f32's shortest
/// round-trip spelling (`1.12`), not the widened binary expansion (`1.1200000047683716`).
fn number32(value: f32) -> Value {
    format!("{value}").parse::<f64>().map_or_else(|_| number(f64::from(value)), number)
}

fn tuning_number(value: f64) -> Value {
    if value.is_finite() {
        let narrowed = value as f32;
        if narrowed.is_finite() && f64::from(narrowed) == value {
            return number32(narrowed);
        }
    }
    number(value)
}

fn put(map: &mut Map<String, Value>, key: &str, value: impl Into<Value>) {
    map.insert(key.to_owned(), value.into());
}

fn put_some(map: &mut Map<String, Value>, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        map.insert(key.to_owned(), value.into());
    }
}

fn hex(color: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

pub fn theme_json(theme: &Theme) -> Value {
    let mut out = Map::new();
    put(&mut out, "name", theme.name.as_ref());
    put(&mut out, "backgroundColor", hex(theme.background));
    put(&mut out, "primaryColor", hex(theme.primary));
    put(&mut out, "accentColor", hex(theme.accent));
    put(&mut out, "secondaryColor", hex(theme.secondary));
    put(
        &mut out,
        "fontStyle",
        match theme.font_style {
            ThemeFontStyle::Sans => "sans",
            ThemeFontStyle::Serif => "serif",
            ThemeFontStyle::Mono => "mono",
        },
    );
    put_some(&mut out, "fontFamily", theme.font_family.clone());
    if !theme.font_family_stack.is_empty() {
        put(&mut out, "fontFamilyStack", theme.font_family_stack.clone());
    }
    put_some(&mut out, "fontWeight", theme.font_weight);
    put(
        &mut out,
        "animationIntensity",
        match theme.intensity {
            AnimationIntensity::Calm => "calm",
            AnimationIntensity::Normal => "normal",
            AnimationIntensity::Chaotic => "chaotic",
        },
    );
    if !theme.word_colors.is_empty() {
        put(
            &mut out,
            "wordColors",
            theme.word_colors.iter().map(|entry| json!({"word":entry.word,"color":entry.color})).collect::<Vec<_>>(),
        );
    }
    if !theme.lyrics_icons.is_empty() {
        put(&mut out, "lyricsIcons", theme.lyrics_icons.clone());
    }
    put_some(&mut out, "description", theme.description.clone());
    Value::Object(out)
}

fn ruby_json(ruby: &LyricRuby) -> Value {
    json!({"text":ruby.text,"startTime":number(ruby.start),"endTime":number(ruby.end)})
}

fn syllable_json(syllable: &LyricSyllable) -> Value {
    let mut out = Map::new();
    put(&mut out, "text", syllable.text.clone());
    put(&mut out, "startTime", number(syllable.start));
    put(&mut out, "endTime", number(syllable.end));
    put_some(&mut out, "endsWithSpace", syllable.ends_with_space);
    if let Some(ruby) = &syllable.ruby {
        put(&mut out, "ruby", ruby.iter().map(ruby_json).collect::<Vec<_>>());
    }
    put_some(&mut out, "obscene", syllable.obscene);
    if let Some(empty_beat) = syllable.empty_beat {
        put(&mut out, "emptyBeat", number(empty_beat));
    }
    Value::Object(out)
}

fn word_json(word: &Word) -> Value {
    let mut out = Map::new();
    put(&mut out, "text", word.text.clone());
    put(&mut out, "startTime", number(word.start));
    put(&mut out, "endTime", number(word.end));
    if let Some(syllables) = &word.syllables {
        put(&mut out, "syllables", syllables.iter().map(syllable_json).collect::<Vec<_>>());
    }
    Value::Object(out)
}

fn alternate_text_json(text: &LyricAlternateText) -> Value {
    let mut out = Map::new();
    put(&mut out, "role", text.role.clone());
    put_some(&mut out, "language", text.language.clone());
    put(&mut out, "text", text.text.clone());
    if let Some(syllables) = &text.syllables {
        put(&mut out, "syllables", syllables.iter().map(syllable_json).collect::<Vec<_>>());
    }
    Value::Object(out)
}

fn background_vocal_json(vocal: &BackgroundVocal) -> Value {
    let mut out = Map::new();
    put(&mut out, "text", vocal.text.clone());
    put(&mut out, "startTime", number(vocal.start));
    put(&mut out, "endTime", number(vocal.end));
    put(&mut out, "words", vocal.words.iter().map(word_json).collect::<Vec<_>>());
    put_some(&mut out, "agentId", vocal.agent_id.clone());
    put_some(&mut out, "translation", vocal.translation.clone());
    put_some(&mut out, "romanization", vocal.romanization.clone());
    if let Some(alternates) = &vocal.alternate_texts {
        put(&mut out, "alternateTexts", alternates.iter().map(alternate_text_json).collect::<Vec<_>>());
    }
    Value::Object(out)
}

/// Upstream `buildVisualizerTheme`'s subtitle half. `state.config.theme` already carries the
/// lyric-font overlay, so the non-inheriting branch overwrites every font field from the subtitle
/// settings rather than mixing the two families.
pub fn subtitle_theme_json(state: &AppState) -> Value {
    if state.settings.appearance.subtitle.font_inherits_lyrics {
        return theme_json(&state.config.theme);
    }
    let fonts = &state.settings.appearance.subtitle.font;
    let mut theme = state.config.theme.clone();
    theme.font_style = match fonts.style {
        folia_store::FontStyle::Serif => ThemeFontStyle::Serif,
        folia_store::FontStyle::Mono => ThemeFontStyle::Mono,
        folia_store::FontStyle::Sans | folia_store::FontStyle::Custom => ThemeFontStyle::Sans,
    };
    theme.font_family = (fonts.style == folia_store::FontStyle::Custom).then(|| fonts.family.clone()).flatten();
    theme.font_family_stack = fonts.fallback.clone();
    theme.font_weight = fonts.weight;
    theme_json(&theme)
}

pub fn lyrics_json(lyrics: &Lyrics) -> Value {
    let lines = lyrics
        .lines
        .iter()
        .map(|line| {
            let mut out = Map::new();
            put(&mut out, "words", line.words.iter().map(word_json).collect::<Vec<_>>());
            put(&mut out, "startTime", number(line.start));
            put(&mut out, "endTime", number(line.end));
            put(&mut out, "fullText", line.text.clone());
            put_some(&mut out, "translation", line.translation.clone());
            put_some(&mut out, "agentId", line.agent_id.clone());
            put_some(&mut out, "songPart", line.song_part.clone());
            put_some(&mut out, "blockIndex", line.block_index);
            put_some(&mut out, "romanization", line.romanization.clone());
            if let Some(alternates) = &line.alternate_texts {
                put(&mut out, "alternateTexts", alternates.iter().map(alternate_text_json).collect::<Vec<_>>());
            }
            if !line.background_vocals.is_empty() {
                put(
                    &mut out,
                    "backgroundVocals",
                    line.background_vocals.iter().map(background_vocal_json).collect::<Vec<_>>(),
                );
            }
            if line.is_chorus {
                put(&mut out, "isChorus", true);
            }
            if let Some(segments) = &line.word_segments {
                put(&mut out, "wordSegments", segments.clone());
            }
            if let Some(segments) = &line.auto_word_segments {
                put(&mut out, "autoWordSegments", segments.clone());
            }
            Value::Object(out)
        })
        .collect::<Vec<_>>();
    let mut out = Map::new();
    put(&mut out, "lines", lines);
    put_some(&mut out, "title", lyrics.title.clone());
    put_some(&mut out, "artist", lyrics.artist.clone());
    if lyrics.word_timed {
        put(&mut out, "isWordByWord", true);
    }
    Value::Object(out)
}

fn toml_json(value: &toml::Value) -> Value {
    match value {
        toml::Value::String(value) => json!(value),
        toml::Value::Integer(value) => json!(value),
        toml::Value::Float(value) => tuning_number(*value),
        toml::Value::Boolean(value) => json!(value),
        toml::Value::Datetime(value) => json!(value.to_string()),
        toml::Value::Array(items) => Value::Array(items.iter().map(toml_json).collect()),
        toml::Value::Table(items) => {
            Value::Object(items.iter().map(|(key, value)| (key.clone(), toml_json(value))).collect())
        }
    }
}

fn table_json(table: toml::map::Map<String, toml::Value>) -> Value {
    Value::Object(table.iter().map(|(key, value)| (key.clone(), toml_json(value))).collect())
}

/// The full per-style bundle upstream reads out of useVisualizerSettingsStore. Rust persists only
/// user overrides, so each style is re-expanded through its manifest defaults before transport.
pub fn visualizer_tunings_json(settings: &AppSettings) -> Value {
    let mut store_shape = Map::new();
    for (mode, settings_key, _) in folia_appearance::VISUALIZER_TUNING_ADAPTERS {
        if let Some(style) = folia_visualizer::Style::from_id(mode) {
            let manifest = style.manifest();
            let values = settings.tuning_of(style);
            store_shape.insert(settings_key.to_owned(), table_json(values.to_table(manifest)));
        }
    }
    folia_appearance::collect_visualizer_tunings(&Value::Object(store_shape))
}

fn background_tuning_json(settings: &AppSettings) -> (Value, Value, Value, Value) {
    let latent = folia_visualizer::LatentTuning::read(settings.visualizer.tables.get("latent_background_tuning"));
    let monet =
        folia_visualizer::monet_background::Tuning::read(settings.visualizer.tables.get("monet_background_tuning"));
    let nomand = folia_visualizer::nomand::Tuning::read(settings.visualizer.tables.get("nomand_background_tuning"));
    let sora = folia_visualizer::SoraTuning::read(settings.visualizer.tables.get("sora_background_tuning"));
    (table_json(latent.table()), table_json(monet.table()), table_json(nomand.table()), table_json(sora.table()))
}

fn image_mime(path: &std::path::Path, bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return "image/jpeg";
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "image/gif";
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    if bytes.starts_with(b"BM") {
        return "image/bmp";
    }
    match path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    }
}

fn file_data_url(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let path = std::path::Path::new(path);
    let bytes = std::fs::read(path).ok()?;
    Some(folia_obs::encode_obs_data_url(image_mime(path, &bytes), &bytes))
}

fn file_asset_json(path: &str, id_prefix: &str, index: usize) -> Option<Value> {
    let url = file_data_url(path)?;
    let path_obj = std::path::Path::new(path);
    let name = path_obj.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_owned());
    Some(json!({"id":format!("{id_prefix}-{index}-{name}"),"name":name,"url":url}))
}

fn cappella_pack_assets(settings: &AppSettings, key: &str, id_prefix: &str) -> Vec<Value> {
    let values = settings.tuning_of(folia_visualizer::Style::Cappella);
    values
        .opaque(key)
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .enumerate()
        .filter_map(|(index, path)| file_asset_json(path, id_prefix, index))
        .collect()
}

fn tempera_layer_assets(settings: &AppSettings) -> Vec<Value> {
    use folia_visualizer::styles::tempera::layer_images::layer_images_from_toml;
    let values = settings.tuning_of(folia_visualizer::Style::Tempera);
    layer_images_from_toml(values.opaque("layerImages"))
        .iter()
        .filter_map(|image| file_data_url(&image.path).map(|url| json!({"id":image.id,"name":image.name,"url":url})))
        .collect()
}

fn monet_portrait_asset(settings: &AppSettings) -> Option<Value> {
    let values = settings.tuning_of(folia_visualizer::Style::Monet);
    let path = values.path("portraitPath").unwrap_or_default();
    file_asset_json(path, "monet-portrait", 0)
}

fn custom_background_path(settings: &AppSettings) -> Option<&str> {
    settings.visualizer.tables.get("custom_background_image")?.get("path")?.as_str()
}

fn monet_background_asset(settings: &AppSettings) -> Option<Value> {
    file_asset_json(custom_background_path(settings)?, "monet-background", 0)
}

fn url_background_items_json(settings: &AppSettings) -> Vec<Value> {
    use folia_visualizer::url_background;
    url_background::read_list(settings.visualizer.tables.get(url_background::LIST_KEY))
        .iter()
        .map(|item| json!({"id":item.id,"url":item.url,"note":item.note}))
        .collect()
}

fn url_background_selected_id_json(settings: &AppSettings) -> Value {
    use folia_visualizer::url_background;
    url_background::read_selected(settings.visualizer.tables.get(url_background::SELECTED_KEY))
        .map_or(Value::Null, Value::String)
}

fn playback_song_metadata_input(track: &folia_core::Track) -> Value {
    let artists = track
        .online_info
        .as_ref()
        .map(|info| {
            info.artists
                .iter()
                .map(|artist| json!({"id":artist.id,"name":artist.name}))
                .collect::<Vec<_>>()
        })
        .filter(|artists| !artists.is_empty())
        .or_else(|| track.artist.as_ref().map(|artist| vec![json!({"id":0,"name":artist})]))
        .unwrap_or_default();
    json!({
        "id": track.online.as_ref().map(|online| online.id.clone()).unwrap_or_else(|| track.id.to_string()),
        "name": track.title,
        "providerId": track.online.as_ref().map(|online| online.provider.clone()).unwrap_or_default(),
        "artists": artists,
        "album": {
            "id": track.online_info.as_ref().map(|info| info.album_id.clone()).unwrap_or_else(|| "0".to_owned()),
            "name": track.album.clone().unwrap_or_default(),
            "coverUrl": track.cover_url,
        },
        "durationMs": track.duration * 1000.0,
        "aliases": [],
        "translatedNames": [],
    })
}

/// `getSongArtistLabel`/`getSongAlbumLabel` through the ported provider-metadata fallback.
/// The typed player track is first re-shaped as upstream's online song DTO so structured artist
/// rows survive instead of collapsing to the display string too early.

fn provider_metadata_labels_from_song(song: &Value) -> (Option<String>, Option<String>) {
    let registry = folia_omni::OnlineMusicProviderRegistry::default();
    (
        Some(folia_omni::get_song_artist_label(&registry, Some(song), None)).filter(|value| !value.is_empty()),
        Some(folia_omni::get_song_album_label(&registry, Some(song), None)).filter(|value| !value.is_empty()),
    )
}

fn provider_metadata_labels(track: &folia_core::Track) -> (Option<String>, Option<String>) {
    let registry = folia_omni::OnlineMusicProviderRegistry::default();
    let song = playback_song_metadata_input(track);
    (
        Some(folia_omni::get_song_artist_label(&registry, Some(&song), None)).filter(|value| !value.is_empty()),
        Some(folia_omni::get_song_album_label(&registry, Some(&song), None)).filter(|value| !value.is_empty()),
    )
}

fn cover_data_url(track: &folia_core::Track) -> Option<String> {
    if let Some(url) = &track.cover_url {
        return Some(url.clone());
    }
    if track.path.as_os_str().is_empty() {
        return None;
    }
    let bytes = folia_library::cover_bytes(&track.path)?;
    Some(folia_obs::encode_obs_data_url(image_mime(&track.path, &bytes), &bytes))
}

/// Upstream `useVisualizerBackgroundConfig`. The uploaded image and URL-list stores are the
/// rune host's file-backed adaptations of upstream IndexedDB/localStorage slices.
pub fn background_json(settings: &AppSettings) -> Value {
    let (latent, monet, nomand, sora) = background_tuning_json(settings);
    let transparent = settings.theme.transparent_player_background || settings.graphics.enable_player_page_native_blur;
    let mut out = Map::new();
    if let Some(mode) = &settings.appearance.visualizer_background_mode {
        put(&mut out, "mode", mode.clone());
    } else {
        put(&mut out, "mode", Value::Null);
    }
    put(&mut out, "transparent", transparent);
    put(
        &mut out,
        "common",
        json!({
            "useCoverColorBg": settings.appearance.use_cover_color_bg,
            "opacity": settings.appearance.cover_background_opacity,
            "disableGeometricBackground": settings.appearance.disable_visualizer_geometric_background,
            "disableVignette": settings.appearance.disable_visualizer_vignette,
        }),
    );
    put(&mut out, "customImage", Value::Null);
    put(&mut out, "latent", json!({"tuning":latent}));
    put(&mut out, "monet", json!({"tuning":monet}));
    put(&mut out, "nomand", json!({"tuning":nomand}));
    put(&mut out, "sora", json!({"tuning":sora}));
    put(
        &mut out,
        "url",
        json!({"items":url_background_items_json(settings),"selectedId":url_background_selected_id_json(settings)}),
    );
    Value::Object(out)
}

fn card_position_json(position: folia_store::CardPosition) -> Value {
    json!({"x":number(position.x),"y":number(position.y)})
}

fn now_playing_card_json(settings: &AppSettings) -> Value {
    let stage = &settings.stage;
    folia_obs::resolve_obs_now_playing_card(&json!({
        "inObs": stage.track_pill_in_obs,
        "mode": match stage.track_pill_mode {
            folia_store::TrackPillMode::Auto => "auto",
            folia_store::TrackPillMode::Always => "always",
            folia_store::TrackPillMode::Never => "never",
        },
        "timeoutSec": stage.track_pill_timeout_sec,
        "position": stage.track_pill_position.map(card_position_json).unwrap_or(Value::Null),
    }))
}

fn hash_debug(hasher: &mut impl std::hash::Hasher, value: &impl std::fmt::Debug) {
    use std::hash::Hash;
    format!("{value:?}").hash(hasher);
}

fn hash_file_state(hasher: &mut impl std::hash::Hasher, path: &std::path::Path) {
    use std::hash::Hash;
    path.hash(hasher);
    if let Ok(metadata) = std::fs::metadata(path) {
        metadata.len().hash(hasher);
        if let Ok(modified) = metadata.modified() {
            modified.duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_nanos()).unwrap_or(0).hash(hasher);
        }
    }
}

fn hash_path_list(hasher: &mut impl std::hash::Hasher, values: &folia_visualizer::Values, key: &str) {
    if let Some(items) = values.opaque(key).and_then(toml::Value::as_array) {
        for path in items.iter().filter_map(toml::Value::as_str) {
            hash_file_state(hasher, std::path::Path::new(path));
        }
    }
}

/// Read one uploaded image into the native encoder and expose it through the same `{id,name,url}`
/// asset shape upstream's IndexedDB/object-url store carried. The URL is only an in-process key;
/// upstream blob URLs likewise never left the browser context.
fn host_file_asset(
    path: &str,
    id_prefix: &str,
    index: usize,
    encoder: &mut folia_obs::ObsCssMemoryAssetEncoder,
) -> Option<folia_obs::NamedImageAsset> {
    if path.is_empty() {
        return None;
    }
    let path_obj = std::path::Path::new(path);
    let bytes = std::fs::read(path_obj).ok()?;
    let mime = image_mime(path_obj, &bytes).to_owned();
    let name = path_obj.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_owned());
    let source_url = format!("folia-file://{id_prefix}/{index}/{path}");
    encoder.insert_blob(source_url.clone(), mime, bytes);
    Some(folia_obs::NamedImageAsset { id: format!("{id_prefix}-{index}-{name}"), name, url: source_url })
}

fn cappella_host_pack(
    settings: &AppSettings,
    key: &str,
    id_prefix: &str,
    encoder: &mut folia_obs::ObsCssMemoryAssetEncoder,
) -> Vec<folia_obs::NamedImageAsset> {
    let values = settings.tuning_of(folia_visualizer::Style::Cappella);
    values
        .opaque(key)
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .enumerate()
        .filter_map(|(index, path)| host_file_asset(path, id_prefix, index, encoder))
        .collect()
}

struct HostObsCssInput {
    tunings: folia_obs::ObsCustomCssTuningSources<'static>,
    background: Option<folia_obs::NamedImageAsset>,
    portrait: Option<folia_obs::NamedImageAsset>,
    emojis: Vec<folia_obs::NamedImageAsset>,
    avatars: Vec<folia_obs::NamedImageAsset>,
    encoder: folia_obs::ObsCssMemoryAssetEncoder,
}

fn host_obs_css_input(settings: &AppSettings) -> HostObsCssInput {
    let mut encoder = folia_obs::ObsCssMemoryAssetEncoder::new();
    let monet_background =
        folia_visualizer::monet_background::Tuning::read(settings.visualizer.tables.get("monet_background_tuning"));
    let nomand = folia_visualizer::nomand::Tuning::read(settings.visualizer.tables.get("nomand_background_tuning"));
    let monet = settings.tuning_of(folia_visualizer::Style::Monet);
    let cappella = settings.tuning_of(folia_visualizer::Style::Cappella);
    let monet_background_source: &'static str =
        if monet_background.uploaded { "uploaded-global" } else { "cover-derived" };
    let nomand_background_image_source: &'static str =
        if nomand.uploaded { "uploaded-global" } else { "cover-derived" };
    let static_choice = |value: &str, default: &'static str| -> &'static str {
        match value {
            "builtin" => "builtin",
            "color" => "color",
            "cover" => "cover",
            "custom" => "custom",
            "none" => "none",
            _ => default,
        }
    };
    let monet_portrait_source =
        static_choice(monet.choice(folia_visualizer::Style::Monet.manifest(), "portraitSource"), "cover");
    let cappella_emoji_pack_source =
        static_choice(cappella.choice(folia_visualizer::Style::Cappella.manifest(), "emojiPackSource"), "builtin");
    let cappella_avatar_source =
        static_choice(cappella.choice(folia_visualizer::Style::Cappella.manifest(), "avatarSource"), "cover");
    let background =
        custom_background_path(settings).and_then(|path| host_file_asset(path, "monet-background", 0, &mut encoder));
    let portrait = monet.path("portraitPath").and_then(|path| host_file_asset(path, "monet-portrait", 0, &mut encoder));
    let emojis = cappella_host_pack(settings, "cappellaCustomEmojiPack", "cappella-emoji", &mut encoder);
    let avatars = cappella_host_pack(settings, "cappellaCustomAvatarPack", "cappella-avatar", &mut encoder);
    HostObsCssInput {
        tunings: folia_obs::ObsCustomCssTuningSources {
            monet_background_source,
            nomand_background_image_source,
            monet_portrait_source,
            cappella_emoji_pack_source,
            cappella_avatar_source,
        },
        background,
        portrait,
        emojis,
        avatars,
        encoder,
    }
}

fn readable_path(value: Option<&str>) -> bool {
    value.is_some_and(|path| !path.is_empty() && std::path::Path::new(path).is_file())
}

fn pack_has_readable_file(settings: &AppSettings, key: &str) -> bool {
    settings
        .tuning_of(folia_visualizer::Style::Cappella)
        .opaque(key)
        .and_then(toml::Value::as_array)
        .is_some_and(|items| items.iter().filter_map(toml::Value::as_str).any(|path| readable_path(Some(path))))
}

/// `computeHasUploadedObsAsset` over the Rust file-path adaptation of the upstream asset store.
pub fn has_uploaded_obs_asset(settings: &AppSettings) -> bool {
    let input = host_obs_css_input(settings);
    let uses_uploaded_background = input.tunings.monet_background_source == "uploaded-global"
        || input.tunings.nomand_background_image_source == "uploaded-global";
    let uses_custom_portrait = input.tunings.monet_portrait_source == "custom";
    let uses_custom_emojis = input.tunings.cappella_emoji_pack_source == "custom"
        && pack_has_readable_file(settings, "cappellaCustomEmojiPack");
    let uses_custom_avatars = input.tunings.cappella_avatar_source == "custom"
        && pack_has_readable_file(settings, "cappellaCustomAvatarPack");
    (uses_uploaded_background && input.background.is_some())
        || (uses_custom_portrait && input.portrait.is_some())
        || uses_custom_emojis
        || uses_custom_avatars
}

/// Host adapter for `buildObsCustomCss`: file bytes replace IndexedDB blobs, while selection,
/// GIF passthrough, downgrade and CSS assembly stay in the fixture-verified core.
pub fn build_host_obs_custom_css(settings: &AppSettings) -> Option<folia_obs::BuildObsCustomCssResult> {
    let mut input = host_obs_css_input(settings);
    let assets = folia_obs::ObsCustomCssAssets {
        monet_background_image: input.background.as_ref(),
        monet_portrait_image: input.portrait.as_ref(),
        cappella_custom_emoji_images: &input.emojis,
        cappella_custom_avatar_images: &input.avatars,
    };
    folia_obs::build_obs_custom_css(&input.tunings, &assets, &mut input.encoder)
}

/// Fingerprint the non-volatile inputs of the OBS config. This is not the upstream transport
/// signature: it is the host-side memo key that reproduces React's dependency-bound recomputation.
pub fn config_input_signature(state: &AppState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hash_debug(&mut hasher, &state.playback.current());
    hash_debug(&mut hasher, &state.playback.lyrics());
    hash_debug(&mut hasher, &state.settings.appearance);
    hash_debug(&mut hasher, &state.settings.theme);
    hash_debug(&mut hasher, &state.settings.graphics);
    hash_debug(&mut hasher, &state.settings.stage);
    hash_debug(&mut hasher, &state.settings.visualizer.tables);
    hash_debug(&mut hasher, &state.config.style);
    hash_debug(&mut hasher, &state.config.theme);
    hash_debug(&mut hasher, &state.config.typography);
    hash_debug(&mut hasher, &state.config.daylight);
    hash_debug(&mut hasher, &state.config.static_mode);
    hash_debug(&mut hasher, &state.config.show_harmony);
    hash_debug(&mut hasher, &state.config.subtitle_font_scale);
    hash_debug(&mut hasher, &state.nav);
    hash_debug(&mut hasher, &state.i18n.language());
    state.scene_seed().hash(&mut hasher);

    let cappella = state.settings.tuning_of(folia_visualizer::Style::Cappella);
    hash_path_list(&mut hasher, &cappella, "cappellaCustomEmojiPack");
    hash_path_list(&mut hasher, &cappella, "cappellaCustomAvatarPack");
    if let Some(path) = state.settings.tuning_of(folia_visualizer::Style::Monet).path("portraitPath") {
        hash_file_state(&mut hasher, std::path::Path::new(path));
    }
    if let Some(path) = custom_background_path(&state.settings) {
        hash_file_state(&mut hasher, std::path::Path::new(path));
    }
    let tempera = state.settings.tuning_of(folia_visualizer::Style::Tempera);
    for image in folia_visualizer::styles::tempera::layer_images::layer_images_from_toml(tempera.opaque("layerImages"))
    {
        hash_file_state(&mut hasher, std::path::Path::new(&image.path));
    }
    if let Some(track) = state.playback.current() {
        hash_file_state(&mut hasher, &track.path);
        if let Some(parent) = track.path.parent() {
            for name in ["cover.jpg", "cover.png", "folder.jpg", "folder.png", "front.jpg", "front.png"] {
                hash_file_state(&mut hasher, &parent.join(name));
            }
        }
    }
    hasher.finish()
}

/// Assemble the config input for one frame. Missing host slices are explicit empty/default inputs,
/// while the object construction/dedupe itself remains the fixture-verified `folia-obs` logic.
pub fn config_parts(state: &AppState, updated_at_ms: f64) -> folia_obs::ObsBrowserSourceConfigParts {
    let settings = &state.settings;
    let subtitle = &settings.appearance.subtitle;
    let track = state.playback.current();
    let main_lyrics = state.playback.lyrics();
    let main_lyrics = track.and_then(|_| {
        (!main_lyrics.lines.is_empty() || main_lyrics.title.is_some() || main_lyrics.artist.is_some()).then(|| lyrics_json(main_lyrics))
    });
    let web_obs = folia_obs::select_web_obs_source(
        state.settings.stage.enable_now_playing_stage,
        state.settings.stage.enable_playercap_stage,
    );
    let stage_source = if state.active_playback_context == "stage" {
        web_obs.map(|source| source.as_str()).or_else(|| state.settings.stage.mode_enabled.then(|| state.settings.stage.stage_mode_source()))
    } else {
        state.settings.stage.mode_enabled.then(|| state.settings.stage.stage_mode_source())
    };
    let player_cap_stage = state.active_playback_context == "stage" && stage_source == Some("playercap");
    let now_playing_stage = state.active_playback_context == "stage" && stage_source == Some("now-playing");
    let stage_api_stage = state.active_playback_context == "stage" && stage_source == Some("stage-api");
    let external_stage = player_cap_stage || now_playing_stage || stage_api_stage;
    let current_song = if player_cap_stage {
        state.stage_host.player_cap_current_song.clone()
    } else if now_playing_stage {
        state.stage_host.now_playing_current_song.clone()
    } else if stage_api_stage {
        state.stage_host.stage_api_current_song.clone()
    } else {
        track.map(|track| json!({"id":track.id,"name":track.title})).unwrap_or(Value::Null)
    };
    let (song_artist, song_album) = if external_stage {
        (!current_song.is_null()).then(|| provider_metadata_labels_from_song(&current_song)).unwrap_or((None, None))
    } else {
        track.map(provider_metadata_labels).unwrap_or((None, None))
    };
    let cover_url = if external_stage {
        current_song.pointer("/album/coverUrl").and_then(Value::as_str).filter(|value| !value.is_empty()).map(str::to_owned)
    } else {
        track.and_then(cover_data_url)
    };
    let lyrics = if player_cap_stage {
        state.stage_host.player_cap_session.lyrics.clone()
    } else if now_playing_stage {
        state.stage_host.now_playing_lyrics.as_ref().map(|lyrics| lyrics_json(lyrics)).unwrap_or(Value::Null)
    } else if stage_api_stage {
        state.stage_host.stage_api_lyrics.as_ref().map(|lyrics| lyrics_json(lyrics)).unwrap_or(Value::Null)
    } else {
        main_lyrics.unwrap_or(Value::Null)
    };
    folia_obs::ObsBrowserSourceConfigParts {
        active_playback_context: json!(state.active_playback_context),
        stage_source: stage_source.map_or(Value::Null, |source| json!(source)),
        current_song: (!current_song.is_null()).then_some(current_song),
        song_artist,
        song_album,
        cover_url,
        lyrics: (!lyrics.is_null()).then_some(lyrics),
        theme: theme_json(&state.config.theme),
        subtitle_theme: Some(subtitle_theme_json(state)),
        is_daylight: state.config.daylight,
        visualizer_mode: json!(state.config.style.id()),
        visualizer_tunings: Some(visualizer_tunings_json(settings)),
        background: background_json(settings),
        resolved_monet_background_image: monet_background_asset(settings),
        lyrics_font_scale: number32(settings.appearance.lyrics_font_scale),
        subtitle_font_scale: number32(subtitle.font_scale),
        visualizer_opacity: number32(settings.appearance.visualizer_opacity),
        subtitle_overlay_opacity: number32(subtitle.opacity),
        subtitle_overlay_background: json!(subtitle.background),
        subtitle_upcoming_lyrics_blur: json!(subtitle.upcoming_blur),
        show_harmony_subtitle: json!(subtitle.show_harmony),
        harmony_subtitle_background: json!(subtitle.harmony_background),
        static_mode: state.config.static_mode,
        hide_translation_subtitle: matches!(state.nav, crate::state::NavSurface::Player) && subtitle.hide_translation,
        show_subtitle_translation: json!(subtitle.content_mode != folia_core::SubtitleContentMode::None),
        subtitle_content_mode: serde_json::to_value(subtitle.content_mode).unwrap_or(Value::Null),
        subtitle_overlay_layout: serde_json::to_value(&subtitle.layout).unwrap_or(Value::Null),
        seed: json!(state.scene_seed()),
        cappella_custom_emoji_images: cappella_pack_assets(settings, "cappellaCustomEmojiPack", "cappella-emoji"),
        cappella_custom_avatar_images: cappella_pack_assets(settings, "cappellaCustomAvatarPack", "cappella-avatar"),
        monet_portrait_image: monet_portrait_asset(settings),
        tempera_layer_image_assets: tempera_layer_assets(settings),
        now_playing_card: if settings.stage.obs_track_card { now_playing_card_json(settings) } else { Value::Null },
        language: state.i18n.language().code().to_owned(),
        updated_at_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obs_provider_metadata_uses_structured_online_rows() {
        let track = folia_core::Track {
            id: -7,
            path: std::path::PathBuf::new(),
            title: "Song".to_owned(),
            artist: Some("Display fallback".to_owned()),
            album: Some("Album".to_owned()),
            album_artist: None,
            track_no: None,
            disc_no: None,
            duration: 12.3,
            online: Some(folia_core::OnlineId { provider: "fixture".to_owned(), id: "99".to_owned() }),
            online_info: Some(folia_core::OnlineTrackInfo {
                album_id: "alb".to_owned(),
                artists: vec![
                    folia_core::ArtistRef { id: "1".to_owned(), name: "First".to_owned() },
                    folia_core::ArtistRef { id: "2".to_owned(), name: "Second".to_owned() },
                ],
                audio_id: String::new(),
                isrc: None,
                quality_hashes: Default::default(),
                original_name: None,
            }),
            cover_url: None,
            replay_gain: None,
            bpm: None,
            explicit: false,
            mtime: 0,
            has_embedded_lyrics: false,
        };
        let input = playback_song_metadata_input(&track);
        assert_eq!(input.pointer("/artists/1/name"), Some(&json!("Second")));
        assert_eq!(input.pointer("/album/id"), Some(&json!("alb")));
        assert_eq!(input["durationMs"], json!(12300.0));
        assert_eq!(provider_metadata_labels(&track), (Some("First, Second".to_owned()), Some("Album".to_owned())));
    }
}
