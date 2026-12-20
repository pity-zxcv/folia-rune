//! `VisualizerCore` — the headless render driver.
//!
//! Replays what the iced host does per frame without any iced types: style
//! layers are produced in z-order, canvas layers rasterize through
//! [`SceneGpu`], shader primitives render through [`PipelineStore`], all inside
//! one `wgpu::CommandEncoder` the caller submits. Any host (iced shell, GPUI
//! shell, headless harness) hands the core a `TextureView` and gets a finished
//! frame back — compositing is the host's problem.
//!
//! Layer semantics mirror iced_wgpu: canvas geometry and `draw`-mode
//! primitives interleave inside one shared render pass (painter's order);
//! primitives that return `false` from `draw` render in their own pass after
//! the shared pass closes, then a fresh pass reopens for the layers above.

use std::any::Any;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;

use folia_visualizer_core as vcore;
use vcore::canvas;
use vcore::core::mouse::Cursor;
use vcore::core::{Rectangle, Size};
use vcore::primitive::{self, DynPrimitive, PipelineStore};
use vcore::raster::{SceneGpu, record_layers};

use crate::{LyricEvent, Scene, Stage, Style, styles, uses_shader};

/// What the caller provides per frame — mirrors the widget bounds + cursor the
/// iced canvas/shader plumbing would feed the same programs.
pub struct FrameInput<'a> {
    /// The scene description (style, lyrics, theme, tuning…).
    pub scene: Scene<'a>,
    /// Logical bounds of the draw area.
    pub bounds: Rectangle,
    /// Output scale factor (logical → physical pixels).
    pub scale_factor: f32,
    /// Cursor state for pointer-sensitive layers.
    pub cursor: Cursor,
    /// Record the stage picture for the glass-blur capture pass.
    pub capture: bool,
}

