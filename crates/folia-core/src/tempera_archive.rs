//! Port of `folia-major/src/services/temperaImageArchiveFormat.ts` and
//! `folia-major/src/services/temperaImageArchive.ts`.
//!
//! Validates Tempera layer-image pool manifests, detects image MIME types, and reads/writes
//! `folia-tempera-pool` ZIP archives with pre-inflate size probing.

use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Read, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const TEMPERA_ARCHIVE_KIND: &str = "folia-tempera-pool";
pub const TEMPERA_ARCHIVE_SCHEMA_VERSION: u32 = 1;
/// 512 MB pre-inflate total uncompressed size limit.
pub const TEMPERA_ARCHIVE_MAX_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
pub const TEMPERA_MAX_LAYER_IMAGES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemperaLayerImageAlign {
    Left,
    Center,
    Right,
    #[default]
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemperaLayerImageVerticalAlign {
    Top,
    Center,
    #[default]
    Bottom,
    Free,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemperaLayerImage {
    pub id: String,
    pub name: String,
    pub align: TemperaLayerImageAlign,
    #[serde(rename = "verticalAlign")]
    pub vertical_align: TemperaLayerImageVerticalAlign,
    pub scale: f64,
    pub opacity: f64,
}

impl TemperaLayerImage {
    pub const DEFAULT_ALIGN: TemperaLayerImageAlign = TemperaLayerImageAlign::Free;
    pub const DEFAULT_VERTICAL_ALIGN: TemperaLayerImageVerticalAlign = TemperaLayerImageVerticalAlign::Bottom;
    pub const DEFAULT_SCALE: f64 = 0.7;
    pub const DEFAULT_OPACITY: f64 = 1.0;
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemperaArchiveImageEntry {
    pub image: TemperaLayerImage,
    pub bytes: Vec<u8>,
    pub mime_type: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemperaImageArchiveExportResult {
    pub bytes: Vec<u8>,
    pub exported: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemperaImageArchiveImportResult {
    pub entries: Vec<TemperaArchiveImageEntry>,
    pub skipped: usize,
    pub truncated: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemperaArchiveError {
    TooLarge,
    InvalidBackup(String),
    UnsupportedImageType(String),
    MissingEntry(String),
    Zip(String),
    Json(String),
}

impl std::fmt::Display for TemperaArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "Tempera pool backup is too large to import"),
            Self::InvalidBackup(msg) => write!(f, "{msg}"),
            Self::UnsupportedImageType(label) => write!(f, "Unsupported Tempera image type: {label}"),
            Self::MissingEntry(path) => write!(f, "Tempera pool zip is missing {path}"),
            Self::Zip(msg) => write!(f, "zip error: {msg}"),
            Self::Json(msg) => write!(f, "json error: {msg}"),
        }
    }
}

impl std::error::Error for TemperaArchiveError {}

fn extension_by_mime(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/svg+xml" => Some("svg"),
        _ => None,
    }
}

fn mime_by_extension(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn extension_from_name(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let dot = lower.rfind('.')?;
    let ext = &lower[dot + 1..];
    if ext.is_empty() || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    match ext {
        "png" => Some("png"),
        "jpg" => Some("jpg"),
        "jpeg" => Some("jpeg"),
        "webp" => Some("webp"),
        "gif" => Some("gif"),
        "svg" => Some("svg"),
        _ => None,
    }
}

/// Gives every new archive entry an explicit, decoder-safe image extension.
pub fn build_tempera_archive_entry_path(id: &str, name: &str, mime_type: &str) -> Result<String, TemperaArchiveError> {
    let ext = extension_by_mime(mime_type).or_else(|| extension_from_name(name));
    let Some(ext) = ext else {
        let label = if !mime_type.is_empty() { mime_type } else { name };
        return Err(TemperaArchiveError::UnsupportedImageType(label.to_owned()));
    };
    Ok(format!("images/{id}.{ext}"))
}

fn clamp_number(value: Option<&Value>, fallback: f64, min: f64, max: f64) -> f64 {
    match value.and_then(Value::as_f64) {
        Some(n) if n.is_finite() => n.clamp(min, max),
        _ => fallback,
    }
}

/// Converts untrusted manifest data into the exact placement range accepted by the editor.
pub fn normalize_placement(value: &Value) -> Option<TemperaLayerImage> {
    let obj = value.as_object()?;
    let raw_id = obj.get("id")?.as_str()?;
    let id = raw_id.trim();
    if id.is_empty() || id.len() > 512 || id.chars().any(|c| c == '\\' || c == '/' || (c as u32) <= 0x1F) {
        return None;
    }
    let name =
        obj.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("image").to_owned();
    let align = match obj.get("align").and_then(Value::as_str) {
        Some("left") => TemperaLayerImageAlign::Left,
        Some("center") => TemperaLayerImageAlign::Center,
        Some("right") => TemperaLayerImageAlign::Right,
        Some("free") => TemperaLayerImageAlign::Free,
        _ => TemperaLayerImage::DEFAULT_ALIGN,
    };
    let vertical_align = match obj.get("verticalAlign").and_then(Value::as_str) {
        Some("top") => TemperaLayerImageVerticalAlign::Top,
        Some("center") => TemperaLayerImageVerticalAlign::Center,
        Some("bottom") => TemperaLayerImageVerticalAlign::Bottom,
        Some("free") => TemperaLayerImageVerticalAlign::Free,
        _ => TemperaLayerImage::DEFAULT_VERTICAL_ALIGN,
    };
    Some(TemperaLayerImage {
        id: id.to_owned(),
        name,
        align,
        vertical_align,
        scale: clamp_number(obj.get("scale"), TemperaLayerImage::DEFAULT_SCALE, 0.05, 2.0),
        opacity: clamp_number(obj.get("opacity"), TemperaLayerImage::DEFAULT_OPACITY, 0.0, 1.0),
    })
}

/// Detects MIME type from candidate filenames first, then magic bytes (PNG, JPEG, GIF, WEBP, SVG).
pub fn detect_image_mime_type(bytes: &[u8], names: &[&str]) -> Option<&'static str> {
    for &name in names {
        if let Some(ext) = extension_from_name(name) {
            if let Some(mime) = mime_by_extension(ext) {
                return Some(mime);
            }
        }
    }
    if bytes.len() >= 8 && bytes[0..4] == [0x89, 0x50, 0x4E, 0x47] {
        return Some("image/png");
    }
    if bytes.len() >= 3 && bytes[0..3] == [0xFF, 0xD8, 0xFF] {
        return Some("image/jpeg");
    }
    if bytes.len() >= 6 && bytes[0..4] == *b"GIF8" {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && bytes[0..4] == *b"RIFF" && bytes[8..12] == *b"WEBP" {
        return Some("image/webp");
    }
    let slice = &bytes[..bytes.len().min(2048)];
    let text = String::from_utf8_lossy(slice);
    let mut header = text.strip_prefix('\u{FEFF}').unwrap_or(&text).trim_start();
    if header.len() >= 5 && header[..5].eq_ignore_ascii_case("<?xml") {
        if let Some(end) = header.find('>') {
            header = header[end + 1..].trim_start();
        }
    }
    if header.len() >= 5
        && header[..4].eq_ignore_ascii_case("<svg")
        && header.as_bytes().get(4).is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
    {
        return Some("image/svg+xml");
    }
    None
}

/// Resolves valid manifest rows to their archived bytes while accepting the original bare-id schema.
pub fn collect_tempera_archive_entries(
    files: &BTreeMap<String, Vec<u8>>,
    manifest: &[Value],
) -> Vec<TemperaArchiveImageEntry> {
    let mut entries = Vec::new();
    for raw_image in manifest {
        let Some(image) = normalize_placement(raw_image) else {
            continue;
        };
        let prefix = format!("images/{}", image.id);
        let dot_prefix = format!("{prefix}.");
        let Some((path, bytes)) = files.iter().find(|(name, _)| {
            name.as_str() == prefix || (name.starts_with(&dot_prefix) && extension_from_name(name).is_some())
        }) else {
            continue;
        };
        let Some(mime_type) = detect_image_mime_type(bytes, &[path.as_str(), image.name.as_str()]) else {
            continue;
        };
        entries.push(TemperaArchiveImageEntry { image, bytes: bytes.clone(), mime_type: mime_type.to_owned() });
    }
    entries
}

/// Parses only the ZIP central directory and sums declared uncompressed sizes without inflating.
pub fn probe_uncompressed_size(zip_bytes: &[u8]) -> Result<u64, TemperaArchiveError> {
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| TemperaArchiveError::Zip(e.to_string()))?;
    let mut total = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(|e| TemperaArchiveError::Zip(e.to_string()))?;
        total = total.saturating_add(entry.size());
    }
    Ok(total)
}

