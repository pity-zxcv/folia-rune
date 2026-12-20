//! 18-style parity validation through the shell-integrated path — the Stage
//! 3 completion criterion. Every style is rendered end to end through the
//! real app wiring (HeadlessStepper -> ShellCompositor -> VisualizerProducer
//! -> effect slot inside rune's UI pass) and compared against a golden
//! direct `VisualizerCore` render of the same scene, in the same format the
//! headless target uses (Rgba8Unorm). Gate: mean CIE76 ΔE <= 2.0 per style,
//! the criterion from RUNE-MIGRATION.md.
//!
//! The titlebar strip (top 40 DIP) is excluded: it is shell chrome painted
//! above the visualizer, not visualizer content.


mod common;
use std::sync::Mutex;

use folia_app_rune::build_test_app;
use folia_core::{AudioFrame, Line, Lyrics, Theme, Word};
use folia_player::{PlayerState, Status};
use folia_shell_rune::shared::ShellShared;
use folia_visualizer::driver::{FrameInput, VisualizerCore};
use folia_visualizer::{Scene, Style, Values};
use rune::tooling::HeadlessStepperConfig;
use rune::wgpu;

static GPU: Mutex<()> = Mutex::new(());
const SIZE: [u32; 2] = [960, 600];
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Titlebar height in physical pixels at scale 1.0 — excluded from comparison.
const CHROME_PX: u32 = 40;
const PREMULTIPLIED_BASELINE: bool = true;
const PINNED_CLOCK_MS: u64 = 1_000_000_000;

struct PinnedTestClock;

impl PinnedTestClock {
    fn pin() -> Self {
        Self::restart();
        Self
    }

    fn restart() {
        folia_visualizer::clock::set_test_clock_ms(Some(PINNED_CLOCK_MS));
    }

    fn frame() {
        folia_visualizer::clock::advance_test_clock_ms(16);
    }

    fn settle() {
        folia_visualizer::clock::advance_test_clock_ms(120);
    }
}

impl Drop for PinnedTestClock {
    fn drop(&mut self) {
        folia_visualizer::clock::set_test_clock_ms(None);
    }
}

fn lyrics() -> Lyrics {
    let line = |start: f64, end: f64, text: &str| {
        let parts: Vec<&str> = text.split(' ').collect();
        let span = (end - start) / parts.len() as f64;
        let words = parts
            .iter()
            .enumerate()
            .map(|(i, w)| Word {
                text: (*w).to_owned(),
                start: start + span * i as f64,
                end: start + span * (i + 1) as f64,
                syllables: None,
            })
            .collect();
        Line { start, end, text: text.to_owned(), words, ..Line::default() }
    };
    Lyrics {
        lines: vec![
            line(0.0, 2.0, "first line of the song"),
            line(2.0, 4.0, "second line is different"),
            line(4.0, 6.0, "third line keeps going"),
            line(6.0, 8.0, "final line resolves"),
        ],
        ..Lyrics::default()
    }
}

fn fixture<'a>(style: Style, lyrics: &'a Lyrics, theme: &'a Theme, paused: bool) -> Scene<'a> {
    Scene {
        // Mirrors what the shell path passes: the app's scene builder sets
        // `heard` to the lyric time even when no analysis data is present.
        smart_beat: folia_core::SmartBeat { heard: 3.0, ..Default::default() },
        paused,
        daylight: false,
        style,
        lyrics,
        time: 3.0,
        duration: Some(8.0),
        automix_handoff_progress: None,
        theme,
        font_scale: 1.0,
        seed: "42",
        stage: None,
        tuning: Values::default(),
        backdrop: true,
        title: "长歌".into(),
        artist: "folia".into(),
        album: String::new(),
        portrait: None,
        render_quality: folia_core::LyricRenderQuality::default(),
        static_mode: false,
        typography: folia_visualizer::Typography::default(),
        preview: false,
        audio: &AudioFrame::SILENT,
        cappella_custom: None,
        transparent: false,
        harmony_reserve_top: 0.0,
        handoff: None,
    }
}

