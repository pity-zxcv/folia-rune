//! The compositor boundary — the shell's half of the visualizer integration.
//!
//! [`VisualProducer`] is the integration point Stream 2 implements: content
//! that renders on the same `wgpu` device/queue/encoder as rune's UI — no NT
//! handles, no fences, no backpressure plumbing — and lands in the painter
//! order through `El::effect` slots. [`ShellCompositor`] owns everything that
//! is not content: the occlusion `animating()` gate, the frame/present/submit
//! counters, the named-element layout snapshot, and the `/api/debug/shot`
//! readback relay.
//!
//! Resource lifetime contract (from rune's `Compositor` docs): `Frame::device`
//! can change between frames — after `release_gpu`, or when an overlay shows
//! on another GPU. Producers key every GPU resource by `Frame::device_key()`
//! and rebuild when it changes; never compare `wgpu::Device`s for this.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use rune::compose::{Compositor, Frame};
use rune::render::EffectSite;
use rune::wgpu;

use crate::shared::{ShellShared, lock};

/// Visual content drawn into the shell frame. Implemented by the visualizer
/// compositor (Stream 2); the shell drives it once per frame on the UI
/// thread.
///
/// Lifetimes on `draw_effect` mirror rune's `EffectHook`
/// (`dyn FnMut(&mut wgpu::RenderPass<'_>, &EffectSite<'_>)`): the pass and the
/// site borrow the frame, so implementations must not outlive the call.
pub trait VisualProducer<S: 'static>: Send + 'static {
    /// Whether the content is time-dependent right now. The shell ANDs this
    /// with visibility (and inverts it in Game Mode), so a producer never
    /// needs to know about occlusion.
    fn animating(&self) -> bool {
        false
    }

    /// The GPU is going away: drop every resource made on it. The next frame
    /// arrives with a new `device_key`.
    fn release_gpu(&mut self) {}

    /// Runs at the start of every compositor frame, before rune's UI pass is
    /// prepared. This is where offscreen passes encode into `frame.encoder`,
    /// uniforms update, and `frame.rt`'s instances/marks locate the effect
    /// slots (`KIND_EFFECT` in `instance.params[1]`, tagged in `frame.rt.marks`)
    /// whose rects the content targets.
    fn prepare(&mut self, frame: &mut Frame<'_, S>, shared: &Arc<ShellShared>);

    /// Effect-slot hook invoked in painter order from within the UI pass.
    /// Draw the content for `site.mark` into `pass` (scissored to
    /// `site.scissor` — the slot's rect in device pixels). `device` is the
    /// frame's, for lazily building per-format pipelines.
    fn draw_effect(&mut self, pass: &mut wgpu::RenderPass<'_>, site: &EffectSite<'_>, device: &wgpu::Device);
}

/// A producer that draws nothing: the shell composited without content, e.g.
/// before the visualizer lands or in headless harness apps.
/// Bisect instrumentation: wraps a producer and forces `animating()` false when
/// `FOLIA_PRODUCER_OFF` contains its name — one build, combinational producer
/// bisect for idle-loop hunts. Inert in production (unset env).
pub struct AnimGate<P> {
    pub inner: P,
    pub name: &'static str,
}

impl<S: 'static, P: VisualProducer<S>> VisualProducer<S> for AnimGate<P> {
    fn animating(&self) -> bool {
        if std::env::var("FOLIA_PRODUCER_OFF").unwrap_or_default().contains(self.name) {
            return false;
        }
        self.inner.animating()
    }

    fn release_gpu(&mut self) { self.inner.release_gpu(); }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, shared: &Arc<ShellShared>) {
        self.inner.prepare(frame, shared);
    }

    fn draw_effect(&mut self, pass: &mut wgpu::RenderPass<'_>, site: &EffectSite<'_>, device: &wgpu::Device) {
        self.inner.draw_effect(pass, site, device);
    }
}

pub struct NullProducer;

impl<S: 'static> VisualProducer<S> for NullProducer {
    fn prepare(&mut self, _frame: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {}
    fn draw_effect(&mut self, _pass: &mut wgpu::RenderPass<'_>, _site: &EffectSite<'_>, _device: &wgpu::Device) {}
}

