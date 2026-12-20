//! Rune compositor bridge for Folia's visualizer.
//!
//! The bridge renders [`VisualizerCore`] into a producer-owned texture inside
//! rune's frame encoder, then draws that texture at an `El::effect` slot in
//! painter order. GPU resources are keyed by rune's device key.

pub mod cinema_producer;
pub mod image_producer;
pub mod latent_producer;
pub mod lattice_lyric_producer;
pub mod sora_producer;
pub mod toast_border_producer;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_shell_rune::compositor::VisualProducer;
use folia_shell_rune::warp::{self, SurfaceShared, WarpGpu};
use folia_shell_rune::shared::ShellShared;
use folia_visualizer::driver::{FrameInput, VisualizerCore};
use folia_visualizer::{Scene, vcore};
use rune::compose::Frame;
use rune::render::EffectSite;
use rune::wgpu;

/// Default `El::effect` mark the shell reserves for the lyric visualizer.
pub const MARK_VISUALIZER: u32 = 1;

/// State the shell exposes to the visualizer producer.
///
/// Implement this on the rune app state type. `visualizer_scene` returns a
/// scene borrowing lyrics/theme/audio owned by that state; `None` leaves the
/// effect slot unpainted for the frame.
pub trait VisualizerState: Send + 'static {
    /// The visualizer scene for the current frame.
    fn visualizer_scene(&mut self) -> Option<Scene<'_>>;

    /// Whether the scene needs continuous frames. The producer caches this
    /// answer because `VisualProducer::animating` has no state access.
    fn visualizer_animating(&self) -> bool {
        true
    }

    /// Whether canvas layers should publish the glass-blur capture.
    fn visualizer_capture(&self) -> bool {
        false
    }
}

/// Visual producer rendering Folia's visualizer into one rune effect slot.
/// How the producer composites this frame: the full-window slot, the
/// projective screen-surface warp, or hidden (shutter closed upstream).
#[derive(Clone, Copy)]
enum Mode {
    Normal,
    Warp([(f64, f64, f64); 4]),
    Hidden,
}

pub struct VisualizerProducer {
    mark: u32,
    gpu: Option<GpuSlot>,
    animating: AtomicBool,
    surface: Arc<SurfaceShared>,
    mode: Mode,
    frame_size: (u32, u32),
}

impl VisualizerProducer {
    /// Creates a producer for `mark` (`MARK_VISUALIZER` in the production shell).
    pub fn new(mark: u32, surface: Arc<SurfaceShared>) -> Self {
        Self { mark, gpu: None, animating: AtomicBool::new(true), surface, mode: Mode::Normal, frame_size: (1, 1) }
    }

    /// Creates a producer for the shell's default visualizer mark.
    pub fn shell(surface: Arc<SurfaceShared>) -> Self {
        Self::new(MARK_VISUALIZER, surface)
    }

    /// The visualizer core, if a device slot has been initialized.
    pub fn core(&self) -> Option<&VisualizerCore> {
        self.gpu.as_ref().map(|gpu| &gpu.core)
    }

    /// Renders `input` into the private target inside the caller's encoder.
    /// This is the encoder-boundary half used by `prepare`, exposed so headless
    /// validation does not need a rune window.
    pub fn render_offscreen(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        device_key: u64,
        format: wgpu::TextureFormat,
        size: [u32; 2],
        input: &FrameInput<'_>,
    ) {
        let gpu = self.gpu_slot(device_key);
        gpu.ensure_target(device, format, size);
        let Some(target) = &gpu.target else { return };
        gpu.core.render_in(device, queue, encoder, &target.view, format, input);
    }

    /// Composites the prepared visualizer target into `target` in the caller's
    /// encoder. `rect` and `scissor` are device pixels in the frame target.
    ///
    /// This is the headless validation boundary for `draw_effect`; production
    /// compositing still goes through rune's effect hook.
    #[doc(hidden)]
    pub fn composite_offscreen(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        frame_size: [u32; 2],
        rect: [f32; 4],
        scissor: [u32; 4],
    ) {
        let Some(gpu) = &mut self.gpu else { return };
        let Some(slot) = &gpu.target else { return };
        queue.write_buffer(
            &slot.uniforms,
            0,
            bytemuck::bytes_of(&[
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                frame_size[0] as f32,
                frame_size[1] as f32,
                1.0,
                0.0,
            ]),
        );
        self.composite_impl(device, queue, encoder, target, format, frame_size, rect, scissor, true);
    }

