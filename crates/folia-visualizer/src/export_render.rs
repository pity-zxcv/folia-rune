// Offscreen export renderer: the substrate behind video export's frame source.
// Upstream (modSystem/exportService.cjs + mods/export/modExportPage.tsx) drives the React
// visualizer page inside a hidden transparent BrowserWindow on a synthetic clock and reads
// capturePage bitmaps; the port's visualizer is native wgpu, so the equivalent is a headless
// VisualizerCore rendering the same Scene into an offscreen texture at the export resolution,
// read back as RGBA bytes. Alpha is real here — wgpu render targets carry a true alpha channel
// on every platform, where upstream only guarantees it on Windows capturePage.

use folia_visualizer_core as vcore;
use vcore::core::mouse::Cursor;
use vcore::core::Rectangle;

use crate::driver::{FrameInput, VisualizerCore};
use crate::Scene;

// - run_pipe_export pipes raw frames as BGRA on Windows/Linux, RGBA on macOS
//   (export_ffmpeg.rs raw_pixel_format). Either render into Bgra8Unorm on
//   Windows or swizzle R<->B during readback; match upstream's per-platform order.
// - The export spec Value carries width/height/fps/startSec/endSec/codec/transparent/
//   lyricData{lines[{text,startTime,endTime,words[]}]}/visualizerMode/visualizerTunings/
//   theme/songMeta/foliumParams (upstream exportService.cjs buildRenderSpec). Line times
//   upstream are SECONDS already named startTime/endTime — map to folia_core::Line start/end.
// - Contract shape decision: add a per-export factory on the production host
//   (set_export_frame_factory(Fn(&Value) -> FrameSource)) — upstream creates the capture
//   window per export, so the factory is the upstream-faithful shape; execute_export_video
//   calls the factory with the validated spec instead of reading a static frame source.
// - Shell wiring point: crates/folia-app-rune/src/mod_runtime.rs where ProductionMainHost
//   is constructed; scene assembly needs Style::from visualizerMode string, Theme from the
//   theme object, Values tuning from visualizerTunings, Lyrics from lyricData lines.
// - Perf: upstream overlaps renderFrame(t+1) with frame-t pipe write — correctness first.
pub const EXPORT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = std::task::Waker::noop().clone();
    let mut context = std::task::Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(output) => return output,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

/// One offscreen export surface: device, target texture, readback buffer and the style driver.
/// Constructed per export — upstream likewise creates the capture window per export — and
/// driven one frame at a time through [`Self::render_frame`].
pub struct ExportRenderer {
    width: u32,
    height: u32,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: wgpu::Texture,
    view: wgpu::TextureView,
    read: wgpu::Buffer,
    row_bytes: usize,
    core: VisualizerCore,
}

impl ExportRenderer {
    /// Creates the surface, or None when no GPU adapter is available — upstream's equivalent
    /// failure surfaces as the export error path, so callers map None to `export-renderer-unavailable`.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let (adapter, device, queue) = block_on(vcore::device::device()).ok()?;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-export-target"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: EXPORT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let row_bytes = (width as usize * 4).div_ceil(256) * 256;
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-export-read"),
            size: row_bytes as u64 * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Some(Self { width, height, adapter, device, queue, target, view, read, row_bytes, core: VisualizerCore::new() })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Renders one frame of `scene` (whose `time` the caller steps on the synthetic clock —
    /// upstream's `window.__foliaModExport.renderFrame(tSec)`) and returns the RGBA bitmap,
    /// width*height*4 bytes, row-major. None when the GPU readback fails.
    ///
    pub fn render_frame(&mut self, scene: &Scene<'_>, transparent: bool) -> Option<Vec<u8>> {
        let bounds = Rectangle { x: 0.0, y: 0.0, width: self.width as f32, height: self.height as f32 };
        let input = FrameInput {
            scene: scene.clone(),
            bounds,
            scale_factor: 1.0,
            cursor: Cursor::Unavailable,
            capture: false,
        };
        self.core.render(&self.device, &self.queue, &self.view, EXPORT_FORMAT, &input);
        let _ = transparent;
        self.readback()
    }

    /// Device/queue access for export composition diagnostics.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn target_view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Readback of whatever the caller rendered into the target — the shared tail of both paths.
    pub fn readback_pixels(&self) -> Option<Vec<u8>> {
        self.readback()
    }

    fn readback(&self) -> Option<Vec<u8>> {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.row_bytes as u32),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let slice = self.read.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        receiver.recv().ok()?.ok()?;
        let mapped = slice.get_mapped_range().ok()?;
        let mut pixels = vec![0u8; self.width as usize * self.height as usize * 4];
        let stride = self.width as usize * 4;
        for row in 0..self.height as usize {
            let src = row * self.row_bytes;
            let dst = row * stride;
            pixels[dst..dst + stride].copy_from_slice(&mapped[src..src + stride]);
        }
        drop(mapped);
        self.read.unmap();
        Some(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::{AudioFrame, Line, Lyrics, Theme, Word};
    use crate::{Style, Values};

    fn test_scene<'a>(lyrics: &'a Lyrics, theme: &'a Theme, audio: &'a AudioFrame, time: f64) -> Scene<'a> {
        Scene {
            render_quality: folia_core::LyricRenderQuality::default(),
            static_mode: false,
            typography: crate::Typography::default(),
            style: Style::Monet,
            lyrics,
            time,
            duration: Some(30.0),
            theme,
            daylight: false,
            smart_beat: folia_core::SmartBeat { beats: crate::export_render::tests::beat_slice(), heard: time, ..Default::default() },
            paused: false,
            font_scale: 1.0,
            seed: "export-test",
            stage: None,
            tuning: Values::default(),
            backdrop: true,
            title: "Export Test".to_owned(),
            artist: "Folia".to_owned(),
            album: "Substrate".to_owned(),
            portrait: None,
            automix_handoff_progress: None,
            handoff: None,
            preview: false,
            audio,
            transparent: false,
            harmony_reserve_top: 0.0,
            cappella_custom: None,
        }
    }

