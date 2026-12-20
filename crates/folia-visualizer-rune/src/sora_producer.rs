//! The sora starfield background as a rune [`VisualProducer`]: 150 instanced
//! star quads render into a private budget-resolution texture (`shader_budget`
//! — the same cap latent uses, upstream's exact pipeline), then blit into the
//! effect slot in painter order. Mirrors the iced shell's `sora.rs`:
//!
//! - stars blend premultiplied over the daylight-dependent solid clear
//!   (black night field / white daylight field)
//! - the blank tuning paints only the solid frame and resets the clock
//! - pause/static mode holds the drift clock exactly like `Motion::advance`
//! - the final composite is a full-texture blit; the texture is opaque so the
//!   premultiplied blit is exact for both blend choices upstream makes

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_core::{Rgb, Theme};
use folia_shell_rune::compositor::VisualProducer;
use folia_shell_rune::warp::{self, SurfaceShared, WarpGpu};
use folia_shell_rune::shared::ShellShared;
use folia_visualizer::shader_budget;
use rune::compose::Frame;
use rune::render::EffectSite;
use rune::wgpu;

/// Shares the bottom background slot mark with latent/image — the modes are
/// mutually exclusive.
pub const MARK_SORA: u32 = 3;

const PARTICLES: u32 = 150;

const STARS_WGSL: &str = include_str!("../../folia-visualizer/shaders/backgrounds/sora-stars.wgsl");

/// One frame of host input for the sora background.
pub struct SoraInput {
    pub theme: Theme,
    /// `soraBackgroundTuning.blank` — the static solid frame.
    pub blank: bool,
    pub daylight: bool,
    pub paused: bool,
    pub static_mode: bool,
}

/// State the shell exposes to the sora producer. `None` leaves the slot
/// unpainted (a different background mode).
pub trait SoraHostState: Send + 'static {
    fn sora_input(&mut self) -> Option<SoraInput>;

    fn sora_animating(&self) -> bool {
        true
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    resolution: [f32; 2],
    time: f32,
    daylight: f32,
    primary: [f32; 4],
    accent: [f32; 4],
}

/// Visual producer rendering the sora starfield into one rune effect slot.
pub struct SoraProducer {
    mark: u32,
    gpu: Option<GpuState>,
    /// The drift clock — `sora.rs` Motion: integrates unpaused wall time,
    /// holds (not resets) across pauses, resets in blank mode.
    time: f32,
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
    blit_layout: Option<Arc<wgpu::BindGroupLayout>>,
    blit: BlitGpu,
    warp: WarpGpu,
}

impl SoraProducer {
    pub fn new(mark: u32, surface: Arc<SurfaceShared>) -> Self {
        Self { mark, gpu: None, time: 0.0, last_ms: None, animating: AtomicBool::new(true), surface, warp_mode: None, frame_size: (1, 1) }
    }

    pub fn shell(surface: Arc<SurfaceShared>) -> Self {
        Self::new(MARK_SORA, surface)
    }

    fn gpu_state(&mut self, device: &wgpu::Device, key: u64, format: wgpu::TextureFormat) -> &mut GpuState {
        if self.gpu.as_ref().is_none_or(|gpu| gpu.key != key || gpu.format != format) {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-sora"),
                source: wgpu::ShaderSource::Wgsl(STARS_WGSL.into()),
            });
            let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("folia-sora-uniforms"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("folia-sora"),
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
                label: Some("folia-sora"),
                layout: &layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() }],
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-sora"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-sora"),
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
                        // Upstream: PREMULTIPLIED_ALPHA_BLENDING inside the
                        // budget texture.
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            self.gpu = Some(GpuState {
                key,
                format,
                pipeline,
                uniform_buf,
                bind,
                target: None,
                blit_layout: None,
                blit: BlitGpu::default(),
                warp: WarpGpu::default(),
            });
        }
        self.gpu.as_mut().expect("gpu state initialized")
    }
}

impl Default for SoraProducer {
    fn default() -> Self {
        Self::shell(std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default()))
    }
}

