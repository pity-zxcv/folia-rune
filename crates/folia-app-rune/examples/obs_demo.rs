//! Real-rendering harness for the OBS browser-source overlay.
//!
//! Starts the same host/server/config/media path the integration tests exercise, then keeps a
//! deterministic lyric clock moving so a browser can open the printed URL exactly like OBS.

use std::time::{Duration, Instant};

use folia_app_rune::settings::AppSettings;
use folia_app_rune::state::AppState;
use folia_shell_rune::shared::ShellShared;

fn main() {
    let seconds = std::env::args().nth(1).and_then(|value| value.parse::<u64>().ok()).unwrap_or(120);
    let root = std::env::temp_dir().join(format!("folia-obs-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mut state = AppState::with_settings(ShellShared::new(), AppSettings::in_memory());
    state.cache_dir = Some(root.clone());
    state.settings.obs.browser_source_port = 32123;
    state.set_obs_browser_source(true);
    let Some(server) = state.obs_host.server() else {
        eprintln!("OBS server did not start: {:?}", state.obs_host.last_error);
        std::process::exit(1);
    };
    let status = server.status();
    let url = status.url.clone().expect("enabled server publishes its browser-source URL");
    println!("OBS overlay URL: {url}");
    println!("running for {seconds}s");

    let mut line = folia_core::Line {
        start: 0.0,
        end: 5.0,
        text: "hello OBS overlay".into(),
        translation: Some("OBS オーバーレイ".into()),
        ..folia_core::Line::default()
    };
    line.words = vec![
        folia_core::Word { text: "hello".into(), start: 0.0, end: 1.6, syllables: None },
        folia_core::Word { text: "OBS".into(), start: 1.7, end: 3.0, syllables: None },
        folia_core::Word { text: "overlay".into(), start: 3.1, end: 5.0, syllables: None },
    ];
    let next = folia_core::Line {
        start: 5.2,
        end: 10.0,
        text: "renderer verification".into(),
        translation: Some("描画検証".into()),
        ..folia_core::Line::default()
    };
    state.playback.set_track(Some(folia_core::Track {
        id: 42,
        title: "OBS fixture song".into(),
        artist: Some("Folia".into()),
        album: Some("Browser Source".into()),
        duration: 120.0,
        ..folia_core::Track::default()
    }));
    state.playback.set_lyrics(Some(folia_core::Lyrics {
        lines: vec![line, next],
        title: Some("OBS fixture song".into()),
        artist: Some("Folia".into()),
        word_timed: true,
    }));
    state.apply_settings_to_config();
    state.pump_obs_browser_source_config();

    let started = Instant::now();
    while started.elapsed().as_secs() < seconds {
        let position = started.elapsed().as_secs_f64();
        state.playback.apply_status(folia_player::Status {
            state: folia_player::PlayerState::Playing,
            position,
            duration: seconds as f64,
        });
        let phase = position * 2.0;
        let mut audio = folia_core::AudioFrame::SILENT;
        audio.power = (32.0 + 24.0 * phase.sin().abs()) as f32;
        audio.bass = (20.0 + 30.0 * (phase * 0.7).sin().abs()) as f32;
        audio.low_mid = (15.0 + 20.0 * (phase * 0.9).sin().abs()) as f32;
        audio.mid = (20.0 + 20.0 * (phase * 1.1).sin().abs()) as f32;
        audio.vocal = (25.0 + 25.0 * (phase * 1.3).sin().abs()) as f32;
        audio.treble = (10.0 + 25.0 * (phase * 1.7).sin().abs()) as f32;
        for (index, bin) in audio.spectrum.iter_mut().enumerate() {
            *bin = ((phase + index as f64 * 0.13).sin().abs() * 180.0) as u8;
        }
        audio.has_spectrum = true;
        state.playback.set_audio(audio);
        state.pump_obs_browser_source_config();
        state.pump_obs_browser_source_media();
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&root);
}
