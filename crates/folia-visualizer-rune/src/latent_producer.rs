//! The latent background as a rune [`VisualProducer`]: the mesh-gradient +
//! dithering WGSL shader renders into a private budget-resolution texture
//! inside the frame encoder (`prepare`), then blits into its effect slot in
//! painter order (`draw_effect`). Mirrors upstream's `LatentBackground`:
//! the shader runs at the capped budget resolution (`shader_budget`) and is
//! CSS-upscaled to the window — the dither granularity depends on that cap,
//! so rendering at full resolution would not match the Electron appearance.
//!
//! All driver math (motion envelopes, speed easing, color resolution) is the
//! verified port in `folia-visualizer`'s `latent.rs`; this producer is only
//! the GPU plumbing the iced shell used to provide.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_core::{AudioFrame, Rgb, Theme};
use folia_shell_rune::compositor::VisualProducer;
use folia_shell_rune::warp::{self, SurfaceShared, WarpGpu};
use folia_shell_rune::shared::ShellShared;
use folia_visualizer::{
    LatentDriven, LatentLayers, LatentMotion, LatentTuning, LatentUniforms, mesh_spots, resolve_colors, shader_budget,
};
use rune::compose::Frame;
use rune::render::EffectSite;
use rune::wgpu;

/// Default `El::effect` mark the shell reserves for the animated background.
/// Sits below every other surface in painter order.
pub const MARK_LATENT: u32 = 3;

/// One frame of host input for the latent background.
pub struct LatentInput {
    pub tuning: LatentTuning,
    pub theme: Theme,
    /// Cover palette for cover-derived color sources (empty = theme only).
    pub cover: Vec<Rgb>,
    pub audio: AudioFrame,
    pub paused: bool,
    /// Static mode freezes the driver exactly like the iced shell: times keep
    /// their last values while the audio-driven envelopes decay to zero.
    pub static_mode: bool,
    /// Whether the player view is active — `dynamicOnlyInPlayer` reads it.
    pub player: bool,
}

/// State the shell exposes to the latent producer. `None` leaves the slot
/// unpainted (background disabled or a different background mode).
pub trait LatentHostState: Send + 'static {
    fn latent_input(&mut self) -> Option<LatentInput>;

    fn latent_animating(&self) -> bool {
        true
    }
}

/// Visual producer rendering the latent background into one rune effect slot.
pub struct LatentProducer {
    mark: u32,
    gpu: Option<GpuState>,
    motion: LatentMotion,
    last_ms: Option<std::time::Instant>,
    animating: AtomicBool,
    surface: Arc<SurfaceShared>,
    warp_mode: Option<Option<[(f64, f64, f64); 4]>>,
    frame_size: (u32, u32),
}

struct GpuState {
    key: u64,
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    bind: wgpu::BindGroup,
    target: Option<Target>,
    layout: Option<Arc<wgpu::BindGroupLayout>>,
    blit: BlitGpu,
    warp: WarpGpu,
}

impl LatentProducer {
    pub fn new(mark: u32, surface: Arc<SurfaceShared>) -> Self {
        Self {
            mark,
            gpu: None,
            motion: LatentMotion::default(),
            last_ms: None,
            animating: AtomicBool::new(true),
            surface,
            warp_mode: None,
            frame_size: (1, 1),
        }
    }

    pub fn shell(surface: Arc<SurfaceShared>) -> Self {
        Self::new(MARK_LATENT, surface)
    }

    fn gpu_state(&mut self, device: &wgpu::Device, key: u64, format: wgpu::TextureFormat) -> &mut GpuState {
        if self.gpu.as_ref().is_none_or(|gpu| gpu.key != key || gpu.format != format) {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-latent"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../../folia-visualizer/shaders/backgrounds/latent.wgsl").into(),
                ),
            });
            let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("folia-latent-uniforms"),
                size: std::mem::size_of::<LatentUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("folia-latent"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("folia-latent"),
                layout: &layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() }],
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-latent"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-latent"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            self.gpu = Some(GpuState { key, format, pipeline, uniform_buf, bind, target: None, layout: None, blit: BlitGpu::default(), warp: WarpGpu::default() });
        }
        self.gpu.as_mut().expect("gpu state initialized")
    }
}