/// The shell compositor: drives the producer, then draws rune's UI with the
/// producer hooked into its effect slots.
pub struct ShellCompositor<S: 'static, P: VisualProducer<S>> {
    shared: Arc<ShellShared>,
    producer: P,
    submits: u64,
    _state: std::marker::PhantomData<S>,
}

impl<S: 'static, P: VisualProducer<S>> ShellCompositor<S, P> {
    pub fn new(shared: Arc<ShellShared>, producer: P) -> Self {
        Self { shared, producer, submits: 0, _state: std::marker::PhantomData }
    }

    pub fn producer(&self) -> &P {
        &self.producer
    }

    pub fn producer_mut(&mut self) -> &mut P {
        &mut self.producer
    }

    fn presents(&self) -> u64 {
        self.shared.window.get().map(|w| w.surface_stats().totals.presents).unwrap_or(0)
    }

    /// Snapshot the named-element layout for `/api/debug/layout`.
    fn snapshot_layout(&self, f: &mut Frame<'_, S>) {
        let mut layout = lock(&self.shared.layout);
        layout.elements.clear();
        for e in f.rt.elements() {
            let Some(key) = e.key else { continue };
            layout
                .elements
                .insert(key, serde_json::json!({"x": e.rect[0], "y": e.rect[1], "w": e.rect[2], "h": e.rect[3]}));
        }
        if let Some(scale) = self.shared.window.get().and_then(|w| w.scale()) {
            layout.scale = scale as f32;
            *lock(&self.shared.window_scale) = scale as f32;
        }
        layout.width = f.size.0 as f32 / layout.scale.max(0.001);
        layout.height = f.size.1 as f32 / layout.scale.max(0.001);
    }
}

impl<S: Send + 'static, P: VisualProducer<S>> Compositor<S> for ShellCompositor<S, P> {
    /// `visible` gates this so a covered window presents exactly nothing;
    /// `occlusion::spawn`'s watcher supplies the covered -> uncovered kick the
    /// stopped pump can't give itself.
    fn animating(&self) -> bool {
        let animating = self.producer.animating();
        self.shared.animating.store(animating, Ordering::Relaxed);
        animating && self.shared.visible.load(Ordering::Acquire) && !self.shared.game_mode.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.producer.release_gpu();
    }

    fn render(&mut self, f: &mut Frame<'_, S>) {
        let (device, queue, size) = (f.device, f.queue, f.size);

        // Content first: the producer encodes its offscreen passes into the
        // same command encoder the UI pass will join.
        self.producer.prepare(f, &self.shared);
        // The prepare pass is the app's per-frame pump (the visualizer scene
        // builder applies the playback clock, scan results and timers to the
        // state). Those mutations happen outside any input handler, so rune
        // never marks the commit dirty on its own — without this the view
        // tree froze at whatever the last input built: progress bar, position
        // text and transport state visibly stalled while audio kept playing.
        // Invalidate only while a producer animates (playback active in
        // practice): idle frames keep the zero-present behavior.
        if self.producer.animating() {
            f.rt.invalidate();
        }
        self.snapshot_layout(f);

        // UI pass with effect hooks delegated to the producer.
        let clear = f.rt.clear_color();
        f.ui.prepare(device, queue, &mut f.rt.text.atlas, &f.rt.instances, size);
        let producer = &mut self.producer;
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site: &EffectSite<'_>| {
            producer.draw_effect(pass, site, device);
        });

        // Counters for /api/debug/clock + /perf.
        self.submits += 1;
        let presents = self.presents();
        self.shared.note_frame(presents, self.submits);

        // Screenshot relay.
        if self.shared.shot_pending.swap(false, Ordering::AcqRel) {
            self.shot(f, clear);
        }
    }
}