/// Packs placements and resolved image bytes into a `folia-tempera-pool` ZIP archive.
/// Entries whose bytes are missing from `lookup` are dropped from the manifest and counted in `skipped`.
pub fn create_tempera_image_archive<F>(
    layer_images: &[TemperaLayerImage],
    lookup: F,
) -> Result<TemperaImageArchiveExportResult, TemperaArchiveError>
where
    F: Fn(&str) -> Option<(Vec<u8>, String)>,
{
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut kept_ids: HashSet<String> = HashSet::new();

    for image in layer_images {
        let Some((bytes, mime_type)) = lookup(&image.id) else {
            continue;
        };
        let entry_path = build_tempera_archive_entry_path(&image.id, &image.name, &mime_type)?;
        files.insert(entry_path, bytes);
        kept_ids.insert(image.id.clone());
    }

    let ordered: Vec<&TemperaLayerImage> = layer_images.iter().filter(|img| kept_ids.contains(&img.id)).collect();
    let pool_json = serde_json::to_vec_pretty(&serde_json::json!({ "layerImages": ordered }))
        .map_err(|e| TemperaArchiveError::Json(e.to_string()))?;
    let meta_json = serde_json::to_vec_pretty(&serde_json::json!({
        "kind": TEMPERA_ARCHIVE_KIND,
        "schemaVersion": TEMPERA_ARCHIVE_SCHEMA_VERSION,
        "imageCount": ordered.len(),
    }))
    .map_err(|e| TemperaArchiveError::Json(e.to_string()))?;
    files.insert("pool.json".to_owned(), pool_json);
    files.insert("meta.json".to_owned(), meta_json);

    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buf);
        let opts =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(6));
        for (path, data) in &files {
            writer.start_file(path, opts).map_err(|e| TemperaArchiveError::Zip(e.to_string()))?;
            writer.write_all(data).map_err(|e| TemperaArchiveError::Zip(e.to_string()))?;
        }
        writer.finish().map_err(|e| TemperaArchiveError::Zip(e.to_string()))?;
    }

    Ok(TemperaImageArchiveExportResult {
        bytes: buf.into_inner(),
        exported: ordered.len(),
        skipped: layer_images.len() - ordered.len(),
    })
}