impl Default for LatentProducer {
    fn default() -> Self {
        Self::shell(std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default()))
    }
}

impl<S> VisualProducer<S> for LatentProducer
where
    S: LatentHostState,
{
    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
    }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {
        self.animating.store(frame.rt.state.latent_animating(), Ordering::Release);
        let Some((rect, scale, opacity)) = frame
            .rt
            .effect_slot(self.mark)
            .map(|slot| (slot.rect, slot.scale.max(0.001), slot.opacity.clamp(0.0, 1.0)))
        else {
            return;
        };
        let Some(input) = frame.rt.state.latent_input() else { return };
        // Scene-surface warp: same contract as the visualizer producer.
        let active = self.surface.active();
        let quad = self.surface.quad();
        self.warp_mode = if active { Some(quad) } else { None };
        self.frame_size = (frame.size.0, frame.size.1);

        // Wall-clock ms for the driver — the iced shell fed it clock::wall_ms().
        let now_ms = {
            let now = std::time::Instant::now();
            let base = self.last_ms.get_or_insert(now);
            now.duration_since(*base).as_secs_f64() * 1000.0 + 1.0
        };

        let still = input.tuning.dynamic_only && !input.player;
        let driven: LatentDriven = if input.static_mode {
            // Exact iced-shell static semantics (`latent.rs` Layer::draw):
            // the clock pins while frozen so resume doesn't jump.
            self.motion.sync_clock(now_ms);
            let snap = self.motion.snapshot();
            LatentDriven { power: 0.0, bass: 0.0, mid: 0.0, ..snap }
        } else {
            self.motion.drive(&input.tuning, &input.audio, input.paused, now_ms, still)
        };
        let colors = resolve_colors(&input.theme, &input.cover, input.tuning.colors);
        let show_mesh = if input.tuning.layers == LatentLayers::Dither { 0.0 } else { 1.0 };
        let show_dither = if input.tuning.layers == LatentLayers::Mesh { 0.0 } else { 1.0 };
        let overlay = if input.tuning.overlay_on { input.tuning.overlay } else { 0.0 };

        // The upstream budget: cap shader pixels at ~1280x720 of work and
        // upscale — `shader_budget` is the verified port of the cap math.
        let warping = matches!(self.warp_mode, Some(Some(_)));
        let (css_w, css_h) = if warping {
            // The surface box is window-width by width/aspect in logical px.
            let w = (frame.size.0 as f32 / scale).max(1.0);
            (w, (w / warp::SCREEN_ASPECT as f32).max(1.0))
        } else {
            ((rect[2] / scale).max(1.0), (rect[3] / scale).max(1.0))
        };
        let (pixel_ratio, width, height) = shader_budget(css_w, css_h, scale);
        let uniforms = LatentUniforms {
            resolution: [width, height],
            pixel_ratio,
            mesh_time: driven.mesh_time,
            dither_time: driven.dither_time,
            distortion: input.tuning.distortion + driven.power * 0.62,
            swirl: input.tuning.swirl + driven.mid * 0.38,
            dither_size: (input.tuning.dither_size - driven.bass * input.tuning.dither_size * 0.34).max(0.5),
            dither_opacity: (input.tuning.dither_opacity + driven.bass * 0.25).min(1.0),
            show_mesh,
            show_dither,
            overlay,
            mesh_scale: 1.025 + driven.power * 0.018,
            dither_scale: 1.015 + driven.bass * 0.025,
            saturate: 1.04 + driven.mid * 0.34,
            brightness: 0.94 + driven.power * 0.16,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
            _pad3: 0.0,
            mesh_spots: mesh_spots(driven.mesh_time),
            dither_back: colors.dither_back,
            dither_front: colors.dither_front,
            overlay_color: colors.overlay,
            mesh: colors.mesh,
        };

        let warp_quad = match self.warp_mode {
            Some(Some(quad)) => Some(quad),
            _ => None,
        };
        let key = frame.device_key().as_u64();
        let gpu = self.gpu_state(frame.device, key, frame.format);
        gpu.ensure_target(frame.device, frame.format, [width.round().max(1.0) as u32, height.round().max(1.0) as u32]);
        frame.queue.write_buffer(&gpu.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        // Fullscreen pass into the budget texture.
        if let Some(target) = &gpu.target {
            let mut pass = frame.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-latent"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, &gpu.bind, &[]);
            pass.draw(0..3, 0..1);
        }

        if let Some(target) = &gpu.target {
            warp::write_warp_uniform(frame.queue, &target.uniforms, rect, frame.size, opacity, warp_quad);
        }
    }

    fn draw_effect(&mut self, pass: &mut wgpu::RenderPass<'_>, site: &EffectSite<'_>, device: &wgpu::Device) {
        if site.mark != self.mark {
            return;
        }
        let Some(gpu) = &mut self.gpu else { return };
        match self.warp_mode {
            Some(None) => {}
            Some(Some(_)) => gpu.warp_at(pass, device, site.format, self.frame_size),
            None => gpu.blit_at(pass, device, site.format, site.scissor),
        }
    }
}

