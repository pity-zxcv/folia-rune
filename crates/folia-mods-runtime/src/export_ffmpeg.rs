// ffmpeg pipe backend of `render.exportVideo`, ported from electron/modSystem/exportService.cjs and
// electron/alphaExport/ffmpegCapabilities.cjs. Frames arrive as raw pixels from a shell-injected
// renderer; everything else — capability probing, encoder arguments, process lifecycle, teardown —
// is exact upstream behavior implemented here.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

pub const EXPORT_MIN_WIDTH: f64 = 320.0;
pub const EXPORT_MAX_WIDTH: f64 = 3840.0;
pub const EXPORT_MIN_HEIGHT: f64 = 180.0;
pub const EXPORT_MAX_HEIGHT: f64 = 2160.0;
pub const EXPORT_MIN_FPS: f64 = 10.0;
pub const EXPORT_MAX_FPS: f64 = 60.0;
pub const EXPORT_MAX_DURATION_SEC: f64 = 15.0 * 60.0;

/// The transparent formats in the order they are offered, exactly ffmpegCapabilities.cjs.
pub struct AlphaFormat {
    pub id: &'static str,
    pub encoder: &'static str,
    pub extension: &'static str,
    pub muxer: &'static str,
    pub args: &'static [&'static str],
}

pub const ALPHA_FORMATS: &[AlphaFormat] = &[
    // ProRes 4444 carries alpha only in its 4444 profiles, at 10-bit 4:4:4.
    AlphaFormat {
        id: "prores",
        encoder: "prores_ks",
        extension: "mov",
        muxer: "mov",
        args: &["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"],
    },
    AlphaFormat {
        id: "vp9",
        encoder: "libvpx-vp9",
        extension: "webm",
        muxer: "webm",
        args: &["-c:v", "libvpx-vp9", "-pix_fmt", "yuva420p", "-b:v", "0", "-crf", "30", "-row-mt", "1"],
    },
    // QuickTime Animation: lossless RLE; argb is the one of its pixel formats with alpha.
    AlphaFormat { id: "qtrle", encoder: "qtrle", extension: "mov", muxer: "mov", args: &["-c:v", "qtrle", "-pix_fmt", "argb"] },
];

pub const ALPHA_FORMAT_IDS: &[&str] = &["prores", "vp9", "qtrle"];

pub fn find_alpha_format(id: &str) -> Option<&'static AlphaFormat> {
    ALPHA_FORMATS.iter().find(|format| format.id == id)
}

/// `ffmpeg version 7.1-full_build-www.gyan.dev Copyright ...` -> `7.1-full_build-www.gyan.dev`.
pub fn parse_ffmpeg_version(stdout: &str) -> Option<String> {
    let first = stdout.lines().find(|line| !line.trim().is_empty())?;
    let lower = first.to_ascii_lowercase();
    let start = lower.find("ffmpeg version ")? + "ffmpeg version ".len();
    first[start..].split_whitespace().next().map(str::to_owned)
}

/// Names from a `-encoders`/`-demuxers` listing: rows below the `------` rule, flags column then
/// name, comma-joined names split.
pub fn parse_codec_list(stdout: &str) -> Vec<String> {
    let lines: Vec<&str> = stdout.lines().collect();
    let rule = lines.iter().position(|line| {
        let trimmed = line.trim();
        trimmed.len() >= 2 && trimmed.chars().all(|char| char == '-')
    });
    let body: &[&str] = match rule {
        Some(index) => &lines[index + 1..],
        None => &lines,
    };
    let mut names = Vec::new();
    for line in body {
        // `<flags> <name> <description>`; flags are 1-6 uppercase-or-dot letters, an optional
        // lowercase device column `d` follows in newer builds.
        let rest = line.trim_start();
        let flags_len = rest.chars().take_while(|char| char.is_ascii_uppercase() || *char == '.').count();
        if flags_len == 0 || flags_len > 6 {
            continue;
        }
        let mut trimmed = rest[flags_len..].trim_start();
        if let Some(stripped) = trimmed.strip_prefix("d ") {
            trimmed = stripped;
        }
        let Some(name_token) = trimmed.split_whitespace().next() else { continue };
        // Rows without a description column are not codec rows.
        if name_token.is_empty() || trimmed[name_token.len()..].trim().is_empty() {
            continue;
        }
        for name in name_token.split(',') {
            if !name.is_empty() && !names.iter().any(|present| present == name) {
                names.push(name.to_owned());
            }
        }
    }
    names
}