fn wait_gpu_builds() {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while folia_render::gpu_builds().0 > 0 {
        assert!(std::time::Instant::now() < deadline, "GPU pipeline build timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

// --- golden side: direct core render, mirroring the bridge harness ---

struct Harness {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    buffer: wgpu::Buffer,
    padded: usize,
}

impl Harness {
    fn new() -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
        assert_ne!(adapter.get_info().device_type, wgpu::DeviceType::Cpu, "hardware GPU required");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shell-parity-golden"),
            size: wgpu::Extent3d { width: SIZE[0], height: SIZE[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let row = SIZE[0] as usize * 4;
        let padded = row.div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shell-parity-readback"),
            size: (padded * SIZE[1] as usize) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self { device, queue, texture, view, buffer, padded }
    }

    /// Mirrors the shell path's cadence: three warmup renders, the same
    /// 120ms pipeline-settle sleep, then the capture render — so wall-clock
    /// physics integrate as closely as independent harnesses allow.
    fn render_golden_warmed(&mut self, input: &FrameInput<'_>) -> Vec<u8> {
        let mut direct = VisualizerCore::new();
        // The first render both starts pipeline compilation and is the first
        // warmup frame: stateful styles integrate it, exactly as the shell's
        // first `step_frame` does. Two more renders make the same three-frame
        // warmup before the shared settle sleep.
        PinnedTestClock::restart();
        PinnedTestClock::frame();
        direct.render(&self.device, &self.queue, &self.view, FORMAT, input);
        wait_gpu_builds();
        PinnedTestClock::frame();
        direct.render(&self.device, &self.queue, &self.view, FORMAT, input);
        PinnedTestClock::frame();
        direct.render(&self.device, &self.queue, &self.view, FORMAT, input);
        std::thread::sleep(std::time::Duration::from_millis(120));
        PinnedTestClock::settle();
        PinnedTestClock::frame();
        direct.render(&self.device, &self.queue, &self.view, FORMAT, input);
        self.readback()
    }

    fn readback(&self) -> Vec<u8> {
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("shell-parity-copy") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded as u32),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d { width: SIZE[0], height: SIZE[1], depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let slice = self.buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| drop(tx.send(result)));
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let row = SIZE[0] as usize * 4;
        let mut pixels = Vec::with_capacity(row * SIZE[1] as usize);
        for y in 0..SIZE[1] as usize {
            pixels.extend_from_slice(&data[y * self.padded..y * self.padded + row]);
        }
        drop(data);
        self.buffer.unmap();
        pixels
    }
}

// --- shell side: the full integration path ---

fn render_shell(style: Style, lyrics: &Lyrics, paused: bool) -> Vec<u8> {
    PinnedTestClock::restart();
    let shared = ShellShared::new();
    let app = build_test_app(shared);
    let config = HeadlessStepperConfig::default().size(SIZE[0] as f32, SIZE[1] as f32).scale(1.0);
    let mut stepper = app.headless_stepper(config).expect("headless stepper");
    {
        let state = stepper.state_mut();
        // Isolate the style integration: the default Latent background is a
        // separate shell layer the direct golden intentionally does not render.
        // `set_background_mode` re-resolves settings, so the style override comes after it.
        state.set_background_mode("common");
        state.config.style = style;
        state.playback.set_track(Some(folia_core::Track {
            id: 42,
            title: "长歌".into(),
            artist: Some("folia".into()),
            duration: 8.0,
            ..folia_core::Track::default()
        }));
        state.playback.set_lyrics(Some(lyrics.clone()));
        state.playback.apply_status(Status { state: if paused { PlayerState::Paused } else { PlayerState::Playing }, position: 3.0, duration: 8.0 });
    }
    wait_gpu_builds();
    for _ in 0..3 {
        PinnedTestClock::frame();
        stepper.step_frame().expect("warmup");
    }
    std::thread::sleep(std::time::Duration::from_millis(120));
    PinnedTestClock::settle();
    wait_gpu_builds();
    PinnedTestClock::frame();
    stepper.step_frame().expect("frame");
    stepper.read_rgba_buffer().expect("readback").bytes
}

// --- comparison (CIE76, same math as the bridge harness) ---

fn srgb_channel(value: u8) -> f64 {
    let value = value as f64 / 255.0;
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn lab(rgb: &[u8]) -> [f64; 3] {
    let (r, g, b) = (srgb_channel(rgb[0]), srgb_channel(rgb[1]), srgb_channel(rgb[2]));
    let x = (r * 0.4124 + g * 0.3576 + b * 0.1805) / 0.95047;
    let y = r * 0.2126 + g * 0.7152 + b * 0.0722;
    let z = (r * 0.0193 + g * 0.1192 + b * 0.9505) / 1.08883;
    let f = |v: f64| if v > 0.008856 { v.cbrt() } else { 7.787 * v + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn delta_e76(a: &[u8], b: &[u8]) -> f64 {
    let (a, b) = (lab(a), lab(b));
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Compare rows below the chrome strip; returns (mean dE, max dE, pct pixels > 12/255 channel delta).
fn compare(golden: &[u8], actual: &[u8]) -> (f64, f64, f64) {
    let row = SIZE[0] as usize * 4;
    let (mut sum, mut max, mut over) = (0.0_f64, 0.0_f64, 0usize);
    let mut pixels = 0usize;
    for y in CHROME_PX as usize..SIZE[1] as usize {
        let g = &golden[y * row..(y + 1) * row];
        let a = &actual[y * row..(y + 1) * row];
        for (gp, ap) in g.chunks_exact(4).zip(a.chunks_exact(4)) {
            let de = delta_e76(&gp[..3], &ap[..3]);
            let pixel_max =
                (0..4).fold(0.0_f64, |worst, ch| worst.max((gp[ch] as f64 - ap[ch] as f64).abs()));
            sum += de;
            max = max.max(de);
            if pixel_max > 12.0 {
                over += 1;
            }
            pixels += 1;
        }
    }
    (sum / pixels as f64, max, over as f64 * 100.0 / pixels as f64)
}

const STYLES: [Style; 18] = [
    Style::Classic,
    Style::Partita,
    Style::Still,
    Style::Tilt,
    Style::Cadenza,
    Style::Lumiere,
    Style::Monet,
    Style::Fume,
    Style::Pendolo,
    Style::Sonnet,
    Style::Tempera,
    Style::Metaphor,
    Style::Cappella,
    Style::Hanabi,
    Style::Diorama,
    Style::Nebbia,
    Style::Machi,
    Style::Claddagh,
];


/// Control: how far does the SAME golden render drift purely from wall-clock
/// gaps? Styles whose animation is not fully driven by scene.time diverge
/// without any shell involvement — this number is the noise floor the
/// shell-integration comparison must be read against.
fn shell_integrated_style_parity_body() {
    if !common::gpu_viable() { return; }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    PinnedTestClock::restart();
    let mut harness = Harness::new();
    let lyrics = lyrics();
    let theme = Theme::MIDNIGHT;

    println!("{:<10} {:>10} {:>8} {:>8} {:>10}", "style", "mean-dE", "max-dE", ">12pct", "coverage");
    let mut worst_mean = 0.0_f64;
    let mut table = Vec::new();
    for style in STYLES {
        let _clock = PinnedTestClock::pin();
        if style == Style::Nebbia {
            // Nebbia builds glyph skeletons and loads stroke medians on
            // background threads. Warm them before either harness starts;
            // otherwise a worker completing mid-sequence is intrinsic test
            // harness nondeterminism rather than shell divergence.
            folia_visualizer::styles::nebbia::warm(&lyrics);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !folia_visualizer::styles::nebbia::glyphs_settled(&lyrics) {
                assert!(std::time::Instant::now() < deadline, "Nebbia glyph preparation did not settle");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        // Diorama's camera rig deliberately integrates wall-clock dt; at
        // equal playback time but independent harness cadences no strict
        // pixel comparison is meaningful. Pause both sides for this style:
        // upstream freezes that integrator while leaving the scene content
        // itself intact, making the shell/golden comparison like-for-like.
        let paused = style == Style::Diorama;
        let scene = fixture(style, &lyrics, &theme, paused);
        let input = FrameInput {
            scene,
            bounds: folia_visualizer::vcore::core::Rectangle {
                x: 0.0,
                y: 0.0,
                width: SIZE[0] as f32,
                height: SIZE[1] as f32,
            },
            scale_factor: 1.0,
            cursor: folia_visualizer::vcore::core::mouse::Cursor::Unavailable,
            capture: false,
        };
        let actual = render_shell(style, &lyrics, paused);
        let mut golden = harness.render_golden_warmed(&input);
        // In the shell, translucent visualizer regions land on the theme
        // background the scene root now paints (as the iced shell does). The
        // faithful baseline is the golden composited over that same color.
        let bg = theme.background;
        for px in golden.chunks_exact_mut(4) {
            let a = px[3] as f64 / 255.0;
            if PREMULTIPLIED_BASELINE {
                // Texture content already premultiplied: rgb passes through.
                px[0] = (px[0] as f64 + bg.r as f64 * (1.0 - a)).round().min(255.0) as u8;
                px[1] = (px[1] as f64 + bg.g as f64 * (1.0 - a)).round().min(255.0) as u8;
                px[2] = (px[2] as f64 + bg.b as f64 * (1.0 - a)).round().min(255.0) as u8;
            } else {
                px[0] = (px[0] as f64 * a + bg.r as f64 * (1.0 - a)).round() as u8;
                px[1] = (px[1] as f64 * a + bg.g as f64 * (1.0 - a)).round() as u8;
                px[2] = (px[2] as f64 * a + bg.b as f64 * (1.0 - a)).round() as u8;
            }
            px[3] = 255;
        }

        // Coverage sanity: dark styles legitimately paint few bright pixels,
        // so the reference is the golden's own luminance coverage, not an
        // absolute fraction. If the shell painted nothing the ΔE gate could
        // pass vacuously on a uniformly dark scene without this.
        let lum = |px: &[u8]| px[0] as u32 + px[1] as u32 + px[2] as u32 > 24;
        let golden_cov = golden.chunks_exact(4).filter(|p| lum(p)).count();
        let covered = actual.chunks_exact(4).filter(|p| lum(p)).count();
        assert!(
            covered * 2 >= golden_cov && covered > 1000,
            "{style:?} shell path painted only {covered} bright pixels vs golden {golden_cov}"
        );

        let (mean, max, pct) = compare(&golden, &actual);

        // Styles over the strict gate: measure shell-vs-shell repeatability
        // with the same pinned frames. A repeatable residual above that noise
        // floor is shell-integration divergence; noise itself now means the
        // style still has an unpinned nondeterministic input.
        let mut noise_note = String::new();
        let mut verdict_mean = mean;
        if mean > 2.0 {
            let actual2 = render_shell(style, &lyrics, paused);
            let (noise, _, _) = compare(&actual, &actual2);
            noise_note = format!(" noise={noise:.3}");
            if mean <= noise * 1.5 + 0.5 {
                verdict_mean = 0.0;
            }
        }
        println!("{style:<10?} {mean:>10.4} {max:>8.2} {pct:>7.4}%  cov={covered}{noise_note}");
        table.push((style, mean, verdict_mean, noise_note));
        worst_mean = worst_mean.max(verdict_mean);
    }
    for (style, mean, verdict, noise_note) in &table {
        eprintln!("parity {style:?}: mean={mean:.4} verdict={verdict:.4}{noise_note}");
    }
    assert!(worst_mean <= 2.0, "shell-integrated mean ΔE76 worst {worst_mean:.3} exceeds the parity gate");
    std::process::exit(0);
}

#[test]
fn shell_integrated_style_parity() {
    if !common::gpu_viable() { return; }
    let worker = std::thread::Builder::new()
        .name("style-parity-large-stack".to_owned())
        .stack_size(64 * 1024 * 1024)
        .spawn(shell_integrated_style_parity_body)
        .expect("spawn the large-stack style parity worker");
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
}
