// Portable M3U8 playlist export, ported from upstream `foliaPlaylistM3u.ts`
// (`serializeFoliaPlaylistToM3u8`). Pure functions; the caller owns the file dialog and the write.

use std::path::Path;

use folia_core::Track;

pub struct M3uExport {
    pub content: String,
    pub exported: usize,
    pub skipped: usize,
}

/// `sanitizeM3uText`: line breaks become spaces, ends trimmed.
fn sanitize(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_owned()
}

/// `normalizeM3uPath`: one slash-separated comparison form without the drive letter or dot segments.
pub fn normalize_m3u_path(raw: &Path) -> Option<String> {
    let text = raw.to_string_lossy().replace('\\', "/");
    let text = text.trim_start_matches('\u{FEFF}');
    let mut text = text.to_owned();
    // file:// URLs degrade to their path part; other URL schemes never export.
    if text.to_lowercase().starts_with("file://") {
        text = text[7..].trim_start_matches('/').to_owned();
    } else if text.contains("://") {
        return None;
    }
    // Strip `/C:/` or `C:/` drive prefixes exactly like the original.
    let bytes = text.as_bytes();
    if bytes.len() >= 3 && bytes[1] == b':' && bytes[2] == b'/' {
        text = text[3..].to_owned();
    } else if bytes.len() >= 4 && bytes[0] == b'/' && bytes[2] == b':' && bytes[3] == b'/' {
        text = text[4..].to_owned();
    }
    let mut segments: Vec<&str> = Vec::new();
    for segment in text.split('/') {
        let trimmed = segment.trim();
        if trimmed.is_empty() || trimmed == "." {
            continue;
        }
        if trimmed == ".." {
            segments.pop();
            continue;
        }
        segments.push(trimmed);
    }
    (!segments.is_empty()).then(|| segments.join("/"))
}

/// `getExportPath`: relative to the shared first segment when every song shares one root.
fn export_path(normalized: &str, shared_root: Option<&str>) -> String {
    match shared_root {
        Some(root) if normalized.starts_with(&format!("{root}/")) => normalized[root.len() + 1..].to_owned(),
        _ => normalized.to_owned(),
    }
}

/// `serializeFoliaPlaylistToM3u8`. The Rust port's playlists only hold local files, so nothing is
/// skipped in practice; `skipped` still reports entries whose path did not normalize.
pub fn playlist_m3u8(name: &str, tracks: &[&Track]) -> M3uExport {
    let normalized: Vec<Option<String>> = tracks.iter().map(|track| normalize_m3u_path(&track.path)).collect();
    let mut roots = std::collections::BTreeSet::new();
    for path in normalized.iter().flatten() {
        if let Some(first) = path.split('/').next() {
            roots.insert(first.to_owned());
        }
    }
    let shared_root = (roots.len() == 1).then(|| roots.into_iter().next()).flatten();
    let mut lines = vec!["#EXTM3U".to_owned(), format!("#PLAYLIST:{}", sanitize(name))];
    let mut exported = 0;
    let mut skipped = 0;
    for (track, path) in tracks.iter().zip(&normalized) {
        let Some(path) = path else {
            skipped += 1;
            continue;
        };
        let display = sanitize(
            &[track.artist.clone().unwrap_or_default(), track.title.clone()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" - "),
        );
        lines.push(format!("#EXTINF:{},{}", track.duration.round().max(0.0) as i64, display));
        lines.push(export_path(path, shared_root.as_deref()));
        exported += 1;
    }
    M3uExport { content: format!("{}\r\n", lines.join("\r\n")), exported, skipped }
}
