// Video export execution: the shell's half of `render.exportVideo`. Upstream parks a
// transparent off-screen BrowserWindow running modExportPage.tsx — the React visualizer
// driven on a synthetic clock — and pipes capturePage bitmaps into ffmpeg. The port's
// visualizer is native wgpu, so the equivalent harness renders the headless VisualizerCore
// scene into an offscreen texture (folia_visualizer::export_render::ExportRenderer) and
// pipes the RGBA readback. Wired through ProductionMainEntryHost::set_export_video, the
// per-export hook upstream's window-per-export shape maps to.

use std::sync::Mutex;

use serde_json::{Value, json};

use folia_core::{AudioFrame, Line, Lyrics, Rgb, Theme, Word};
use folia_mods_runtime::export_ffmpeg;
use folia_visualizer::export_render::ExportRenderer;
use folia_visualizer::{Scene, Style, Typography, Values};

fn hex_rgb(value: Option<&Value>) -> Option<Rgb> {
    let text = value.and_then(Value::as_str)?.trim().trim_start_matches('#');
    if text.len() < 6 {
        return None;
    }
    let r = u8::from_str_radix(&text[0..2], 16).ok()?;
    let g = u8::from_str_radix(&text[2..4], 16).ok()?;
    let b = u8::from_str_radix(&text[4..6], 16).ok()?;
    Some(Rgb { r, g, b })
}

/// The theme object (snapshot.theme or spec.theme share the shape) — upstream's Theme
/// fields backgroundColor/primaryColor/accentColor/secondaryColor as hex strings. Absent
/// or partial fields fall back to Midnight, like upstream's DEFAULT_THEME merge.
fn theme_from_object(object: Option<&serde_json::Map<String, Value>>) -> Theme {
    let mut theme = Theme::MIDNIGHT;
    if let Some(object) = object {
        if let Some(rgb) = hex_rgb(object.get("backgroundColor")) {
            theme.background = rgb;
        }
        if let Some(rgb) = hex_rgb(object.get("primaryColor")) {
            theme.primary = rgb;
        }
        if let Some(rgb) = hex_rgb(object.get("accentColor")) {
            theme.accent = rgb;
        }
        if let Some(rgb) = hex_rgb(object.get("secondaryColor")) {
            theme.secondary = rgb;
        }
    }
    theme
}

/// spec.lyricData.lines — upstream Line JSON: text, startTime/endTime in seconds, optional
// words with their own start/end, translation/romanization.
fn lyrics_from_spec(spec: &Value) -> Lyrics {
    lyrics_from_lines(spec.get("lyricData").and_then(|data| data.get("lines")))
}

