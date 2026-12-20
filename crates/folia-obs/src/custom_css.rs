use base64::Engine;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// `{id, name, url}` image entry shared by the two Cappella custom packs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedImageAsset {
    pub id: String,
    pub name: String,
    pub url: String,
}

/// `parseObsCssDataUrl`: accept only a CSS `url(...)` wrapper around a data URL.
pub fn parse_obs_css_data_url(value: Option<&str>) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE
        .get_or_init(|| Regex::new(r#"url\(\s*["']?(data:[^"')]+)["']?\s*\)"#).expect("static OBS CSS data-url regex"));
    re.captures(value?).and_then(|captures| captures.get(1)).map(|capture| capture.as_str().to_owned())
}

fn js_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "null".to_owned(),
        serde_json::Value::Bool(value) => value.to_string(),
        serde_json::Value::Number(value) => value.to_string(),
        serde_json::Value::String(value) => value.clone(),
        serde_json::Value::Array(values) => values
            .iter()
            .map(|value| match value {
                serde_json::Value::Null => String::new(),
                serde_json::Value::Array(_) => js_string(value),
                serde_json::Value::Object(_) => "[object Object]".to_owned(),
                _ => js_string(value),
            })
            .collect::<Vec<_>>()
            .join(","),
        serde_json::Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn strip_css_string_quotes(value: &str) -> &str {
    let text = value.trim();
    if let Some(stripped) = text.strip_prefix('"').and_then(|text| text.strip_suffix('"')) {
        stripped
    } else if let Some(stripped) = text.strip_prefix('\'').and_then(|text| text.strip_suffix('\'')) {
        stripped
    } else {
        text
    }
}

/// `parseObsCssImageList`: malformed base64/JSON/shapes become an empty list.
pub fn parse_obs_css_image_list(value: Option<&str>) -> Vec<NamedImageAsset> {
    let Some(value) = value else { return Vec::new() };
    let stripped = strip_css_string_quotes(value);
    if stripped.is_empty() {
        return Vec::new();
    }
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(stripped) else { return Vec::new() };
    let Ok(text) = String::from_utf8(bytes) else { return Vec::new() };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    let Some(entries) = parsed.as_array() else { return Vec::new() };
    entries
        .iter()
        .filter(|entry| {
            entry.get("url").and_then(serde_json::Value::as_str).is_some_and(|url| url.starts_with("data:"))
        })
        .map(|entry| NamedImageAsset {
            id: entry.get("id").filter(|value| !value.is_null()).map_or_else(String::new, js_string),
            name: entry.get("name").filter(|value| !value.is_null()).map_or_else(String::new, js_string),
            url: entry.get("url").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
        })
        .collect()
}

pub const OBS_CSS_BACKGROUND_MAX_SIZE: usize = 1280;
pub const OBS_CSS_PORTRAIT_MAX_SIZE: usize = 640;
pub const OBS_CSS_CAPPELLA_AVATAR_MAX_SIZE: usize = 256;
pub const OBS_CSS_CAPPELLA_EMOJI_MAX_SIZE: usize = 128;
pub const OBS_CSS_BACKGROUND_QUALITY: f64 = 0.82;
pub const OBS_CSS_RAW_PORTRAIT_MAX_BYTES: usize = 8 * 1024 * 1024;
pub const OBS_CSS_RAW_CAPPELLA_ITEM_MAX_BYTES: usize = 4 * 1024 * 1024;
pub const OBS_CSS_TOTAL_MAX_BYTES: usize = 12 * 1024 * 1024;

const GIF_MIME: &str = "image/gif";
const OBS_CSS_BACKGROUND_VAR: &str = "--folia-obs-custom-bg";
const OBS_CSS_PORTRAIT_VAR: &str = "--folia-obs-custom-portrait";
const OBS_CSS_CAPPELLA_EMOJIS_VAR: &str = "--folia-obs-cappella-emojis";
const OBS_CSS_CAPPELLA_AVATARS_VAR: &str = "--folia-obs-cappella-avatars";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObsCssCanvasMime {
    Jpeg,
    Png,
}

impl ObsCssCanvasMime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObsCssSourceBlob {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

/// Raster/browser boundary of the upstream producer. `encode_bounded_data_url` is the browser canvas
/// operation; the selection, raw-GIF, budgeting, serialization, and CSS assembly algorithm is native.
pub trait ObsCssAssetEncoder {
    fn read_source_blob(&mut self, source_url: &str) -> Option<ObsCssSourceBlob>;
    fn encode_bounded_data_url(
        &mut self,
        source_url: &str,
        max_size: usize,
        mime_type: ObsCssCanvasMime,
        quality: Option<f64>,
    ) -> Option<String>;
}

#[derive(Debug, Clone)]
struct EncodedAsset {
    data_url: String,
    is_raw_gif: bool,
    source_url: String,
    canvas_max_size: usize,
    canvas_mime: ObsCssCanvasMime,
    canvas_quality: Option<f64>,
}

#[derive(Debug, Clone)]
struct EncodedPackEntry {
    id: String,
    name: String,
    encoded: EncodedAsset,
}

#[derive(Debug, Clone, Copy)]
pub struct ObsCustomCssTuningSources<'a> {
    pub monet_background_source: &'a str,
    pub nomand_background_image_source: &'a str,
    pub monet_portrait_source: &'a str,
    pub cappella_emoji_pack_source: &'a str,
    pub cappella_avatar_source: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct ObsCustomCssAssets<'a> {
    pub monet_background_image: Option<&'a NamedImageAsset>,
    pub monet_portrait_image: Option<&'a NamedImageAsset>,
    pub cappella_custom_emoji_images: &'a [NamedImageAsset],
    pub cappella_custom_avatar_images: &'a [NamedImageAsset],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildObsCustomCssResult {
    pub css: String,
    pub degraded_gif_count: usize,
}

fn encode_raw_gif_data_url(blob: &ObsCssSourceBlob) -> String {
    format!("data:{GIF_MIME};base64,{}", base64::engine::general_purpose::STANDARD.encode(&blob.bytes))
}

fn safe_encode_asset_data_url<E: ObsCssAssetEncoder + ?Sized>(
    encoder: &mut E,
    source_url: &str,
    canvas_max_size: usize,
    canvas_mime: ObsCssCanvasMime,
    raw_budget: usize,
    canvas_quality: Option<f64>,
) -> Option<EncodedAsset> {
    if raw_budget > 0 {
        if let Some(blob) = encoder.read_source_blob(source_url) {
            if blob.mime_type == GIF_MIME && blob.bytes.len() <= raw_budget {
                return Some(EncodedAsset {
                    data_url: encode_raw_gif_data_url(&blob),
                    is_raw_gif: true,
                    source_url: source_url.to_owned(),
                    canvas_max_size,
                    canvas_mime,
                    canvas_quality,
                });
            }
        }
    }
    encoder.encode_bounded_data_url(source_url, canvas_max_size, canvas_mime, canvas_quality).map(|data_url| {
        EncodedAsset {
            data_url,
            is_raw_gif: false,
            source_url: source_url.to_owned(),
            canvas_max_size,
            canvas_mime,
            canvas_quality,
        }
    })
}

fn encode_image_pack<E: ObsCssAssetEncoder + ?Sized>(
    encoder: &mut E,
    images: &[NamedImageAsset],
    canvas_max_size: usize,
    raw_budget: usize,
) -> Vec<EncodedPackEntry> {
    images
        .iter()
        .filter_map(|image| {
            safe_encode_asset_data_url(encoder, &image.url, canvas_max_size, ObsCssCanvasMime::Png, raw_budget, None)
                .map(|encoded| EncodedPackEntry { id: image.id.clone(), name: image.name.clone(), encoded })
        })
        .collect()
}

fn encode_base64_utf8(value: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(value.as_bytes())
}

fn serialise_encoded_pack(entries: &[EncodedPackEntry]) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let list: Vec<serde_json::Value> = entries
        .iter()
        .map(|entry| serde_json::json!({"id":entry.id,"name":entry.name,"url":entry.encoded.data_url}))
        .collect();
    Some(encode_base64_utf8(&serde_json::to_string(&list).unwrap_or_default()))
}