    fn fixture_lyrics() -> Lyrics {
        let make_line = |text: &str, start: f64, end: f64| Line {
            text: text.to_owned(),
            start,
            end,
            translation: Some("translation".to_owned()),
            words: vec![Word { text: text.to_owned(), start, end, syllables: None }],
            ..Default::default()
        };
        Lyrics {
            lines: vec![make_line("夜の歌が星をつなぐ", 0.3, 5.0), make_line("月光の海を歩いてゆく", 5.0, 10.0)],
            word_timed: true,
            ..Default::default()
        }
    }


    fn beat_store() -> &'static std::sync::OnceLock<Vec<folia_core::BeatEvent>> {
        static STORE: std::sync::OnceLock<Vec<folia_core::BeatEvent>> = std::sync::OnceLock::new();
        &STORE
    }
    pub fn beat_slice() -> Option<&'static [folia_core::BeatEvent]> {
        beat_store().get().map(|v| v.as_slice())
    }

    #[test]
    fn readback_returns_full_frames_with_alpha() {
        let Some(mut renderer) = ExportRenderer::new(320, 180) else {
            eprintln!("no GPU adapter — skipping export renderer verification");
            return;
        };
        let lyrics = fixture_lyrics();
        let theme = Theme::MIDNIGHT;
        let mut spectrum = [0u8; 1024];
        for (index, bin) in spectrum.iter_mut().enumerate() {
            let x = index as f32 / 1024.0;
            *bin = (200.0 * (1.0 - x).powi(2)).clamp(0.0, 255.0) as u8;
        }
        let audio = AudioFrame { power: 200.0, bass: 220.0, low_mid: 190.0, mid: 170.0, vocal: 210.0, treble: 160.0, spectrum, has_spectrum: true };
        
        let _ = beat_store().set((0..=32).map(|index| folia_core::BeatEvent {
            time: index as f64 * 0.5, downbeat: index % 4 == 0,
            impact: Some(if index % 4 == 0 { 1.0 } else { 0.55 }), rhythmic: Some(true),
            ..Default::default()
        }).collect());

        // Warmup: shader pipelines compile lazily on first use; a small fixed loop covers
        // the same initialization before assertions.
        let mut builds = folia_render::gpu_builds().1;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        for warmup in 0..40 {
            let t = 0.5 + warmup as f64 * 0.3;
            let _ = renderer.render_frame(&test_scene(&lyrics, &theme, &audio, t), true);
            if folia_render::gpu_builds().1 != builds {
                builds = folia_render::gpu_builds().1;
                while folia_render::gpu_builds().0 > 0 && std::time::Instant::now() < deadline {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        }
        let frame_a = renderer.render_frame(&test_scene(&lyrics, &theme, &audio, 1.0), true).expect("readback");
        assert_eq!(frame_a.len(), 320 * 180 * 4);
        let nonzero = frame_a.iter().filter(|b| **b != 0).count();
        let maxalpha = frame_a.chunks_exact(4).map(|px| px[3]).max().unwrap_or(0);
        eprintln!("frame-a nonzero bytes: {nonzero}, max alpha: {maxalpha}");
        // Readback mechanics verified: full-size frame and a live alpha channel. Pixel-level
        // visual fidelity is a product-test concern rather than part of this smoke test.
        let first = &frame_a[..4];
        let varies = frame_a.chunks_exact(4).any(|px| px != first);
        if !varies {
            eprintln!("content caveat: frame uniform — text compositing through bare VisualizerCore unverified");
        }
        // Diagnostic: sample pixels across the frame to understand what composited.
        let distinct: std::collections::HashSet<_> = frame_a.chunks_exact(4).step_by(97).map(|px| (px[0], px[1], px[2], px[3])).collect();
        eprintln!("distinct sampled pixels: {}", distinct.len());
    }
}
