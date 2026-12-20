//! GPU/CPU cost probe for the direct visualizer core. This is a manual
//! diagnostic (`--ignored`), not a regression gate: it blocks on timestamp
//! readback and prints one JSON object per style for the migration audit.

use folia_core::{AudioFrame, BeatEvent, DrumHits, Line, Lyrics, Theme, Word};
use folia_visualizer::driver::{FrameInput, VisualizerCore};
use folia_visualizer::{Scene, Style, Values};
use rune::wgpu;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
const WARM_FRAMES: usize = 12;
const MEASURE_FRAMES: usize = 24;

fn lyrics() -> Lyrics {
    let mut lines = Vec::new();
    for index in 0..15 {
        let start = index as f64 * 4.0;
        let end = start + 3.7;
        let text = if index % 2 == 0 {
            "the moonlit harbor answers every singing wave tonight"
        } else {
            "花火の声が夜の海へ届いてゆく"
        };
        let count = text.chars().count().max(1) as f64;
        let step = (end - start) / count;
        let words = text
            .chars()
            .enumerate()
            .map(|(word_index, ch)| Word {
                text: ch.to_string(),
                start: start + step * word_index as f64,
                end: start + step * (word_index + 1) as f64,
                syllables: None,
            })
            .collect();
        lines.push(Line { start, end, text: text.to_owned(), words, ..Line::default() });
    }
    Lyrics { lines, word_timed: true, ..Lyrics::default() }
}

fn audio(time: f64) -> AudioFrame {
    let energy = 0.62 + 0.22 * (time * 0.7).sin().abs();
    let mut spectrum = [0u8; 1024];
    for (index, bin) in spectrum.iter_mut().enumerate() {
        let x = index as f64 / 1024.0;
        let envelope = (1.0 - x).max(0.0).powi(2);
        let ripple = 0.72 + 0.28 * (index as f64 * 0.173 + time * 2.1).sin().abs();
        *bin = (255.0 * energy * (0.18 + 0.82 * envelope) * ripple).clamp(0.0, 255.0) as u8;
    }
    AudioFrame {
        power: (255.0 * energy) as f32,
        bass: (235.0 * energy) as f32,
        low_mid: (205.0 * energy) as f32,
        mid: (178.0 * energy) as f32,
        vocal: (218.0 * energy) as f32,
        treble: (165.0 * energy) as f32,
        spectrum,
        has_spectrum: true,
    }
}

fn scene<'a>(
    style: Style,
    lyrics: &'a Lyrics,
    theme: &'a Theme,
    audio: &'a AudioFrame,
    beats: &'a [BeatEvent],
    drums: &'a DrumHits,
    time: f64,
) -> Scene<'a> {
    Scene {
        render_quality: folia_core::LyricRenderQuality::default(),
        static_mode: false,
        typography: folia_visualizer::Typography::default(),
        style,
        lyrics,
        time,
        duration: Some(60.0),
        theme,
        daylight: false,
        smart_beat: folia_core::SmartBeat {
            beats: Some(beats),
            drums: (style == Style::Tempera).then_some(drums),
            tempera_ink_strength: if style == Style::Tempera { 1.0 } else { 0.0 },
            heard: time,
            ..Default::default()
        },
        paused: false,
        font_scale: 1.0,
        seed: "style-perf-probe",
        stage: None,
        tuning: Values::default(),
        backdrop: true,
        title: "夜の歌".into(),
        artist: "Folia Ensemble".into(),
        album: "Perf Probe".into(),
        portrait: None,
        automix_handoff_progress: None,
        handoff: None,
        preview: false,
        audio,
        cappella_custom: None,
        transparent: false,
        harmony_reserve_top: 0.0,
    }
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    view: wgpu::TextureView,
    queries: wgpu::QuerySet,
    query_buffer: wgpu::Buffer,
    readback: wgpu::Buffer,
    period_ns: f64,
}

impl Gpu {
    fn new() -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .ok()?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            eprintln!("style-perf: CPU adapter; skipping");
            return None;
        }
        if !adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            eprintln!("style-perf: timestamp queries unsupported on {}; skipping", adapter.get_info().name);
            return None;
        }
        let mut limits = wgpu::Limits::default();
        limits.max_bind_groups = 2;
        limits.max_non_sampler_bindings = 2048;
        let descriptor = wgpu::DeviceDescriptor {
            label: Some("style-perf-probe"),
            required_features: wgpu::Features::TIMESTAMP_QUERY,
            required_limits: limits,
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        };
        let (device, queue) = match pollster::block_on(adapter.request_device(&descriptor)) {
            Ok(pair) => pair,
            Err(error) => {
                eprintln!("style-perf: device request failed: {error}");
                return None;
            }
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("style-perf-target"),
            size: wgpu::Extent3d { width: WIDTH, height: HEIGHT, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("style-perf-queries"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let query_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("style-perf-query-resolve"),
            size: 16,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("style-perf-query-readback"),
            size: 16,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let period_ns = queue.get_timestamp_period() as f64;
        Some(Self { device, queue, view, queries, query_buffer, readback, period_ns })
    }

    fn stamp(&self, encoder: &mut wgpu::CommandEncoder, beginning: Option<u32>, end: Option<u32>) {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("style-perf-stamp"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                query_set: &self.queries,
                beginning_of_pass_write_index: beginning,
                end_of_pass_write_index: end,
            }),
            occlusion_query_set: None,
        });
    }

    fn render_timed(&self, core: &mut VisualizerCore, input: &FrameInput<'_>) -> (f64, f64) {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("style-perf-frame") });
        self.stamp(&mut encoder, Some(0), None);
        let cpu_start = std::time::Instant::now();
        core.render_in(&self.device, &self.queue, &mut encoder, &self.view, FORMAT, input);
        let cpu_ms = cpu_start.elapsed().as_secs_f64() * 1000.0;
        self.stamp(&mut encoder, None, Some(1));
        encoder.resolve_query_set(&self.queries, 0..2, &self.query_buffer, 0);
        encoder.copy_buffer_to_buffer(&self.query_buffer, 0, &self.readback, 0, 16);
        self.queue.submit([encoder.finish()]);
        let slice = self.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| drop(tx.send(result)));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("timestamp device poll");
        rx.recv().expect("timestamp map response").expect("timestamp map");
        let data = slice.get_mapped_range().expect("timestamp mapped data");
        let start = u64::from_le_bytes(data[0..8].try_into().expect("timestamp start"));
        let end = u64::from_le_bytes(data[8..16].try_into().expect("timestamp end"));
        drop(data);
        self.readback.unmap();
        ((end.saturating_sub(start) as f64 * self.period_ns) / 1_000_000.0, cpu_ms)
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[index]
}