fn asset_len(asset: Option<&EncodedAsset>) -> usize {
    asset.map_or(0, |asset| asset.data_url.len())
}

fn total_bytes(
    background: Option<&EncodedAsset>,
    portrait: Option<&EncodedAsset>,
    emojis: &[EncodedPackEntry],
    avatars: &[EncodedPackEntry],
) -> usize {
    asset_len(background)
        + asset_len(portrait)
        + emojis.iter().map(|entry| entry.encoded.data_url.len()).sum::<usize>()
        + avatars.iter().map(|entry| entry.encoded.data_url.len()).sum::<usize>()
}

#[derive(Debug, Clone, Copy)]
enum AssetLocator {
    Background,
    Portrait,
    Emoji(usize),
    Avatar(usize),
}

fn largest_raw_gif(
    background: Option<&EncodedAsset>,
    portrait: Option<&EncodedAsset>,
    emojis: &[EncodedPackEntry],
    avatars: &[EncodedPackEntry],
) -> Option<AssetLocator> {
    let mut best: Option<(AssetLocator, usize)> = None;
    let mut consider = |locator, asset: &EncodedAsset| {
        if asset.is_raw_gif && best.as_ref().is_none_or(|(_, length)| asset.data_url.len() > *length) {
            best = Some((locator, asset.data_url.len()));
        }
    };
    if let Some(asset) = background {
        consider(AssetLocator::Background, asset);
    }
    if let Some(asset) = portrait {
        consider(AssetLocator::Portrait, asset);
    }
    for (index, entry) in emojis.iter().enumerate() {
        consider(AssetLocator::Emoji(index), &entry.encoded);
    }
    for (index, entry) in avatars.iter().enumerate() {
        consider(AssetLocator::Avatar(index), &entry.encoded);
    }
    best.map(|(locator, _)| locator)
}