impl<S: Send + 'static, P: VisualProducer<S>> ShellCompositor<S, P> {
    /// Re-draws the just-prepared frame into an owned target and copies it
    /// out for the `/api/debug/shot` endpoint. Per the contract the capture
    /// need not match the real presentation exactly, but every element must
    /// be drawn — so this re-runs the full UI pass with the same effect
    /// hooks rather than reading back the surface.
    fn shot(&mut self, f: &mut Frame<'_, S>, clear: [f32; 4]) {
        let (device, size, format) = (f.device, f.size, f.format);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-shell-shot"),
            size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        f.ui.add_format(device, format);
        let producer = &mut self.producer;
        f.ui.draw_with(f.encoder, &view, clear, &mut |pass, site: &EffectSite<'_>| {
            producer.draw_effect(pass, site, device);
        });
        let bpr = (size.0 * 4 + 255) & !255;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-shell-shot-readback"),
            size: (bpr * size.1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        f.encoder.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(size.1),
                },
            },
            wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        );
        // The host submits `f.encoder` after render() returns; a worker polls
        // the device until the copy lands, then encodes the PNG.
        let gpu = f.gpu_handle();
        let state = self.shared.clone();
        let (w, h) = (size.0, size.1);
        std::thread::spawn(move || {
            readback_shot(gpu, buffer, bpr, w, h, state);
        });
    }
}

/// Worker half of the screenshot relay: wait out the frame submission, map
/// the readback buffer, encode PNG. Fills `shared.shot` with an empty vec on
/// any failure so the endpoint unblocks with a 503 instead of hanging.
fn readback_shot(
    gpu: Option<rune::compose::GpuHandle>,
    buffer: wgpu::Buffer,
    bpr: u32,
    w: u32,
    h: u32,
    state: Arc<ShellShared>,
) {
    let Some(gpu) = gpu else {
        *lock(&state.shot) = Some(Vec::new());
        return;
    };
    // The host submits the encoder only after render() returns; issuing
    // map_async before that submit makes wgpu reject it ("buffer still
    // mapped"). Wait a beat, then let on_submitted_work_done confirm the
    // frame's submission landed before mapping.
    std::thread::sleep(std::time::Duration::from_millis(50));
    let (sub_tx, sub_rx) = std::sync::mpsc::channel();
    let armed = gpu.with(|_device, queue| {
        queue.on_submitted_work_done(move || {
            let _ = sub_tx.send(());
        });
    });
    // on_submitted_work_done dispatches from device.poll; when the app is
    // idle nothing else polls, so drive the poll here as well.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let submitted = armed.is_some()
        && loop {
            if sub_rx.try_recv().is_ok() {
                break true;
            }
            if std::time::Instant::now() > deadline {
                break false;
            }
            gpu.with(|device, _| {
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
            });
            std::thread::sleep(std::time::Duration::from_millis(4));
        };
    if !submitted {
        *lock(&state.shot) = Some(Vec::new());
        return;
    }
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mapped = loop {
        if let Ok(done) = rx.try_recv() {
            break done.is_ok();
        }
        if std::time::Instant::now() > deadline {
            break false;
        }
        gpu.with(|device, _| {
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
        });
        std::thread::sleep(std::time::Duration::from_millis(4));
    };
    if !mapped {
        *lock(&state.shot) = Some(Vec::new());
        return;
    }
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    {
        let Ok(data) = slice.get_mapped_range() else {
            *lock(&state.shot) = Some(Vec::new());
            return;
        };
        for row in 0..h {
            let start = (row * bpr) as usize;
            let end = start + (w * 4) as usize;
            if end <= data.len() {
                rgba.extend_from_slice(&data[start..end]);
            }
        }
    }
    buffer.unmap();
    // BGRA → RGBA
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let mut png = Vec::new();
    if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
        let _ =
            image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
    }
    *lock(&state.shot) = Some(png);
}

/// Two producers in painter order: `first` prepares and draws before `second`.
/// The cinema uses this to sit below the lyric visualizer — its screen hole is
/// transparent, so the lyrics drawn afterwards show through.
impl<S: 'static, A: VisualProducer<S>, B: VisualProducer<S>> VisualProducer<S> for (A, B) {
    fn animating(&self) -> bool {
        self.0.animating() || self.1.animating()
    }

    fn release_gpu(&mut self) {
        self.0.release_gpu();
        self.1.release_gpu();
    }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, shared: &Arc<ShellShared>) {
        self.0.prepare(frame, shared);
        self.1.prepare(frame, shared);
    }

    fn draw_effect(&mut self, pass: &mut wgpu::RenderPass<'_>, site: &EffectSite<'_>, device: &wgpu::Device) {
        self.0.draw_effect(pass, site, device);
        self.1.draw_effect(pass, site, device);
    }
}