impl<S> VisualProducer<S> for SoraProducer
where
    S: SoraHostState,
{
    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
    }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {
        self.animating.store(frame.rt.state.sora_animating(), Ordering::Release);
        let Some((rect, scale, opacity)) = frame
            .rt
            .effect_slot(self.mark)
            .map(|slot| (slot.rect, slot.scale.max(0.001), slot.opacity.clamp(0.0, 1.0)))
        else {
            return;
        };
        let Some(input) = frame.rt.state.sora_input() else { return };

        // `Motion::advance` exact: integrates unpaused wall-clock seconds,
        // holds across pauses; blank resets both clock and timestamp.
        let now = std::time::Instant::now();
        let time = if input.blank {
            self.time = 0.0;
            self.last_ms = None;
            0.0
        } else {
            let paused = input.paused || input.static_mode;
            match (paused, self.last_ms) {
                (true, _) => {
                    self.last_ms = None;
                    self.time
                }
                (false, Some(previous)) => {
                    self.time += now.duration_since(previous).as_secs_f32().max(0.0);
                    self.last_ms = Some(now);
                    self.time
                }
                (false, None) => {
                    self.last_ms = Some(now);
                    self.time
                }
            }
        };

        // Upstream's budget: cap shader pixels and upscale — same `shader_budget`.
        // Scene-surface warp: same contract as the visualizer producer.
        let active = self.surface.active();
        let quad = self.surface.quad();
        self.warp_mode = if active { Some(quad) } else { None };
        self.frame_size = (frame.size.0, frame.size.1);
        let warping = matches!(self.warp_mode, Some(Some(_)));
        let (css_w, css_h) = if warping {
            let w = (frame.size.0 as f32 / scale).max(1.0);
            (w, (w / warp::SCREEN_ASPECT as f32).max(1.0))
        } else {
            ((rect[2] / scale).max(1.0), (rect[3] / scale).max(1.0))
        };
        let (_ratio, width, height) = shader_budget(css_w, css_h, scale);
        let spot = |rgb: Rgb| [f32::from(rgb.r) / 255.0, f32::from(rgb.g) / 255.0, f32::from(rgb.b) / 255.0, 1.0];
        let uniforms = Uniforms {
            resolution: [width, height],
            time,
            daylight: f32::from(input.daylight),
            primary: spot(input.theme.primary),
            accent: spot(input.theme.accent),
        };

        let warp_quad = match self.warp_mode {
            Some(Some(quad)) => Some(quad),
            _ => None,
        };
        let key = frame.device_key().as_u64();
        let gpu = self.gpu_state(frame.device, key, frame.format);
        gpu.ensure_target(frame.device, frame.format, [width.round().max(1.0) as u32, height.round().max(1.0) as u32]);
        frame.queue.write_buffer(&gpu.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        if let Some(target) = &gpu.target {
            let clear = if input.daylight { wgpu::Color::WHITE } else { wgpu::Color::BLACK };
            let mut pass = frame.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-sora"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !input.blank {
                pass.set_pipeline(&gpu.pipeline);
                pass.set_bind_group(0, &gpu.bind, &[]);
                pass.draw(0..6, 0..PARTICLES);
            }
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
// Private budget target + premultiplied blit, same shape as latent's. The
// starfield texture is opaque (solid clear), so premultiplied compositing is
// exact for upstream's ALPHA_BLENDING blit as well.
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
            label: Some("folia-sora-target"),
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
            label: Some("folia-sora-target"),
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
            label: Some("folia-sora-target-uniforms"),
            size: folia_shell_rune::warp::WARP_UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-sora-target-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-sora-target-bind"),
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
                label: Some("folia-sora-blit"),
                source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-sora-blit"),
                bind_group_layouts: &[Some(bind_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-sora-blit"),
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
        let layout = self.blit_layout.get_or_insert_with(|| Arc::new(Target::layout(device))).clone();
        self.target = Some(Target::new(device, format, size, &layout));
    }

    fn blit_at(&mut self, pass: &mut wgpu::RenderPass<'_>, device: &wgpu::Device, format: wgpu::TextureFormat, scissor: [u32; 4]) {
        let Some(target) = &self.target else { return };
        let Some(layout) = &self.blit_layout else { return };
        self.blit.blit(pass, device, format, scissor, &target.bind, layout);
    }

    fn warp_at(&mut self, pass: &mut wgpu::RenderPass<'_>, device: &wgpu::Device, format: wgpu::TextureFormat, frame_size: (u32, u32)) {
        let Some(target) = &self.target else { return };
        let Some(layout) = &self.blit_layout else { return };
        let pipeline = self.warp.pipeline(device, layout, format);
        pass.set_scissor_rect(0, 0, frame_size.0, frame_size.1);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &target.bind, &[]);
        pass.draw(0..6, 0..1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stars_shader_is_valid_wgsl() {
        naga::front::wgsl::parse_str(super::STARS_WGSL).expect("sora stars WGSL parses");
    }

    #[test]
    fn blit_shader_is_valid_wgsl() {
        naga::front::wgsl::parse_str(super::BLIT_WGSL).expect("blit WGSL parses");
    }
}