fn asset_mut<'a>(
    locator: AssetLocator,
    background: &'a mut Option<EncodedAsset>,
    portrait: &'a mut Option<EncodedAsset>,
    emojis: &'a mut [EncodedPackEntry],
    avatars: &'a mut [EncodedPackEntry],
) -> Option<&'a mut EncodedAsset> {
    match locator {
        AssetLocator::Background => background.as_mut(),
        AssetLocator::Portrait => portrait.as_mut(),
        AssetLocator::Emoji(index) => emojis.get_mut(index).map(|entry| &mut entry.encoded),
        AssetLocator::Avatar(index) => avatars.get_mut(index).map(|entry| &mut entry.encoded),
    }
}

/// `buildObsCustomCss` with browser asset IO/canvas behind `ObsCssAssetEncoder`.
/// Selection predicates, raw-GIF passthrough, total-budget downgrade order, pack serialization,
/// and emitted CSS text follow upstream exactly.
pub fn build_obs_custom_css<E: ObsCssAssetEncoder + ?Sized>(
    tunings: &ObsCustomCssTuningSources<'_>,
    assets: &ObsCustomCssAssets<'_>,
    encoder: &mut E,
) -> Option<BuildObsCustomCssResult> {
    let uses_uploaded_background = tunings.monet_background_source == "uploaded-global"
        || tunings.nomand_background_image_source == "uploaded-global";
    let uses_custom_portrait = tunings.monet_portrait_source == "custom";
    let uses_custom_emojis =
        tunings.cappella_emoji_pack_source == "custom" && !assets.cappella_custom_emoji_images.is_empty();
    let uses_custom_avatars =
        tunings.cappella_avatar_source == "custom" && !assets.cappella_custom_avatar_images.is_empty();

    let mut background = if uses_uploaded_background {
        assets.monet_background_image.and_then(|image| {
            safe_encode_asset_data_url(
                encoder,
                &image.url,
                OBS_CSS_BACKGROUND_MAX_SIZE,
                ObsCssCanvasMime::Jpeg,
                0,
                Some(OBS_CSS_BACKGROUND_QUALITY),
            )
        })
    } else {
        None
    };
    let mut portrait = if uses_custom_portrait {
        assets.monet_portrait_image.and_then(|image| {
            safe_encode_asset_data_url(
                encoder,
                &image.url,
                OBS_CSS_PORTRAIT_MAX_SIZE,
                ObsCssCanvasMime::Png,
                OBS_CSS_RAW_PORTRAIT_MAX_BYTES,
                None,
            )
        })
    } else {
        None
    };
    let mut emoji_entries = if uses_custom_emojis {
        encode_image_pack(
            encoder,
            assets.cappella_custom_emoji_images,
            OBS_CSS_CAPPELLA_EMOJI_MAX_SIZE,
            OBS_CSS_RAW_CAPPELLA_ITEM_MAX_BYTES,
        )
    } else {
        Vec::new()
    };
    let mut avatar_entries = if uses_custom_avatars {
        encode_image_pack(
            encoder,
            assets.cappella_custom_avatar_images,
            OBS_CSS_CAPPELLA_AVATAR_MAX_SIZE,
            OBS_CSS_RAW_CAPPELLA_ITEM_MAX_BYTES,
        )
    } else {
        Vec::new()
    };

    let mut degraded_gif_count = 0usize;
    while total_bytes(background.as_ref(), portrait.as_ref(), &emoji_entries, &avatar_entries) > OBS_CSS_TOTAL_MAX_BYTES
    {
        let Some(locator) = largest_raw_gif(background.as_ref(), portrait.as_ref(), &emoji_entries, &avatar_entries)
        else {
            break;
        };
        let Some(target) = asset_mut(locator, &mut background, &mut portrait, &mut emoji_entries, &mut avatar_entries)
        else {
            break;
        };
        if let Some(snapshot) = encoder.encode_bounded_data_url(
            &target.source_url,
            target.canvas_max_size,
            target.canvas_mime,
            target.canvas_quality,
        ) {
            target.data_url = snapshot;
            target.is_raw_gif = false;
            degraded_gif_count += 1;
        } else {
            target.is_raw_gif = false;
        }
    }

    let mut declarations = Vec::new();
    if let Some(background) = &background {
        declarations.push(format!("  {OBS_CSS_BACKGROUND_VAR}: url(\"{}\");", background.data_url));
    }
    if let Some(portrait) = &portrait {
        declarations.push(format!("  {OBS_CSS_PORTRAIT_VAR}: url(\"{}\");", portrait.data_url));
    }
    if let Some(emoji_list) = serialise_encoded_pack(&emoji_entries) {
        declarations.push(format!("  {OBS_CSS_CAPPELLA_EMOJIS_VAR}: \"{emoji_list}\";"));
    }
    if let Some(avatar_list) = serialise_encoded_pack(&avatar_entries) {
        declarations.push(format!("  {OBS_CSS_CAPPELLA_AVATARS_VAR}: \"{avatar_list}\";"));
    }
    if declarations.is_empty() {
        return None;
    }

    let mut css = [
        "/* Folia OBS custom assets. Paste into OBS Browser Source -> Custom CSS. */",
        "body { background-color: rgba(0, 0, 0, 0); margin: 0; overflow: hidden; }",
        ":root {",
    ]
    .join("\n");
    css.push('\n');
    css.push_str(&declarations.join("\n"));
    css.push_str("\n}\n");
    Some(BuildObsCustomCssResult { css, degraded_gif_count })
}