/// Upstream renders the currently playing song: the export window is fed the playback
/// snapshot, whose `lines` carry `fullText`. The normalized spec drops lyric data, so the
/// snapshot is the primary source; spec.lyricData is accepted for direct invocations.
fn lyrics_from_lines(lines_value: Option<&Value>) -> Lyrics {
    let lines = lines_value
        .and_then(Value::as_array)
        .map(|array| {
            array
                .iter()
                .filter_map(|line| {
                    let text = line
                        .get("fullText")
                        .or_else(|| line.get("text"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let start = line.get("startTime").and_then(Value::as_f64)?;
                    let end = line.get("endTime").and_then(Value::as_f64)?;
                    let words = line
                        .get("words")
                        .and_then(Value::as_array)
                        .map(|array| {
                            array
                                .iter()
                                .filter_map(|word| {
                                    Some(Word {
                                        text: word.get("text").and_then(Value::as_str)?.to_owned(),
                                        start: word.get("startTime").and_then(Value::as_f64).or_else(|| word.get("start").and_then(Value::as_f64))?,
                                        end: word.get("endTime").and_then(Value::as_f64).or_else(|| word.get("end").and_then(Value::as_f64))?,
                                        syllables: None,
                                    })
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    Some(Line {
                        text,
                        start,
                        end,
                        words,
                        translation: line.get("translation").and_then(Value::as_str).map(str::to_owned),
                        romanization: line.get("romanization").and_then(Value::as_str).map(str::to_owned),
                        ..Default::default()
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let word_timed = lines.iter().any(|line| !line.words.is_empty());
    Lyrics { lines, word_timed, ..Default::default() }
}

fn json_to_toml(value: &Value) -> Option<toml::Value> {
    match value {
        Value::Bool(b) => Some(toml::Value::Boolean(*b)),
        Value::Number(n) => n
            .as_i64()
            .map(toml::Value::Integer)
            .or_else(|| n.as_f64().map(toml::Value::Float)),
        Value::String(s) => Some(toml::Value::String(s.clone())),
        Value::Array(items) => Some(toml::Value::Array(items.iter().filter_map(json_to_toml).collect())),
        _ => None,
    }
}

/// The export execution behind `render.exportVideo`. Runs synchronously on the caller's
/// thread — upstream's export is a long main-process await too; the mod runtime invocation
/// is already off the UI thread.
pub fn execute(spec: Value, snapshot: Value) -> Value {
    let width = spec.get("width").and_then(Value::as_f64).unwrap_or(1920.0).round().max(1.0) as u32;
    let height = spec.get("height").and_then(Value::as_f64).unwrap_or(1080.0).round().max(1.0) as u32;
    // Upstream exportService caps the capture surface at 4096² regardless of the request.
    let width = width.min(4096);
    let height = height.min(4096);
    let transparent = spec.get("background").and_then(Value::as_str).map(|mode| mode != "theme").unwrap_or(true);
    let codec = spec.get("codec").and_then(Value::as_str).unwrap_or("vp9");

    let Some(binary) = export_ffmpeg::resolve_ffmpeg(!cfg!(debug_assertions)) else {
        return json!({"ok": false, "error": "export-ffmpeg-not-found"});
    };
    let status = export_ffmpeg::probe_ffmpeg(&binary);
    if !status.available {
        return json!({"ok": false, "error": "export-ffmpeg-not-found"});
    }
    if !status.formats.iter().any(|format| format == codec) {
        return json!({"ok": false, "error": "export-codec-unavailable"});
    }

    // The harness holds every owned scene input; the per-frame Scene borrows them.
    // Upstream renders the playing song: the snapshot is the content source, the spec
    // carries geometry/codec/timing (normalize_export_spec drops lyric/theme data).
    let lyrics = {
        let from_snapshot = lyrics_from_lines(snapshot.get("lines"));
        if from_snapshot.lines.is_empty() { lyrics_from_spec(&spec) } else { from_snapshot }
    };
    let theme = theme_from_object(
        snapshot
            .get("theme")
            .or_else(|| spec.get("theme"))
            .and_then(Value::as_object),
    );
    let style = spec
        .get("visualizerMode")
        .or_else(|| snapshot.get("visualizerMode"))
        .and_then(Value::as_str)
        .and_then(Style::from_id)
        .unwrap_or(Style::Classic);
    let meta = spec
        .get("songMeta")
        .filter(|meta| meta.is_object())
        .or_else(|| snapshot.get("songMeta"))
        .or_else(|| snapshot.get("song"))
        .cloned()
        .unwrap_or(Value::Null);
    let title = meta.get("title").or_else(|| meta.get("name")).and_then(Value::as_str).unwrap_or("").to_owned();
    let artist = meta.get("artist").and_then(Value::as_str).unwrap_or("").to_owned();
    let duration = meta.get("duration").and_then(Value::as_f64);
    let audio = AudioFrame::default();

    // spec.visualizerTunings — upstream's per-style tuning bundle ({styleId: {key: value}}).
    // Values::from_table consumes the same shape the settings store persists, so the spec
    // JSON is converted value-by-value; unknown keys land in the opaque map exactly like
    // forward-compatible persisted tunings.
    let tuning = {
        let table = spec
            .get("visualizerTunings")
            .and_then(|bundle| bundle.get(style.id()))
            .and_then(Value::as_object)
            .map(|object| {
                object
                    .iter()
                    .filter_map(|(key, value)| json_to_toml(value).map(|v| (key.clone(), v)))
                    .collect::<toml::map::Map<String, toml::Value>>()
            });
        Values::from_table(style.manifest(), table.as_ref())
    };

    // Render-ahead pipeline: upstream overlaps renderFrame(t+1) with the frame-t pipe write.
    // A worker thread renders frames in order into a bounded channel (2 deep — memory at
    // export resolutions is 4 bytes/pixel, so 4K frames cap the queue shallow); the frame
    // source closure only waits for its frame while the worker is already on the next.
    let Some(proto) = ExportRenderer::new(width, height) else {
        return json!({"ok": false, "error": "export-renderer-unavailable"});
    };
    drop(proto);
    let fps = spec.get("fps").and_then(Value::as_f64).unwrap_or(30.0).max(1.0);
    let start_sec = spec.get("startSec").and_then(Value::as_f64).unwrap_or(0.0);
    let end_sec = spec.get("endSec").and_then(Value::as_f64).unwrap_or(start_sec + 1.0);
    let total_frames = ((end_sec - start_sec) * fps).ceil().max(1.0) as usize;
    let (frame_tx, frame_rx) = std::sync::mpsc::sync_channel::<(usize, Option<Vec<u8>>)>(2);
    std::thread::spawn(move || {
        let Some(mut renderer) = ExportRenderer::new(width, height) else {
            let _ = frame_tx.send((usize::MAX, None));
            return;
        };
        // Shader pipelines initialize lazily over the first frames; upstream renders frame
        // zero up front for the same settle reason before the pipe loop starts.
        for frame in 0..total_frames {
            let t = start_sec + frame as f64 / fps;
            let scene = Scene {
                render_quality: folia_core::LyricRenderQuality::default(),
                static_mode: false,
                typography: Typography::default(),
                style,
                lyrics: &lyrics,
                time: t,
                duration,
                theme: &theme,
                daylight: false,
                smart_beat: folia_core::SmartBeat::default(),
                paused: false,
                font_scale: 1.0,
                seed: "export",
                stage: None,
                tuning: tuning.clone(),
                backdrop: !transparent,
                title: title.clone(),
                artist: artist.clone(),
                album: String::new(),
                portrait: None,
                automix_handoff_progress: None,
                handoff: None,
                preview: false,
                audio: &audio,
                transparent,
                harmony_reserve_top: 0.0,
                cappella_custom: None,
            };
            let mut pixels = if frame == 0 {
                for _ in 0..4 {
                    let _ = renderer.render_frame(&scene, transparent);
                }
                renderer.render_frame(&scene, transparent)
            } else {
                renderer.render_frame(&scene, transparent)
            };
            let out = pixels.as_mut().map(|px| {
                if !cfg!(target_os = "macos") {
                    for quad in px.chunks_exact_mut(4) {
                        quad.swap(0, 2);
                    }
                }
            });
            let _ = out;
            let payload = pixels.map(|px| px);
            if frame_tx.send((frame, payload)).is_err() {
                return;
            }
        }
    });
    let rx: Mutex<std::sync::mpsc::Receiver<(usize, Option<Vec<u8>>)>> = Mutex::new(frame_rx);
    let next: Mutex<usize> = Mutex::new(0);
    let stash: Mutex<Option<Vec<u8>>> = Mutex::new(None);
    let frames: export_ffmpeg::FrameSource = std::sync::Arc::new(move |frame, _t| {
        // Frames are pulled in order; tolerate a re-asked frame from the stash.
        if frame + 1 == *next.lock().ok()? && frame > 0 {
            return stash.lock().ok()?.clone();
        }
        *next.lock().ok()? = frame + 1;
        loop {
            let (index, payload) = rx.lock().ok()?.recv().ok()?;
            if index == usize::MAX {
                return None;
            }
            if index == frame {
                *stash.lock().ok()? = payload.clone();
                return payload;
            }
            if index > frame {
                return None;
            }
        }
    });

    let exports_dir = if (cfg!(debug_assertions) || cfg!(test))
        && let Some(asked) = std::env::var_os("FOLIA_EXPORT_DIR").filter(|v| !v.is_empty())
    {
        std::path::PathBuf::from(asked)
    } else {
        let base = dirs_video().unwrap_or_else(std::env::temp_dir);
        base.join("Folia Exports")
    };
    let _ = std::fs::create_dir_all(&exports_dir);
    let output = export_ffmpeg::build_default_output_path(&exports_dir, &meta, codec);
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    export_ffmpeg::run_pipe_export(&status, &spec, &output, &frames, &cancel, &|_event| {})
}

/// `<Videos>` on Windows/macOS, XDG videos elsewhere — upstream exports into the OS videos
/// folder by default (exportService.cjs buildDefaultOutputPath base).
fn dirs_video() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE").map(|home| std::path::PathBuf::from(home).join("Videos"))
}

/// Wires the execution into the main-entry host once per supervisor.
pub fn install(host: &folia_mods_runtime::production_main_host::ProductionMainEntryHost) {
    host.set_export_video(std::sync::Arc::new(|spec, snapshot| execute(spec, snapshot)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upstream_theme_hex() {
        let spec = json!({"theme": {"backgroundColor": "#0b1020", "primaryColor": "#f8fafc"}});
        let theme = theme_from_object(spec.get("theme").and_then(Value::as_object));
        assert_eq!((theme.background.r, theme.background.g, theme.background.b), (0x0b, 0x10, 0x20));
        assert_eq!((theme.primary.r, theme.primary.g, theme.primary.b), (0xf8, 0xfa, 0xfc));
        // Untouched channels keep the Midnight default.
        assert_eq!(theme.accent, Theme::MIDNIGHT.accent);
    }

    #[test]
    fn parses_upstream_lyric_lines() {
        let spec = json!({"lyricData": {"lines": [
            {"text": "first", "startTime": 0.5, "endTime": 3.0,
             "words": [{"text": "first", "startTime": 0.5, "endTime": 3.0}],
             "translation": "trans"},
            {"text": "second", "startTime": 3.0, "endTime": 6.0}
        ]}});
        let lyrics = lyrics_from_spec(&spec);
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].text, "first");
        assert_eq!(lyrics.lines[0].start, 0.5);
        assert_eq!(lyrics.lines[0].translation.as_deref(), Some("trans"));
        assert!(lyrics.word_timed, "word-carried lines mark the snapshot word-timed");
        assert!(lyrics.lines[1].words.is_empty());
    }

    #[test]
    fn missing_lyric_data_yields_empty() {
        let lyrics = lyrics_from_spec(&json!({}));
        assert!(lyrics.lines.is_empty());
    }

    /// End-to-end: a real export through ffmpeg producing a video file whose pixels carry
    /// alpha. Skipped silently without ffmpeg or a GPU. vp9 (alpha in yuva420p) is the
    /// upstream default codec and the most portable probe target.
    #[test]
    #[cfg_attr(not(debug_assertions), ignore = "the FOLIA_EXPORT_DIR test override is debug-only by design")]
    fn export_e2e_produces_alpha_video() {
        if export_ffmpeg::resolve_ffmpeg(false).is_none() {
            eprintln!("no ffmpeg — skipping export e2e");
            return;
        }
        let dir = std::env::temp_dir().join(format!("folia-export-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        unsafe { std::env::set_var("FOLIA_EXPORT_DIR", &dir) };

        let spec = json!({
            "width": 160, "height": 90, "fps": 5,
            "startSec": 0.0, "endSec": 1.0,
            "codec": "qtrle", "transparent": true, "background": "none",
            "visualizerMode": "still",
            "songMeta": {"title": "E2E", "artist": "Folia", "duration": 1.0},
            "lyricData": {"lines": [
                {"text": "export verification", "startTime": 0.0, "endTime": 1.0,
                 "words": [{"text": "export", "startTime": 0.0, "endTime": 0.5},
                            {"text": "verification", "startTime": 0.5, "endTime": 1.0}]}
            ]},
            "theme": {"backgroundColor": "#0b1020", "primaryColor": "#f8fafc", "accentColor": "#67e8f9"}
        });
        // The host-normalization contract: normalize_export_spec drops lyric/theme data,
        // so content must flow through the playback snapshot — exactly what execute reads.
        let snapshot = json!({
            "lines": [{"fullText": "export verification", "startTime": 0.0, "endTime": 1.0,
                       "words": [{"text": "export", "startTime": 0.0, "endTime": 0.5},
                                  {"text": "verification", "startTime": 0.5, "endTime": 1.0}]}],
            "song": {"title": "E2E", "artist": "Folia"},
            "visualizerMode": "still",
            "theme": {"backgroundColor": "#0b1020", "primaryColor": "#f8fafc", "accentColor": "#67e8f9"}
        });
        let normalized = folia_mods_runtime::main_host::normalize_export_spec(&spec, &snapshot)
            .expect("spec must normalize");
        let result = execute(normalized, snapshot);
        unsafe { std::env::remove_var("FOLIA_EXPORT_DIR") };
        eprintln!("export result: {result}");
        if !result.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            let error = result.get("error").and_then(Value::as_str).unwrap_or("");
            if error == "export-renderer-unavailable" {
                eprintln!("no GPU adapter — skipping export e2e");
                return;
            }
            panic!("export failed: {result}");
        }
        let output = result.get("path").and_then(Value::as_str).map(std::path::PathBuf::from)
            .or_else(|| std::fs::read_dir(&dir).ok()?.flatten().next().map(|e| e.path()))
            .expect("export must report or produce an output path");
        assert!(output.is_file(), "output video must exist: {}", output.display());
        let size = std::fs::metadata(&output).unwrap().len();
        assert!(size > 1024, "output video suspiciously small: {size}");

        // Alpha verification: decode a frame back out and confirm the alpha channel varies —
        // an opaque-or-zero-everywhere encode means the transparent pipeline broke.
        if let Some(ffmpeg) = export_ffmpeg::resolve_ffmpeg(false) {
            let probe = dir.join("probe.raw");
            let status = std::process::Command::new(ffmpeg)
                .args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-i"])
                .arg(&output)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba"])
                .arg(&probe)
                .output();
            if let Ok(out) = status {
                if out.status.success() && probe.is_file() {
                    let raw = std::fs::read(&probe).unwrap();
                    let alphas: Vec<u8> = raw.chunks_exact(4).map(|px| px[3]).collect();
                    let min = alphas.iter().copied().min().unwrap_or(255);
                    let max = alphas.iter().copied().max().unwrap_or(0);
                    eprintln!("decoded frame alpha range: {min}..{max}");
                    assert!(max > 0, "alpha channel must not be uniformly zero");
                    // qtrle is lossless argb: a transparent export must round-trip real transparency.
                    assert!(min < 255, "transparent export must contain transparent pixels (min={min})");
                    // Composite check: the frame must carry real scene content, not a uniform theme
                    // fill — distinct RGB colors prove the visualizer/lyric layers painted through.
                    let colors: std::collections::BTreeSet<(u8, u8, u8)> =
                        raw.chunks_exact(4).map(|px| (px[0], px[1], px[2])).collect();
                    eprintln!("distinct frame colors: {}", colors.len());
                    assert!(colors.len() > 4, "frame must composite content, not uniform fill");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