fn read_json_entry(files: &BTreeMap<String, Vec<u8>>, path: &str) -> Result<Value, TemperaArchiveError> {
    let Some(bytes) = files.get(path) else {
        return Err(TemperaArchiveError::MissingEntry(path.to_owned()));
    };
    serde_json::from_slice(bytes).map_err(|e| TemperaArchiveError::Json(e.to_string()))
}

/// Validates and reads a `folia-tempera-pool` ZIP archive, enforcing the 512 MB pre-inflate limit
/// and pool capacity (`max_images`, default `TEMPERA_MAX_LAYER_IMAGES`).
pub fn read_tempera_image_archive(
    zip_bytes: &[u8],
    existing: &[TemperaLayerImage],
    max_images: Option<usize>,
) -> Result<TemperaImageArchiveImportResult, TemperaArchiveError> {
    let max_images = max_images.unwrap_or(TEMPERA_MAX_LAYER_IMAGES);
    if probe_uncompressed_size(zip_bytes)? > TEMPERA_ARCHIVE_MAX_UNCOMPRESSED_BYTES {
        return Err(TemperaArchiveError::TooLarge);
    }

    let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| TemperaArchiveError::Zip(e.to_string()))?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| TemperaArchiveError::Zip(e.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let mut data = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut data).map_err(|e| TemperaArchiveError::Zip(e.to_string()))?;
        files.insert(entry.name().to_owned(), data);
    }

    let meta = read_json_entry(&files, "meta.json")?;
    let kind_ok = meta.get("kind").and_then(Value::as_str) == Some(TEMPERA_ARCHIVE_KIND);
    let ver_ok = meta.get("schemaVersion").and_then(Value::as_u64) == Some(TEMPERA_ARCHIVE_SCHEMA_VERSION as u64);
    if !kind_ok || !ver_ok {
        return Err(TemperaArchiveError::InvalidBackup("Not a Folia canvas-image backup".to_owned()));
    }

    let pool = read_json_entry(&files, "pool.json")?;
    let manifest: Vec<Value> = pool.get("layerImages").and_then(Value::as_array).cloned().unwrap_or_default();
    let entries = collect_tempera_archive_entries(&files, &manifest);
    let skipped = manifest.len() - entries.len();

    let available = max_images.saturating_sub(existing.len());
    let truncated = entries.len().saturating_sub(available);
    let kept = entries.into_iter().take(available).collect();

    Ok(TemperaImageArchiveImportResult { entries: kept, skipped, truncated })
}