#[derive(Debug, Clone)]
pub struct FfmpegStatus {
    pub path: PathBuf,
    pub available: bool,
    pub version: Option<String>,
    /// Alpha format ids this build's encoders support and whose raw pixel pipe it reads.
    pub formats: Vec<String>,
}

fn run_probe(binary: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new(binary).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// What a build can export: the transparent formats whose encoder it has, and whether it reads a
/// raw pixel pipe at all. Mirrors ffmpegCapabilities.cjs' probe.
pub fn probe_ffmpeg(binary: &Path) -> FfmpegStatus {
    let probe = |args: &[&str]| run_probe(binary, args);
    let version = probe(&["-version"]).and_then(|stdout| parse_ffmpeg_version(&stdout));
    let encoders = probe(&["-hide_banner", "-encoders"]).map(|stdout| parse_codec_list(&stdout)).unwrap_or_default();
    let demuxers = probe(&["-hide_banner", "-demuxers"]).map(|stdout| parse_codec_list(&stdout)).unwrap_or_default();
    let reads_raw_pipe = demuxers.iter().any(|name| name == "rawvideo");
    let formats = ALPHA_FORMATS
        .iter()
        .filter(|format| reads_raw_pipe && encoders.iter().any(|name| name == format.encoder))
        .map(|format| format.id.to_owned())
        .collect::<Vec<_>>();
    FfmpegStatus { path: binary.to_path_buf(), available: version.is_some(), version, formats }
}

/// `resolveFfmpeg`: a development override first, then the system PATH. Rune ships no bundled
/// ffmpeg yet, which upstream's packaged build does; the override is ignored in release builds
/// exactly like upstream's FOLIA_MOD_MARKET_* development variables.
pub fn resolve_ffmpeg(is_packaged: bool) -> Option<PathBuf> {
    if !is_packaged && let Some(asked) = std::env::var("FOLIA_EXPORT_FFMPEG").ok().filter(|asked| !asked.trim().is_empty()) {
        let path = PathBuf::from(asked.trim());
        if path.is_file() {
            return Some(path);
        }
    }
    // `where` on Windows, `which` elsewhere: the system ffmpeg upstream's fallback finds.
    let (probe, args): (&str, &[&str]) = if cfg!(windows) { ("where", &["ffmpeg"]) } else { ("which", &["ffmpeg"]) };
    let output = Command::new(probe).args(args.iter()).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first = stdout.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(PathBuf::from(first))
}

/// exportService.cjs `sanitizeFileName`.
pub fn sanitize_file_name(value: &str) -> String {
    let mut out = String::new();
    for char in value.chars() {
        if matches!(char, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (char as u32) < 0x20 {
            out.push('_');
        } else if char.is_whitespace() {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
        } else {
            out.push(char);
        }
    }
    let trimmed = out.trim().chars().take(80).collect::<String>();
    if trimmed.is_empty() { "folia-export".to_owned() } else { trimmed }
}

/// `buildDefaultOutputPath`: `<artist> - <title> - <stamp>.<ext>` under the exports directory.
pub fn build_default_output_path(exports_dir: &Path, song_meta: &Value, codec: &str) -> PathBuf {
    let title = song_meta.get("title").or_else(|| song_meta.get("name")).and_then(Value::as_str).unwrap_or("folia-export");
    let artist = song_meta
        .get("artist")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            song_meta
                .get("artists")
                .and_then(Value::as_array)
                .and_then(|artists| artists.first())
                .and_then(|artist| artist.get("name"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    // Seconds-resolution stamp: the name only has to be unique per export.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let title_part = sanitize_file_name(title);
    let artist_part = sanitize_file_name(&artist);
    let base = if artist.is_empty() { title_part } else { format!("{artist_part} - {title_part}") };
    let extension = find_alpha_format(codec).or_else(|| find_alpha_format("vp9")).map(|format| format.extension).unwrap_or("webm");
    exports_dir.join(format!("{base} - {stamp}.{extension}"))
}

/// `probeBitmapAlpha`: the four corners of the first captured frame decide whether the capture
/// carries alpha. BGRA layout (Windows/Linux) puts alpha at offset 3, RGBA (macOS) at offset 0.
pub fn probe_bitmap_alpha(bitmap: &[u8], width: usize, height: usize, alpha_offset: usize) -> bool {
    if width == 0 || height == 0 || bitmap.len() < width * height * 4 {
        return false;
    }
    let sample = |x: usize, y: usize| bitmap[(y * width + x) * 4 + alpha_offset];
    let corners = [sample(0, 0), sample(width - 1, 0), sample(0, height - 1), sample(width - 1, height - 1)];
    corners.iter().min().copied().unwrap_or(255) < 250
}

/// One frame supplier: index and presentation time in, raw pixels (width*height*4 bytes) out.
/// `None` ends the export with the capture-empty failure exactly like a blank capturePage.
pub type FrameSource = Arc<dyn Fn(usize, f64) -> Option<Vec<u8>> + Send + Sync>;

/// Runs the ffmpeg half of one export session: spawn, pipe frames, finalize or tear down.
/// `spec` is the normalized output of `normalize_export_spec`; the pixel format is bgra on
/// Windows/Linux and rgba on macOS exactly like upstream's capture pipeline.
/// Returns the upstream-shaped result JSON.
pub fn run_pipe_export(
    ffmpeg: &FfmpegStatus,
    spec: &Value,
    output_path: &Path,
    frames: &FrameSource,
    cancel: &AtomicBool,
    on_progress: &dyn Fn(Value),
) -> Value {
    let width = spec.get("width").and_then(Value::as_f64).unwrap_or(1920.0).round().max(1.0) as usize;
    let height = spec.get("height").and_then(Value::as_f64).unwrap_or(1080.0).round().max(1.0) as usize;
    let fps = spec.get("fps").and_then(Value::as_f64).unwrap_or(30.0);
    let start_sec = spec.get("startSec").and_then(Value::as_f64).unwrap_or(0.0);
    let end_sec = spec.get("endSec").and_then(Value::as_f64).unwrap_or(start_sec + 1.0);
    let codec = spec.get("codec").and_then(Value::as_str).unwrap_or("vp9");
    let transparent = spec.get("transparent").and_then(Value::as_bool).unwrap_or(true);
    let alpha_guaranteed = spec.get("alphaGuaranteed").and_then(Value::as_bool).unwrap_or(false);

    if !ffmpeg.available {
        return json!({"ok":false,"error":"export-ffmpeg-not-found"});
    }
    let Some(alpha_format) = find_alpha_format(codec) else { return json!({"ok":false,"error":"export-codec-unavailable"}) };
    if !ffmpeg.formats.iter().any(|format| format == codec) {
        return json!({"ok":false,"error":"export-codec-unavailable"});
    }

    let total_frames = ((end_sec - start_sec) * fps).ceil().max(1.0) as usize;
    let raw_pixel_format = if cfg!(target_os = "macos") { "rgba" } else { "bgra" };
    let mut args = vec![
        "-hide_banner".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
        "-y".to_owned(),
        "-f".to_owned(),
        "rawvideo".to_owned(),
        "-pixel_format".to_owned(),
        raw_pixel_format.to_owned(),
        "-video_size".to_owned(),
        format!("{width}x{height}"),
        "-framerate".to_owned(),
        format!("{fps}"),
        "-i".to_owned(),
        "pipe:0".to_owned(),
        "-frames:v".to_owned(),
        format!("{total_frames}"),
    ];
    args.extend(alpha_format.args.iter().map(|arg| (*arg).to_owned()));
    args.push("-f".to_owned());
    args.push(alpha_format.muxer.to_owned());
    args.push(output_path.to_string_lossy().into_owned());

    let mut child = match Command::new(&ffmpeg.path).args(&args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(child) => child,
        Err(_) => return json!({"ok":false,"error":"export-ffmpeg-not-found"}),
    };
    let alpha_offset = if cfg!(target_os = "macos") { 0usize } else { 3usize };
    let mut warnings = Vec::<String>::new();
    let mut alpha_probe_done = false;
    let mut failed: Option<String> = None;
    let mut written = 0usize;

    for frame in 0..total_frames {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let t_sec = start_sec + frame as f64 / fps;
        let Some(bitmap) = frames(frame, t_sec) else {
            failed = Some("export-capture-empty".to_owned());
            break;
        };
        if bitmap.len() != width * height * 4 {
            failed = Some("export-capture-empty".to_owned());
            break;
        }
        if transparent && !alpha_probe_done {
            alpha_probe_done = true;
            if !probe_bitmap_alpha(&bitmap, width, height, alpha_offset) {
                warnings.push("export-alpha-unavailable".to_owned());
                on_progress(json!({"phase":"rendering","frame":frame+1,"totalFrames":total_frames,"percent":0,"message":"export-alpha-unavailable"}));
            }
        }
        let write_result = child.stdin.as_mut().map(|stdin| stdin.write_all(&bitmap));
        match write_result {
            Some(Ok(())) => {}
            _ => {
                failed = Some("export-ffmpeg-stdin-closed".to_owned());
                break;
            }
        }
        written += 1;
        on_progress(json!({"phase":"rendering","frame":written,"totalFrames":total_frames,"percent":(written*100)/total_frames}));
    }

    // Deterministic teardown in every path: stdin closes, a cancelled/failed run kills the
    // process, and a partial output file is removed unless the encode completed.
    drop(child.stdin.take());
    let cancelled = cancel.load(Ordering::SeqCst) && written < total_frames;
    let mut keep_output = false;
    let result = if cancelled {
        let _ = child.kill();
        let _ = child.wait();
        json!({"ok":false,"cancelled":true,"error":"export-cancelled"})
    } else if let Some(error) = failed {
        let _ = child.kill();
        let _ = child.wait();
        json!({"ok":false,"error":error})
    } else {
        match child.wait() {
            Ok(status) if status.success() => {
                let size = std::fs::metadata(output_path).map(|meta| meta.len()).unwrap_or(0);
                keep_output = true;
                on_progress(json!({"phase":"done","frame":total_frames,"totalFrames":total_frames,"percent":100}));
                if !alpha_guaranteed && !warnings.iter().any(|warning| warning == "export-alpha-unavailable") {
                    warnings.push("export-alpha-not-guaranteed".to_owned());
                }
                json!({
                    "ok": true,
                    "outputPath": output_path.to_string_lossy(),
                    "frameCount": total_frames,
                    "sizeBytes": size,
                    "durationSec": end_sec - start_sec,
                    "backgroundMode": spec.get("backgroundMode").cloned().unwrap_or(json!("none")),
                    "transparent": transparent,
                    "warnings": warnings,
                })
            }
            _ => json!({"ok":false,"error":"export-ffmpeg-failed"}),
        }
    };
    if !keep_output {
        let _ = std::fs::remove_file(output_path);
    }
    result
}

/// A cancel shared with the shell: upstream's `cancelActiveExport` sets exactly this flag.
pub type ExportCancel = Arc<AtomicBool>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_codec_list_parse_like_upstream() {
        let version = "ffmpeg version 7.1-full_build-www.gyan.dev Copyright (c) 2000-2024\nbuilt with gcc";
        assert_eq!(parse_ffmpeg_version(version).as_deref(), Some("7.1-full_build-www.gyan.dev"));
        let encoders = "Encoders:\n V..... = Video\n ------\n V....D prores_ks           Apple ProRes\n V....D libvpx-vp9         VP9\n V....D matroska,webm      joined\n";
        let names = parse_codec_list(encoders);
        assert!(names.iter().any(|name| name == "prores_ks"), "{names:?}");
        assert!(names.iter().any(|name| name == "libvpx-vp9"), "{names:?}");
        assert!(names.iter().any(|name| name == "matroska") && names.iter().any(|name| name == "webm"), "{names:?}");
    }

    #[test]
    fn sanitize_and_output_path_match_upstream() {
        assert_eq!(sanitize_file_name("a/b:c*d?e\"f<g>h|i"), "a_b_c_d_e_f_g_h_i");
        assert_eq!(sanitize_file_name("  spaced   out  "), "spaced out");
        assert_eq!(sanitize_file_name(""), "folia-export");
        let path = build_default_output_path(Path::new("/out"), &json!({"title":"Song","artist":"Artist"}), "prores");
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("Artist - Song - "), "{name}");
        assert!(name.ends_with(".mov"), "{name}");
    }

    #[test]
    fn alpha_probe_reads_the_fourth_byte_of_bgra_corners() {
        let width = 4usize;
        let height = 4usize;
        let mut bitmap = vec![0u8; width * height * 4];
        for pixel in 0..width * height {
            bitmap[pixel * 4 + 3] = 255;
        }
        assert!(!probe_bitmap_alpha(&bitmap, width, height, 3));
        bitmap[3] = 0;
        assert!(probe_bitmap_alpha(&bitmap, width, height, 3));
    }

    #[test]
    fn pipe_export_encodes_real_frames_with_the_system_ffmpeg() {
        let Some(binary) = resolve_ffmpeg(false) else { eprintln!("no system ffmpeg; skipping"); return };
        let status = probe_ffmpeg(&binary);
        assert!(status.available, "ffmpeg probe failed");
        if !status.formats.iter().any(|format| format == "prores") {
            eprintln!("system ffmpeg lacks prores_ks; skipping");
            return;
        }
        let width = 64usize;
        let height = 36usize;
        let fps = 10.0f64;
        let total = 8usize;
        let spec = json!({
            "width": width, "height": height, "fps": fps, "startSec": 0.0, "endSec": total as f64 / fps,
            "codec": "prores", "transparent": false, "backgroundMode": "theme", "alphaGuaranteed": true
        });
        let output = std::env::temp_dir().join(format!("folia-export-test-{}-{}.mov", std::process::id(), total));
        let frames: FrameSource = Arc::new(move |frame, _t| {
            // Opaque frames shifting black -> gray so the encode is not degenerate.
            let shade = (frame * 30) as u8;
            let mut bitmap = vec![0u8; width * height * 4];
            for pixel in 0..width * height {
                bitmap[pixel * 4] = shade;
                bitmap[pixel * 4 + 1] = shade;
                bitmap[pixel * 4 + 2] = shade;
                bitmap[pixel * 4 + 3] = 255;
            }
            Some(bitmap)
        });
        let progress = std::sync::Mutex::new(Vec::new());
        let result = run_pipe_export(&status, &spec, &output, &frames, &AtomicBool::new(false), &|event| {
            progress.lock().unwrap().push(event.get("phase").and_then(Value::as_str).unwrap_or("?").to_owned());
        });
        assert_eq!(result.get("ok").and_then(Value::as_bool), Some(true), "{result}");
        assert_eq!(result.get("frameCount").and_then(Value::as_u64), Some(total as u64));
        assert!(result.get("sizeBytes").and_then(Value::as_u64).unwrap_or(0) > 0);
        assert!(output.is_file() && std::fs::metadata(&output).unwrap().len() > 0);
        let phases = progress.lock().unwrap();
        assert!(phases.iter().any(|phase| phase == "rendering") && phases.last().map(String::as_str) == Some("done"), "{phases:?}");
        let _ = std::fs::remove_file(output);
    }

    #[test]
    fn pipe_export_cancel_removes_the_partial_output() {
        let Some(binary) = resolve_ffmpeg(false) else { eprintln!("no system ffmpeg; skipping"); return };
        let status = probe_ffmpeg(&binary);
        if !status.formats.iter().any(|format| format == "prores") {
            eprintln!("system ffmpeg lacks prores_ks; skipping");
            return;
        }
        let width = 64usize;
        let height = 36usize;
        let spec = json!({"width":width,"height":height,"fps":10.0,"startSec":0.0,"endSec":60.0,"codec":"prores","transparent":false,"alphaGuaranteed":true});
        let output = std::env::temp_dir().join(format!("folia-export-cancel-{}.mov", std::process::id()));
        let cancel = AtomicBool::new(false);
        cancel.store(true, Ordering::SeqCst);
        let frames: FrameSource = Arc::new(move |_frame, _t| Some(vec![255u8; width * height * 4]));
        let result = run_pipe_export(&status, &spec, &output, &frames, &cancel, &|_| {});
        assert_eq!(result.get("cancelled").and_then(Value::as_bool), Some(true), "{result}");
        assert!(!output.exists(), "partial output was left behind");
    }
}