#[test]
#[ignore = "manual release-diagnostic probe; blocks on GPU timestamp readback"]
fn visualizer_style_gpu_cost_probe() {
    let Some(gpu) = Gpu::new() else { return };
    let lyrics = lyrics();
    let theme = Theme::MIDNIGHT;
    let beats: Vec<BeatEvent> = (0..=120)
        .map(|index| BeatEvent {
            time: index as f64 * 0.5,
            downbeat: index % 4 == 0,
            impact: Some(if index % 4 == 0 { 1.0 } else { 0.55 }),
            rhythmic: Some(true),
            ..BeatEvent::default()
        })
        .collect();
    let drums = DrumHits {
        times: (0..30).map(|index| 1.55 + index as f64 * 2.0).collect(),
        strengths: (0..30).map(|index| if index % 2 == 0 { 0.95 } else { 0.82 }).collect(),
        kinds: (0..30).map(|index| index % 2).collect(),
        ..DrumHits::default()
    };
    let filter = std::env::var("FOLIA_STYLE_PERF").unwrap_or_default();
    let mut output = String::new();
    for style in Style::ALL {
        if !filter.is_empty() && !filter.split(',').any(|name| name.trim() == style.id()) {
            continue;
        }
        let mut core = VisualizerCore::new();
        let mut gpu_ms = Vec::new();
        let mut cpu_ms = Vec::new();
        let mut wall_ms = Vec::new();
        for frame in 0..(WARM_FRAMES + MEASURE_FRAMES) {
            let time = 12.0 + frame as f64 / 60.0;
            let audio = audio(time);
            let scene = scene(style, &lyrics, &theme, &audio, &beats, &drums, time);
            let input = FrameInput {
                scene,
                bounds: folia_visualizer::vcore::core::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: WIDTH as f32,
                    height: HEIGHT as f32,
                },
                scale_factor: 1.0,
                cursor: folia_visualizer::vcore::core::mouse::Cursor::Unavailable,
                capture: std::env::var_os("FOLIA_PROBE_NO_CAPTURE").is_none(),
            };
            let wall_start = std::time::Instant::now();
            let (gpu_frame, cpu_frame) = gpu.render_timed(&mut core, &input);
            let wall_frame = wall_start.elapsed().as_secs_f64() * 1000.0;
            if frame == 0 {
                // Shader pipelines build through the shared asynchronous
                // worker. Production has seconds of settle time; without the
                // same wait this probe would time placeholder empty frames.
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
                while folia_render::gpu_builds().0 > 0 {
                    assert!(std::time::Instant::now() < deadline, "GPU pipeline build timed out");
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            if frame >= WARM_FRAMES {
                gpu_ms.push(gpu_frame);
                cpu_ms.push(cpu_frame);
                wall_ms.push(wall_frame);
            }
        }
        gpu_ms.sort_by(f64::total_cmp);
        cpu_ms.sort_by(f64::total_cmp);
        wall_ms.sort_by(f64::total_cmp);
        let mean_gpu = gpu_ms.iter().sum::<f64>() / gpu_ms.len().max(1) as f64;
        let mean_cpu = cpu_ms.iter().sum::<f64>() / cpu_ms.len().max(1) as f64;
        let mean_wall = wall_ms.iter().sum::<f64>() / wall_ms.len().max(1) as f64;
        let line = format!(
            "{{\"style\":\"{}\",\"gpu_mean_ms\":{mean_gpu:.3},\"gpu_p50_ms\":{:.3},\"gpu_p95_ms\":{:.3},\"cpu_encode_mean_ms\":{mean_cpu:.3},\"cpu_encode_p50_ms\":{:.3},\"cpu_encode_p95_ms\":{:.3},\"wall_mean_ms\":{mean_wall:.3},\"wall_p50_ms\":{:.3},\"wall_p95_ms\":{:.3}}}",
            style.id(),
            percentile(&gpu_ms, 0.5),
            percentile(&gpu_ms, 0.95),
            percentile(&cpu_ms, 0.5),
            percentile(&cpu_ms, 0.95),
            percentile(&wall_ms, 0.5),
            percentile(&wall_ms, 0.95),
        );
        println!("style-perf {line}");
        output.push_str(&line);
        output.push('\n');
    }
    if let Ok(path) = std::env::var("FOLIA_STYLE_PERF_OUT") {
        std::fs::write(path, &output).expect("write style perf output");
    }
}