/// One z-ordered layer produced by a style.
pub enum Layer<'a> {
    /// A vendored `canvas::Program` (tessellated by [`SceneGpu`]).
    Canvas(Box<dyn DynCanvas + 'a>),
    /// A vendored `primitive::Program` (style shader).
    Shader(Box<dyn DynShader + 'a>),
    /// The captured stage picture — what `folia_render::StyleScene` paints.
    SceneCapture,
}

/// Type-erased vendored `canvas::Program` — keeps per-layer `State` in a
/// `Box<dyn Any + Send>` slot owned by [`VisualizerCore`].
pub trait DynCanvas {
    /// A fresh default state for this program.
    fn default_state(&self) -> Box<dyn Any + Send>;
    /// Draws one frame of geometry.
    fn draw(&self, state: &mut Box<dyn Any + Send>, bounds: Rectangle, cursor: Cursor) -> Vec<vcore::Geometry>;
    /// Forwards one input event — returns the published action, if any.
    fn update(
        &self,
        state: &mut Box<dyn Any + Send>,
        event: &vcore::core::event::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<vcore::Action<LyricEvent>>;
}

impl<P> DynCanvas for P
where
    P: canvas::Program<LyricEvent>,
    P::State: Send,
{
    fn default_state(&self) -> Box<dyn Any + Send> {
        Box::new(P::State::default())
    }

    fn draw(&self, state: &mut Box<dyn Any + Send>, bounds: Rectangle, cursor: Cursor) -> Vec<vcore::Geometry> {
        if !(**state).is::<P::State>() {
            *state = Box::new(P::State::default());
        }
        P::draw(self, state.downcast_ref::<P::State>().expect("canvas layer state"), &(), bounds, cursor)
    }

    fn update(
        &self,
        state: &mut Box<dyn Any + Send>,
        event: &vcore::core::event::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<vcore::Action<LyricEvent>> {
        if !(**state).is::<P::State>() {
            *state = Box::new(P::State::default());
        }
        P::update(self, state.downcast_mut::<P::State>().expect("canvas layer state"), event, bounds, cursor)
    }
}

/// Type-erased vendored `primitive::Program`.
pub trait DynShader {
    /// A fresh default state for this program.
    fn default_state(&self) -> Box<dyn Any + Send>;
    /// Produces this frame's primitive.
    fn draw(&self, state: &mut Box<dyn Any + Send>, bounds: Rectangle, cursor: Cursor) -> Box<dyn DynPrimitive>;
}

impl<P> DynShader for P
where
    P: primitive::Program<LyricEvent>,
    P::State: Send,
    <P::Primitive as primitive::CorePrimitive>::Pipeline: Send + Sync,
{
    fn default_state(&self) -> Box<dyn Any + Send> {
        Box::new(P::State::default())
    }

    fn draw(&self, state: &mut Box<dyn Any + Send>, bounds: Rectangle, cursor: Cursor) -> Box<dyn DynPrimitive> {
        if !(**state).is::<P::State>() {
            *state = Box::new(P::State::default());
        }
        primitive::erase(P::draw(
            self,
            state.downcast_ref::<P::State>().expect("shader layer state"),
            cursor,
            bounds,
        ))
    }
}

impl Layer<'_> {
    /// A fresh default state for this layer's program (`()` for captures).
    pub fn default_state(&self) -> Box<dyn Any + Send> {
        match self {
            Layer::Canvas(program) => program.default_state(),
            Layer::Shader(program) => program.default_state(),
            Layer::SceneCapture => Box::new(()),
        }
    }
}

/// Enumerates a scene's layers in z-order — the vendored counterpart of
/// [`crate::lyric_content`]'s widget stack.
pub fn layers<'a>(scene: Scene<'a>, capture: bool) -> Vec<Layer<'a>> {
    if !matches!(scene.style, Style::Monet | Style::Pendolo) {
        crate::hits::clear();
    }
    #[cfg(feature = "style-claddagh")]
    if scene.style == Style::Claddagh {
        return styles_layers_claddagh(scene, capture);
    }
    if !uses_shader(scene.style) {
        let mut out = Vec::with_capacity(2);
        if capture {
            out.push(Layer::SceneCapture);
        }
        out.push(Layer::Canvas(Box::new(Stage { scene, capture, _message: PhantomData })));
        return out;
    }
    let capture_backdrop =
        scene.style == Style::Nebbia && capture && (!scene.backdrop || scene.shows_shared_background());
    fn clear<'a>(scene: Scene<'a>, capture_backdrop: bool) -> Layer<'a> {
        Layer::Canvas(Box::new(Stage {
            scene: Scene { backdrop: false, ..scene },
            capture: capture_backdrop,
            _message: PhantomData::<LyricEvent>,
        }))
    }
    #[cfg(feature = "style-nebbia")]
    if scene.style == Style::Nebbia {
        let shader = Layer::Shader(Box::new(styles::nebbia::view::<LyricEvent>(scene.clone()).capture_blur(capture)));
        if capture_backdrop {
            return vec![Layer::SceneCapture, shader, clear(scene, capture_backdrop)];
        }
        return vec![shader, clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-metaphor")]
    if scene.style == Style::Metaphor {
        return vec![Layer::Shader(Box::new(styles::metaphor::view::view::<LyricEvent>(scene.clone()))), clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-tune")]
    if scene.style == Style::Tune {
        return vec![Layer::Shader(Box::new(styles::tune::view::view::<LyricEvent>(scene.clone()))), clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-pendolo")]
    if scene.style == Style::Pendolo {
        return vec![Layer::Shader(Box::new(styles::pendolo::view::view::<LyricEvent>(scene.clone()))), clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-sonnet")]
    if scene.style == Style::Sonnet {
        return vec![Layer::Shader(Box::new(styles::sonnet::view::view::<LyricEvent>(scene.clone()))), clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-tempera")]
    if scene.style == Style::Tempera {
        return vec![Layer::Shader(Box::new(styles::tempera::view::view::<LyricEvent>(scene.clone()))), clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-hanabi")]
    if scene.style == Style::Hanabi {
        return vec![Layer::Shader(Box::new(styles::hanabi::view::view::<LyricEvent>(scene.clone()))), clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-diorama")]
    if scene.style == Style::Diorama {
        return vec![Layer::Shader(Box::new(styles::diorama::view::view::<LyricEvent>(scene.clone()))), clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-machi")]
    if scene.style == Style::Machi {
        return vec![Layer::Shader(Box::new(styles::machi::view::view::<LyricEvent>(scene.clone()))), clear(scene, capture_backdrop)];
    }
    #[cfg(feature = "style-lumiere")]
    if scene.style == Style::Lumiere {
        let veil_color =
            styles::lumiere::veil_color(scene.theme, styles::lumiere::Tuning::read(&scene.tuning).dark_field);
        let veil = Layer::Canvas(Box::new(styles::lumiere::Veil { color: veil_color }));
        let shader =
            Layer::Shader(Box::new(styles::lumiere::field_view::<LyricEvent>(scene.clone()).capture_blur(capture)));
        return vec![veil, shader, clear(scene, capture_backdrop)];
    }
    vec![clear(scene, capture_backdrop)]
}

#[cfg(feature = "style-claddagh")]
fn styles_layers_claddagh<'a>(scene: Scene<'a>, capture: bool) -> Vec<Layer<'a>> {
    let mut out = Vec::with_capacity(3);
    if capture {
        out.push(Layer::SceneCapture);
    }
    out.push(Layer::Canvas(Box::new(styles::claddagh::axis(scene.clone(), capture))));
    out.push(Layer::Shader(Box::new(styles::claddagh::text_layer::<LyricEvent>(scene, capture))));
    out
}

/// One drawn layer, ready for the paint pass.
enum Drawn {
    Geometry(Vec<vcore::Geometry>),
    Capture,
    Primitive(Box<dyn DynPrimitive>),
}

/// The render driver — owns pipeline storage, per-layer program state, and the
/// canvas rasterizer for all canvas layers.
///
/// `SceneGpu` in [`PipelineStore`] stays reserved for the captured stage
/// picture (the `SceneCapture` layer — lumiere's particle pass binds it), so
/// canvas rasterization gets its own `SceneGpu` here.
pub struct VisualizerCore {
    store: PipelineStore,
    canvas_gpu: Option<SceneGpu>,
    states: Vec<Box<dyn Any + Send>>,
    style: Option<Style>,
}

impl Default for VisualizerCore {
    fn default() -> Self {
        Self::new()
    }
}

impl VisualizerCore {
    /// Creates a driver with no GPU state — pipelines initialize lazily on the
    /// first [`render`](Self::render).
    pub fn new() -> Self {
        Self { store: PipelineStore::new(), canvas_gpu: None, states: Vec::new(), style: None }
    }

    /// Renders one style frame into `target` using a private encoder and
    /// submits it immediately. Hosts that own their frame encoder should use
    /// [`render_in`](Self::render_in) instead.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        input: &FrameInput<'_>,
    ) {
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("folia-visualizer-core") });
        self.render_in(device, queue, &mut encoder, target, format, input);
        queue.submit([encoder.finish()]);
    }

    /// Renders one style frame into `target` inside the caller's encoder. The
    /// caller owns submit/fence boundaries — one encoder per frame.
    pub fn render_in(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        input: &FrameInput<'_>,
    ) {
        let scene = input.scene.clone();
        let bounds = input.bounds;
        if self.style != Some(scene.style) {
            self.style = Some(scene.style);
            self.states.clear();
        }
        let layers = layers(scene.clone(), input.capture);
        while self.states.len() < layers.len() {
            let index = self.states.len();
            self.states.push(layers[index].default_state());
        }

        let profile = std::env::var_os("FOLIA_PROFILE_CORE").is_some();
        let mut program_draw_ms = 0.0;
        let mut split_ms = 0.0;
        let mut canvas_ms = 0.0;
        let mut capture_ms = 0.0;
        let mut primitive_prepare_ms = 0.0;
        let mut primitive_draw_ms = 0.0;
        let mut primitive_render_ms = 0.0;

        // Phase 1 — draw every layer's program. Canvas draws record the
        // blur-capture picture into the shared scene buffer as a side effect.
        let program_start = std::time::Instant::now();
        let mut drawn = Vec::with_capacity(layers.len());
        for (index, layer) in layers.iter().enumerate() {
            drawn.push(match layer {
                Layer::Canvas(program) => {
                    Drawn::Geometry(program.draw(&mut self.states[index], bounds, input.cursor))
                }
                Layer::Shader(program) => {
                    Drawn::Primitive(program.draw(&mut self.states[index], bounds, input.cursor))
                }
                Layer::SceneCapture => Drawn::Capture,
            });
        }

        // Phase 2 — paint into `target`. iced_wgpu draws each layer type-grouped:
        // quads+meshes first, then primitives in z-order, then images, then
        // text — canvas content therefore splits around the shader layers:
        // the backdrop/"clear" mesh lands under the shader and lyric text/images
        // land on top.
        let mut under: Vec<vcore::Geometry> = Vec::new();
        let mut images: Vec<vcore::Geometry> = Vec::new();
        let mut over: Vec<vcore::Geometry> = Vec::new();
        program_draw_ms += program_start.elapsed().as_secs_f64() * 1000.0;
        let split_start = std::time::Instant::now();
        for layer in &drawn {
            if let Drawn::Geometry(geometries) = layer {
                for geometry in geometries {
                    let flat = geometry.flatten();
                    let (meshes, imgs, text) = (
                        flat.meshes.as_slice().to_vec(),
                        flat.images.as_slice().to_vec(),
                        flat.text.as_slice().to_vec(),
                    );
                    if !meshes.is_empty() {
                        under.push(vcore::Geometry::Live { meshes, images: Vec::new(), text: Vec::new() });
                    }
                    if !imgs.is_empty() {
                        images.push(vcore::Geometry::Live { meshes: Vec::new(), images: imgs, text: Vec::new() });
                    }
                    if !text.is_empty() {
                        over.push(vcore::Geometry::Live { meshes: Vec::new(), images: Vec::new(), text });
                    }
                }
            }
        }
        split_ms += split_start.elapsed().as_secs_f64() * 1000.0;
        let scale = input.scale_factor;
        let width = (bounds.width * scale).round().max(1.0) as u32;
        let height = (bounds.height * scale).round().max(1.0) as u32;
        let viewport = primitive::Viewport::with_physical_size(Size::new(width, height), scale);
        let clip = Rectangle { x: 0, y: 0, width, height };
        let mut paint = |this: &mut Self,
                         items: &[vcore::Geometry],
                         device: &wgpu::Device,
                         queue: &wgpu::Queue,
                         pass: &mut wgpu::RenderPass<'_>| {
            if items.is_empty() {
                return;
            }
            let start = std::time::Instant::now();
            record_layers(&[items], true);
            let gpu = this.canvas_gpu(device, queue, format);
            gpu.prepare_scene(device, queue, &bounds, scale);
            gpu.paint_in(pass, width, height);
            canvas_ms += start.elapsed().as_secs_f64() * 1000.0;
        };
        let mut pass = ManuallyDrop::new(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("folia-visualizer-core"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));

        paint(self, &under, device, queue, &mut pass);
        for layer in drawn {
            match layer {
                Drawn::Geometry(_) => {}
                Drawn::Capture => {
                    let start = std::time::Instant::now();
                    let gpu = self.store.get::<SceneGpu>(device, queue, format);
                    gpu.prepare_scene(device, queue, &bounds, scale);
                    gpu.paint_in(&mut pass, width, height);
                    capture_ms += start.elapsed().as_secs_f64() * 1000.0;
                }
                Drawn::Primitive(primitive) => {
                    let start = std::time::Instant::now();
                    primitive.prepare(&mut self.store, device, queue, format, &bounds, &viewport);
                    primitive_prepare_ms += start.elapsed().as_secs_f64() * 1000.0;
                    let start = std::time::Instant::now();
                    let inline = primitive.draw(&mut self.store, &mut pass);
                    primitive_draw_ms += start.elapsed().as_secs_f64() * 1000.0;
                    if !inline {
                        drop(ManuallyDrop::into_inner(pass));
                        let start = std::time::Instant::now();
                        primitive.render(&mut self.store, encoder, target, &clip);
                        primitive_render_ms += start.elapsed().as_secs_f64() * 1000.0;
                        pass = ManuallyDrop::new(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("folia-visualizer-core"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: target,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Load,
                                    store: wgpu::StoreOp::Store,
                                },
                                depth_slice: None,
                            })],
                            depth_stencil_attachment: None,
                            multiview_mask: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        }));
                    }
                }
            }
        }
        paint(self, &images, device, queue, &mut pass);
        paint(self, &over, device, queue, &mut pass);
        drop(ManuallyDrop::into_inner(pass));
        if profile {
            eprintln!(
                "core-profile {} program={program_draw_ms:.3} split={split_ms:.3} canvas={canvas_ms:.3} capture={capture_ms:.3} prepare={primitive_prepare_ms:.3} draw={primitive_draw_ms:.3} render={primitive_render_ms:.3}",
                scene.style.id(),
            );
        }
        self.store.trim();
    }

    /// Forwards one input event to every layer's `update` — returns the
    /// published messages in z-order.
    pub fn update(&mut self, input: &FrameInput<'_>, event: &vcore::core::event::Event) -> Vec<LyricEvent> {
        let scene = input.scene.clone();
        let layers = layers(scene, input.capture);
        while self.states.len() < layers.len() {
            let index = self.states.len();
            self.states.push(layers[index].default_state());
        }
        let mut published = Vec::new();
        for (index, layer) in layers.iter().enumerate() {
            match layer {
                Layer::Canvas(program) => {
                    if let Some(action) = program.update(&mut self.states[index], event, input.bounds, input.cursor)
                        && let Some(message) = action.into_inner().0
                    {
                        published.push(message);
                    }
                }
                Layer::Shader(_) | Layer::SceneCapture => {}
            }
        }
        published
    }

    fn canvas_gpu(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> &mut SceneGpu {
        self.canvas_gpu.get_or_insert_with(|| SceneGpu::new(device, queue, format))
    }
}