// ---------------------------------------------------------------------------
// Private budget target + premultiplied blit, mirroring the cinema producer's.
// ---------------------------------------------------------------------------

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    size: [u32; 2],
    format: wgpu::TextureFormat,
}

impl Target {
    fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-latent-target"),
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
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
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

    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: [u32; 2], layout: &wgpu::BindGroupLayout) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-latent-target"),
            size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-latent-target-uniforms"),
            size: folia_shell_rune::warp::WARP_UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-latent-target-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-latent-target-bind"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: uniforms.as_entire_binding() },
            ],
        });
        Self { texture, view, uniforms, bind, size, format }
    }
}

#[derive(Default)]
struct BlitGpu {
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

const BLIT_WGSL: &str = r#"
struct Uniforms {
    rect: vec4<f32>,
    frame: vec4<f32>,
};
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> u: Uniforms;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[index];
    var out: VertexOutput;
    let px = u.rect.x + c.x * u.rect.z;
    let py = u.rect.y + c.y * u.rect.w;
    out.position = vec4<f32>(px / u.frame.x * 2.0 - 1.0, 1.0 - py / u.frame.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, in.uv);
    return vec4<f32>(c.rgb * u.frame.z, c.a * u.frame.z);
}
"#;

impl BlitGpu {
    fn blit(
        &mut self,
        pass: &mut wgpu::RenderPass<'_>,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        scissor: [u32; 4],
        bind: &wgpu::BindGroup,
        bind_layout: &wgpu::BindGroupLayout,
    ) {
        let pipeline = self.pipelines.entry(format).or_insert_with(|| {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-latent-blit"),
                source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-latent-blit"),
                bind_group_layouts: &[Some(bind_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-latent-blit"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        });
        pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..6, 0..1);
    }
}

impl GpuState {
    fn ensure_target(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat, size: [u32; 2]) {
        let size = [size[0].max(1), size[1].max(1)];
        if self.target.as_ref().is_some_and(|target| target.size == size && target.format == format) {
            return;
        }
        let layout = self.layout.get_or_insert_with(|| Arc::new(Target::layout(device))).clone();
        self.target = Some(Target::new(device, format, size, &layout));
    }

    fn blit_at(&mut self, pass: &mut wgpu::RenderPass<'_>, device: &wgpu::Device, format: wgpu::TextureFormat, scissor: [u32; 4]) {
        let Some(target) = &self.target else { return };
        let Some(layout) = &self.layout else { return };
        self.blit.blit(pass, device, format, scissor, &target.bind, layout);
    }

    fn warp_at(&mut self, pass: &mut wgpu::RenderPass<'_>, device: &wgpu::Device, format: wgpu::TextureFormat, frame_size: (u32, u32)) {
        let Some(target) = &self.target else { return };
        let Some(layout) = &self.layout else { return };
        let pipeline = self.warp.pipeline(device, layout, format);
        pass.set_scissor_rect(0, 0, frame_size.0, frame_size.1);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &target.bind, &[]);
        pass.draw(0..6, 0..1);
    }
}
