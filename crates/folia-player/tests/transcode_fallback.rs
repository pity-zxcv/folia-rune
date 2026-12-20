// End-to-end transcode fallback verification against real ffmpeg output: a WMA file
// (outside symphonia's codec set) transcodes through the cache contract into a flac that
// symphonia itself can probe. Skipped silently when no ffmpeg is installed.

use std::path::PathBuf;
use std::process::Command;

fn ffmpeg() -> Option<PathBuf> {
    folia_player::transcode::resolve_ffmpeg()
}

fn make_wma(dir: &std::path::Path, ffmpeg: &std::path::Path) -> Option<PathBuf> {
    let target = dir.join("tone.wma");
    let ok = Command::new(ffmpeg)
        .args([
            "-hide_banner", "-nostdin", "-v", "error", "-y",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=2",
            "-c:a", "wmav2",
        ])
        .arg(&target)
        .output()
        .ok()?;
    if ok.status.success() && target.is_file() { Some(target) } else { None }
}

fn symphonia_can_probe(path: &std::path::Path) -> bool {
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::io::MediaSourceStream;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    symphonia::default::get_probe()
        .probe(&hint, mss, Default::default(), Default::default())
        .is_ok()
}

#[test]
fn wma_falls_back_to_flac_symphonia_can_read() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("no ffmpeg on PATH — skipping end-to-end transcode verification");
        return;
    };
    let root = std::env::temp_dir().join(format!("folia-transcode-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let Some(wma) = make_wma(&root, &ffmpeg) else {
        eprintln!("ffmpeg could not produce the wma fixture — skipping");
        return;
    };

    // Ground truth: symphonia really cannot open the fixture itself.
    assert!(!symphonia_can_probe(&wma), "fixture must be outside symphonia's codec set");

    let config = folia_player::transcode::TranscodeConfig {
        enabled: true,
        cache_dir: root.join("transcode-cache"),
    };
    let flac = folia_player::transcode::transcode_to_cache(&config, &ffmpeg, &wma).expect("transcode must succeed");
    assert!(flac.is_file());
    assert!(flac.metadata().unwrap().len() >= 128);
    assert!(symphonia_can_probe(&flac), "published flac must probe under symphonia");

    // Cache hit: a second run returns the same path without re-encoding.
    let again = folia_player::transcode::transcode_to_cache(&config, &ffmpeg, &wma).unwrap();
    assert_eq!(flac, again);

    let _ = std::fs::remove_dir_all(&root);
}
