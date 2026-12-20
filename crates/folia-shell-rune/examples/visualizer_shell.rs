//! Production wiring of the visualizer bridge into the rune shell, as a
//! compile-level reference for the app crate that Stage 3 of the migration
//! will port. This example is never run in automation (it opens a window);
//! it exists so the wiring — `VisualizerState` on app state, the
//! `MARK_VISUALIZER` effect slot, `ShellCompositor` with
//! `VisualizerProducer::shell(std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default()))`, shell window configuration and services —
//! is type-checked continuously.
//!
//! Constraints honored here, per the bridge contract
//! (`crates/folia-visualizer-rune/REPORT.md`):
//! - exactly one `el().effect(MARK_VISUALIZER)` slot, rectangular, in the
//!   root frame pass (never inside `in_layer` content);
//! - the scene borrows from app state through `visualizer_scene` only for
//!   the duration of the call;
//! - GPU resources key off `Frame::device_key` inside the producer, so
//!   device loss and rebuilds need no shell-side handling beyond
//!   `release_gpu` delegation, which `ShellCompositor` already performs.

use std::sync::Arc;

use folia_core::{AudioFrame, Lyrics, Theme};
use folia_shell_rune::compositor::ShellCompositor;
use folia_shell_rune::shared::ShellShared;
use folia_shell_rune::window::{self, ShellWindowConfig};
use folia_shell_rune::{ShellWindowState, debug, tray};
use folia_visualizer::{Scene, Style, Values};
use folia_visualizer_rune::{MARK_VISUALIZER, VisualizerProducer, VisualizerState};
use rune::{Cx, El, el};

struct App {
    shared: Arc<ShellShared>,
    visible: bool,
    // Visualizer scene fixtures. A real app owns playback time, artwork and
    // the audio tap; the shape of the state is what matters here.
    lyrics: Lyrics,
    theme: Theme,
    audio: AudioFrame,
    time: f64,
    playing: bool,
}

impl ShellWindowState for App {
    fn shell_shared(&self) -> &Arc<ShellShared> {
        &self.shared
    }
    fn shell_set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }
}

impl VisualizerState for App {
    fn visualizer_scene(&mut self) -> Option<Scene<'_>> {
        Some(Scene {
            smart_beat: Default::default(),
            paused: !self.playing,
            daylight: false,
            style: Style::Classic,
            lyrics: &self.lyrics,
            time: self.time,
            duration: None,
            automix_handoff_progress: None,
            handoff: None,
            theme: &self.theme,
            font_scale: 1.0,
            seed: "folia",
            stage: None,
            tuning: Values::default(),
            backdrop: true,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            portrait: None,
            render_quality: folia_core::LyricRenderQuality::default(),
            static_mode: false,
            typography: folia_visualizer::Typography::default(),
            preview: false,
            audio: &self.audio,
            transparent: false,
            harmony_reserve_top: 0.0,
            cappella_custom: None,
        })
    }

    fn visualizer_animating(&self) -> bool {
        // The shell ANDs this with visibility and Game Mode, so the answer is
        // purely about content: a paused, static frame does not animate.
        self.playing
    }
}

fn view(_s: &App, _cx: &mut Cx<App>) -> El {
    // The visualizer fills the window behind the custom titlebar; both live
    // in the root pass, which the bridge contract requires of the slot. The
    // titlebar is emitted after the slot so it paints above it.
    el().key("root")
        .w_full()
        .h_full()
        .child(el().key("visualizer").effect(MARK_VISUALIZER).absolute(0.0, 0.0).w_full().h_full())
        .child(window::shell_titlebar::<App>("Folia", 40.0, false))
}

// `AppSpec::init` is a plain fn pointer and cannot capture, so the one
// ShellShared instance lives in a static: the compositor, the window
// services and the app state must all see the same atomics.
static SHARED: std::sync::OnceLock<Arc<ShellShared>> = std::sync::OnceLock::new();

fn init() -> App {
    App {
        shared: SHARED.get().expect("shared installed before run").clone(),
        visible: true,
        lyrics: Lyrics::default(),
        theme: Theme::MIDNIGHT,
        audio: AudioFrame::SILENT,
        time: 0.0,
        playing: true,
    }
}

fn main() {
    let shared = ShellShared::new();
    let _ = SHARED.set(shared.clone());
    let spec = rune::AppSpec::new("Folia", (1280.0, 800.0), init, view);

    // The compositor boundary: the shell drives frame services and the
    // occlusion gate; the bridge owns visualizer content on the shared GPU.
    let app = rune::App::new(spec).compositor(ShellCompositor::new(shared.clone(), VisualizerProducer::shell(std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default()))));
    let app = window::configure(app, shared.clone(), &ShellWindowConfig::default());

    // Shell services bridge to the UI thread through `AppHandle::update_if`;
    // the handle exists before `run` consumes the app.
    window::spawn_services(
        shared,
        app.handle(),
        debug::DebugConfig {
            port: debug::env_port(),
            app_name: "Folia".into(),
            commit: env!("CARGO_PKG_VERSION").into(),
            delegate: None,
        },
        Some(tray::TrayConfig {
            id: "folia".into(),
            tooltip: "Folia".into(),
            icon: tray::solid_icon(32, [0x7c, 0x5c, 0xff, 0xff]),
            game_mode_item: true,
            show_hide_item: true,
            quit_item: true,
            extra_items: std::sync::Arc::new(Vec::new),
            on_menu: None,
        }),
    );
    app.run();
}