    /// Composites over existing target contents. This mirrors production
    /// `draw_effect`, where rune owns the pass load operation and multiple
    /// effect slots may stack in painter order.
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub fn composite_offscreen_over(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        frame_size: [u32; 2],
        rect: [f32; 4],
        scissor: [u32; 4],
    ) {
        self.composite_impl(device, queue, encoder, target, format, frame_size, rect, scissor, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn composite_impl(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        frame_size: [u32; 2],
        rect: [f32; 4],
        scissor: [u32; 4],
        clear: bool,
    ) {
        let Some(gpu) = &mut self.gpu else { return };
        let Some(slot) = &gpu.target else { return };
        queue.write_buffer(
            &slot.uniforms,
            0,
            bytemuck::bytes_of(&[
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                frame_size[0] as f32,
                frame_size[1] as f32,
                1.0,
                0.0,
            ]),
        );
        let load = if clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("folia-visualizer-rune-composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        gpu.blit_at(&mut pass, device, format, scissor);
    }

    fn gpu_slot(&mut self, key: u64) -> &mut GpuSlot {
        if self.gpu.as_ref().is_none_or(|gpu| gpu.key != key) {
            self.gpu = Some(GpuSlot::new(key));
        }
        self.gpu.as_mut().expect("gpu slot initialized")
    }
}

impl Default for VisualizerProducer {
    fn default() -> Self {
        Self::shell(std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default()))
    }
}

impl<S> VisualProducer<S> for VisualizerProducer
where
    S: VisualizerState,
{
    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
    }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {
        self.animating.store(frame.rt.state.visualizer_animating(), Ordering::Release);
        let capture = frame.rt.state.visualizer_capture();
        // The scene-surface warp: while the cinema places its screen quad the
        // content renders surface-sized and composites projectively behind the
        // hall; while the scene is active but the shutter hides the quad the
        // surface is `visibility: hidden` upstream — paint nothing.
        let active = self.surface.active();
        let quad = self.surface.quad();
        self.mode = match (active, quad) {
            (true, Some(quad)) => Mode::Warp(quad),
            (true, None) => Mode::Hidden,
            (false, _) => Mode::Normal,
        };
        self.frame_size = (frame.size.0, frame.size.1);
        let Some((rect, scale, opacity)) = frame
            .rt
            .effect_slot(self.mark)
            .map(|slot| (slot.rect, slot.scale.max(0.001), slot.opacity.clamp(0.0, 1.0)))
        else {
            return;
        };
        let (width, height) = match self.mode {
            // The upstream surface box is the window's width by width/aspect,
            // which in device pixels is simply the frame's width either way.
            Mode::Warp(_) => {
                let size = warp::surface_size(frame.size.0);
                (size[0], size[1])
            }
            _ => (rect[2].round().max(1.0) as u32, rect[3].round().max(1.0) as u32),
        };
        let key = frame.device_key().as_u64();
        let format = frame.format;
        let frame_size = frame.size;
        let Some(scene) = frame.rt.state.visualizer_scene() else {
            if let Some(gpu) = &mut self.gpu {
                gpu.clear_target(frame.encoder);
            }
            return;
        };
        let input = FrameInput {
            scene,
            bounds: vcore::core::Rectangle {
                x: 0.0,
                y: 0.0,
                width: width as f32 / scale,
                height: height as f32 / scale,
            },
            scale_factor: scale,
            cursor: vcore::core::mouse::Cursor::Unavailable,
            capture,
        };
        let quad = match self.mode {
            Mode::Warp(quad) => Some(quad),
            _ => None,
        };
        let gpu = self.gpu_slot(key);
        gpu.ensure_target(frame.device, format, [width, height]);
        let Some(target) = &gpu.target else { return };
        gpu.core.render_in(frame.device, frame.queue, frame.encoder, &target.view, format, &input);
        warp::write_warp_uniform(frame.queue, &target.uniforms, rect, frame_size, opacity, quad);
    }

    fn draw_effect(&mut self, pass: &mut wgpu::RenderPass<'_>, site: &EffectSite<'_>, device: &wgpu::Device) {
        if site.mark != self.mark {
            return;
        }
        let Some(gpu) = &mut self.gpu else { return };
        match self.mode {
            Mode::Hidden => {}
            Mode::Warp(_) => {
                // The quad is the clip region: upstream relies on the browser's
                // projective clipping, the hardware's w-clipping does the same
                // here — the full-frame scissor only bounds rasterization cost.
                gpu.warp_at(pass, device, site.format, self.frame_size);
            }
            Mode::Normal => gpu.blit_at(pass, device, site.format, site.scissor),
        }
    }
}

struct GpuSlot {
    key: u64,
    core: VisualizerCore,
    target: Option<Target>,
    layout: Option<Arc<wgpu::BindGroupLayout>>,
    blit: BlitGpu,
    warp: WarpGpu,
}

impl GpuSlot {
    fn new(key: u64) -> Self {
        Self { key, core: VisualizerCore::new(), target: None, layout: None, blit: BlitGpu::default(), warp: WarpGpu::default() }
    }

    fn ensure_target(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat, size: [u32; 2]) {
        let size = [size[0].max(1), size[1].max(1)];
        if self.target.as_ref().is_some_and(|target| target.size == size && target.format == format) {
            return;
        }
        let layout = self.layout.get_or_insert_with(|| Arc::new(Target::layout(device))).clone();
        self.target = Some(Target::new(device, format, size, layout));
    }

    fn clear_target(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(target) = &self.target else { return };
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("folia-visualizer-rune-clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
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
        });
    }

    fn blit_at(
        &mut self,
        pass: &mut wgpu::RenderPass<'_>,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        scissor: [u32; 4],
    ) {
        let Some(target) = &self.target else { return };
        let pipeline = self.blit.pipeline(device, &target._layout, format);
        pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &target.bind_group, &[]);
        pass.draw(0..6, 0..1);
    }

    /// The projective twin of [`Self::blit_at`]: the quad corners in the
    /// uniform drive the warp; scissored to the frame since the slot's rect
    /// is meaningless for a projective draw.
    fn warp_at(
        &mut self,
        pass: &mut wgpu::RenderPass<'_>,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        frame_size: (u32, u32),
    ) {
        let Some(target) = &self.target else { return };
        let pipeline = self.warp.pipeline(device, &target._layout, format);
        pass.set_scissor_rect(0, 0, frame_size.0, frame_size.1);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &target.bind_group, &[]);
        pass.draw(0..6, 0..1);
    }
}

struct Target {
    format: wgpu::TextureFormat,
    size: [u32; 2],
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    _layout: Arc<wgpu::BindGroupLayout>,
}

impl Target {
    fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-visualizer-rune-blit-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })
    }

    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: [u32; 2],
        layout: Arc<wgpu::BindGroupLayout>,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-visualizer-rune-target"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-visualizer-rune-blit-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-visualizer-rune-blit-uniforms"),
            size: warp::WARP_UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-visualizer-rune-blit"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: uniforms.as_entire_binding() },
            ],
        });
        Self { format, size, _texture: texture, view, bind_group, uniforms, _layout: layout }
    }
}

const BLIT_WGSL: &str = r#"
struct Blit {
    rect: vec4<f32>,
    dims: vec4<f32>,
};
@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var s_src: sampler;
@group(0) @binding(2) var<uniform> u: Blit;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[i];
    let px = u.rect.xy + c * u.rect.zw;
    let ndc = vec2<f32>(px.x / u.dims.x * 2.0 - 1.0, 1.0 - px.y / u.dims.y * 2.0);
    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(t_src, s_src, in.uv) * u.dims.z;
}
"#;

#[derive(Default)]
struct BlitGpu {
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

impl BlitGpu {
    fn pipeline(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> &wgpu::RenderPipeline {
        self.pipelines.entry(format).or_insert_with_key(|format| {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-visualizer-rune-blit"),
                source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-visualizer-rune-blit-layout"),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-visualizer-rune-blit"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: *format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blit_shader_is_valid_wgsl() {
        naga::front::wgsl::parse_str(BLIT_WGSL).expect("blit WGSL parses");
    }
}
