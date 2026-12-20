//! The textured backgrounds (monet, and common's cover overlay) as a rune
//! [`VisualProducer`]: `monet.wgsl` renders the CPU-painted poster into a
//! private full-resolution texture inside the frame encoder (`prepare`),
//! then blits into its effect slot in painter order (`draw_effect`).
//! Mirrors the iced shell's `image_background.rs` with `effect == 0`:
//! full-resolution target (budget 1.0), poster texture recreated only when
//! the picture changes, premultiplied composite.
//!
//! Nomand's five effect shaders (`effect >= 1`) are a separate slice; this
//! producer covers the monet/common path exactly. All pixel treatment
//! (wash, grayscale, saturation, overlay, streaks) is the verified port in
//! `folia-visualizer`'s `monet_background.rs`; this producer is only the
//! GPU plumbing the iced shell used to provide.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_core::Theme;
use folia_shell_rune::compositor::VisualProducer;
use folia_shell_rune::warp::{self, SurfaceShared, WarpGpu};
use folia_shell_rune::shared::ShellShared;
use rune::compose::Frame;
use rune::render::EffectSite;
use rune::wgpu;

/// Default `El::effect` mark the shell reserves for the textured background.
/// Shares the latent slot: the two modes are mutually exclusive.
pub const MARK_IMAGE_BG: u32 = 3;

/// Decoded poster pixels for the textured background (CPU-painted upstream
/// equivalent: monet's 1920×1080 poster or common's blurred cover).
#[derive(Clone)]
pub struct PosterPixels {
    /// Identity of this poster (track id or painting generation) — the
    /// texture is re-uploaded only when it changes.
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

/// One frame of host input for the textured background.
pub struct ImageInput {
    pub theme: Theme,
    /// `None` paints the upstream fallback gradient (placement.w = 0).
    pub poster: Option<PosterPixels>,
    /// Drift translation/scale `[x, y, z]`; `[0, 0, 1]` when the drift is
    /// not moving (common mode, static mode, paused or drift disabled) —
    /// the host owns the `monet_background::Drift` state.
    pub drift: [f32; 3],
    /// `drift.w`: monet's tuning overlay opacity, or common's cover overlay.
    pub overlay: f32,
    /// Half-pane layout flag (monet tuning).
    pub half: bool,
    /// Half-pane horizontal offset percent (monet tuning).
    pub offset: f32,
    pub daylight: bool,
    /// Common mode uses the shader's plain-cover branch (placement.x = -1).
    pub common: bool,
    /// Nomand mode replaces the whole frame description: the paper-shader
    /// effect pipeline, the precomputed 72-vec4 Params array from the
    /// verified `nomand::uniforms` port, and the capped-resolution budget.
    pub nomand: Option<NomandInput>,
    /// Upstream VignetteOverlay — common mode only, default on.
    pub vignette: bool,
}

/// Nomand frame input — the effect pipelines (`shaders/nomand/*.wgsl`).
pub struct NomandInput {
    /// `Effect::index()` — 0=dithering 1=fluted-glass 2=paper-texture
    /// 3=halftone-dots 4=lens-distortion.
    pub effect: usize,
    /// The 72-vec4 uniform array exactly as `nomand::uniforms` produces it;
    /// the producer applies the budget-resolution overwrite per frame like
    /// the iced pass.
    pub params: [[f32; 4]; 72],
}

/// State the shell exposes to the image background producer. `None` leaves
/// the slot unpainted (a different background mode, or no background).
pub trait ImageHostState: Send + 'static {
    /// `size` is the effect slot's physical pixel size — common's poster
    /// treatment scales its blur radius with the window width.
    fn image_input(&mut self, size: [f32; 2]) -> Option<ImageInput>;

    fn image_animating(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Uniforms {
    size: [f32; 4],
    drift: [f32; 4],
    background: [f32; 4],
    primary: [f32; 4],
    accent: [f32; 4],
    placement: [f32; 4],
}

/// Visual producer rendering the textured background into one rune effect slot.
pub struct ImageProducer {
    mark: u32,
    gpu: Option<GpuState>,
    animating: AtomicBool,
    surface: Arc<SurfaceShared>,
    warp_mode: Option<Option<[(f64, f64, f64); 4]>>,
    frame_size: (u32, u32),
}

struct GpuState {
    key: u64,
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    effects: Vec<Option<wgpu::RenderPipeline>>,
    uniform_buf: wgpu::Buffer,
    sampler: wgpu::Sampler,
    noise_view: wgpu::TextureView,
    noise_sampler: wgpu::Sampler,
    layout: wgpu::BindGroupLayout,
    poster: Option<PosterTex>,
    target: Option<Target>,
    vignette_pipeline: Option<wgpu::RenderPipeline>,
    vignette_buf: Option<wgpu::Buffer>,
    vignette_bind: Option<wgpu::BindGroup>,
    vignette_layout: Option<wgpu::BindGroupLayout>,
    blit_layout: Option<Arc<wgpu::BindGroupLayout>>,
    blit: BlitGpu,
    warp: WarpGpu,
}

const EFFECT_SOURCES: [&str; 5] = [
    include_str!("../../folia-visualizer/shaders/nomand/image-dithering.wgsl"),
    include_str!("../../folia-visualizer/shaders/nomand/fluted-glass.wgsl"),
    include_str!("../../folia-visualizer/shaders/nomand/paper-texture.wgsl"),
    include_str!("../../folia-visualizer/shaders/nomand/halftone-dots.wgsl"),
    include_str!("../../folia-visualizer/shaders/nomand/lens-distortion.wgsl"),
];

struct PosterTex {
    id: u64,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

impl ImageProducer {
    pub fn new(mark: u32, surface: Arc<SurfaceShared>) -> Self {
        Self { mark, gpu: None, animating: AtomicBool::new(true), surface, warp_mode: None, frame_size: (1, 1) }
    }

    pub fn shell(surface: Arc<SurfaceShared>) -> Self {
        Self::new(MARK_IMAGE_BG, surface)
    }

    fn gpu_state(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, key: u64, format: wgpu::TextureFormat) -> &mut GpuState {
        if self.gpu.as_ref().is_none_or(|gpu| gpu.key != key || gpu.format != format) {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-image-bg"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../../folia-visualizer/shaders/backgrounds/monet.wgsl").into(),
                ),
            });
            // Sized for the nomand 72-vec4 Params array; the monet shader reads
            // only its leading 6 vec4s.
            let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("folia-image-bg-uniforms"),
                size: (72 * 16) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("folia-image-bg-sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("folia-image-bg"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-image-bg"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-image-bg"),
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
            let noise = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("paper-noise"),
                size: wgpu::Extent3d { width: 128, height: 128, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            // The repeating 128x128 paper-shader noise, same asset the iced
            // pass uploads.
            queue.write_texture(
                noise.as_image_copy(),
                include_bytes!("../../../assets/paper-shaders/noise.rgba"),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(128 * 4), rows_per_image: Some(128) },
                noise.size(),
            );
            let noise_view = noise.create_view(&Default::default());
            let noise_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("paper-noise-sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                ..Default::default()
            });
            self.gpu = Some(GpuState {
                key,
                format,
                pipeline,
                effects: (0..5).map(|_| None).collect(),
                uniform_buf,
                sampler,
                noise_view,
                noise_sampler,
                layout,
                poster: None,
                target: None,
                vignette_pipeline: None,
                vignette_buf: None,
                vignette_bind: None,
                vignette_layout: None,
                blit_layout: None,
                blit: BlitGpu::default(),
                warp: WarpGpu::default(),
            });
        }
        self.gpu.as_mut().expect("gpu state initialized")
    }
}

impl Default for ImageProducer {
    fn default() -> Self {
        Self::shell(std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default()))
    }
}

impl<S> VisualProducer<S> for ImageProducer
where
    S: ImageHostState,
{
    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
    }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {
        self.animating.store(frame.rt.state.image_animating(), Ordering::Release);
        let Some((rect, scale, opacity)) = frame
            .rt
            .effect_slot(self.mark)
            .map(|slot| (slot.rect, slot.scale.max(0.001), slot.opacity.clamp(0.0, 1.0)))
        else {
            return;
        };
        // Logical (CSS) size: the iced shell feeds logical bounds into
        // nomand::uniforms and the common poster paint — the budget overwrite
        // in target() carries the logical-to-physical ratio.
        // Scene-surface warp: same contract as the visualizer producer.
        let active = self.surface.active();
        let quad = self.surface.quad();
        self.warp_mode = if active { Some(quad) } else { None };
        self.frame_size = (frame.size.0, frame.size.1);
        let warping = matches!(self.warp_mode, Some(Some(_)));
        let slot_size = if warping {
            let w = (frame.size.0 as f32 / scale).max(1.0);
            [w, (w / warp::SCREEN_ASPECT as f32).max(1.0)]
        } else {
            [(rect[2] / scale).max(1.0), (rect[3] / scale).max(1.0)]
        };
        let Some(input) = frame.rt.state.image_input(slot_size) else { return };

        // Budget truth (`image_background.rs` target()): the monet/common path
        // renders at full resolution; the nomand effect shaders cap at ~1080p
        // of work and upscale.
        let (full_w, full_h) = if warping {
            let size = warp::surface_size(frame.size.0);
            (size[0], size[1])
        } else {
            ((rect[2] * scale).round().max(1.0) as u32, (rect[3] * scale).round().max(1.0) as u32)
        };
        let (width, height) = if input.nomand.is_some() {
            let budget = ((1920.0 * 1080.0) / (full_w as f32 * full_h as f32).max(1.0)).sqrt().min(1.0);
            ((full_w as f32 * budget).ceil().max(1.0) as u32, (full_h as f32 * budget).ceil().max(1.0) as u32)
        } else {
            (full_w, full_h)
        };

        let rgb = |rgb: folia_core::Rgb| {
            [f32::from(rgb.r) / 255.0, f32::from(rgb.g) / 255.0, f32::from(rgb.b) / 255.0, 1.0]
        };
        // The written uniform bytes: monet's 6-vec4 struct or nomand's 72-vec4
        // Params with the budget-resolution overwrite (`target()` in the iced
        // pass: [1][0] = width ratio, [0][0]/[0][1] = target dims).
        let uniform_bytes: Vec<u8> = if let Some(nomand) = &input.nomand {
            let mut params = nomand.params;
            params[1][0] = width as f32 / params[0][0].max(1.0);
            params[0][0] = width as f32;
            params[0][1] = height as f32;
            bytemuck::cast_slice(&params).to_vec()
        } else {
            // Upstream hardcodes the poster logical size 1920x1080
            // (`image_background.rs` Layer::draw): monet posters are always
            // painted at exactly that size, and common posters are pre-cropped
            // to the window aspect so the crop is ~1.
            let uniforms = Uniforms {
                size: [width as f32 / scale, height as f32 / scale, 1920.0, 1080.0],
                drift: [input.drift[0], input.drift[1], input.drift[2], input.overlay.clamp(0.0, 1.0)],
                background: rgb(input.theme.background),
                primary: rgb(input.theme.primary),
                accent: rgb(input.theme.accent),
                placement: [
                    if input.common { -1.0 } else { f32::from(input.half) },
                    input.offset,
                    f32::from(input.daylight),
                    f32::from(input.poster.is_some()),
                ],
            };
            bytemuck::bytes_of(&uniforms).to_vec()
        };

        let key = frame.device_key().as_u64();
        let warp_quad = match self.warp_mode {
            Some(Some(quad)) => Some(quad),
            _ => None,
        };
        let gpu = self.gpu_state(frame.device, frame.queue, key, frame.format);

        // Upload the poster only when it changes (the iced pass compares
        // picture ids the same way).
        if let Some(poster) = &input.poster {
            if gpu.poster.as_ref().is_none_or(|held| held.id != poster.id) {
                gpu.poster = Some(PosterTex::new(frame.device, frame.queue, poster, &gpu.layout, &gpu.uniform_buf, &gpu.sampler, &gpu.noise_view, &gpu.noise_sampler));
            }
        } else {
            // Keep a 1×1 transparent poster so the bind group is always valid;
            // placement.w = 0 makes the shader ignore it.
            if gpu.poster.as_ref().is_none_or(|held| held.id != 0) {
                let blank = PosterPixels { id: 0, width: 1, height: 1, rgba: Arc::from(&[0u8, 0, 0, 0][..]) };
                gpu.poster = Some(PosterTex::new(frame.device, frame.queue, &blank, &gpu.layout, &gpu.uniform_buf, &gpu.sampler, &gpu.noise_view, &gpu.noise_sampler));
            }
        }

        gpu.ensure_target(frame.device, frame.format, [width, height]);
        frame.queue.write_buffer(&gpu.uniform_buf, 0, &uniform_bytes);

        // The nomand effect pipelines are created lazily per effect, reusing
        // the shader module for both stages exactly like the iced pass
        // (vertex "vs", fragment "main").
        let effect_index = input.nomand.as_ref().map(|nomand| nomand.effect.min(4));
        if let Some(index) = effect_index {
            if gpu.effects[index].is_none() {
                let shader = frame.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("folia-image-bg-effect"),
                    source: wgpu::ShaderSource::Wgsl(EFFECT_SOURCES[index].into()),
                });
                let pipeline_layout = frame.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("folia-image-bg-effect"),
                    bind_group_layouts: &[Some(&gpu.layout)],
                    immediate_size: 0,
                });
                gpu.effects[index] = Some(frame.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("folia-image-bg-effect"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("main"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: frame.format,
                            blend: Some(wgpu::BlendState::REPLACE),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                }));
            }
        }

        if let (Some(target), Some(poster)) = (&gpu.target, &gpu.poster) {
            let mut pass = frame.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-image-bg"),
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
            match effect_index.and_then(|index| gpu.effects[index].as_ref()) {
                Some(pipeline) => pass.set_pipeline(pipeline),
                None => pass.set_pipeline(&gpu.pipeline),
            }
            pass.set_bind_group(0, &poster.bind, &[]);
            pass.draw(0..3, 0..1);
            if input.vignette {
                if gpu.vignette_pipeline.is_none() {
                    let shader = frame.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("folia-image-bg-vignette"),
                        source: wgpu::ShaderSource::Wgsl(VIGNETTE_WGSL.into()),
                    });
                    let layout = frame.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("folia-image-bg-vignette"),
                        entries: &[wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        }],
                    });
                    let pipeline_layout = frame.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("folia-image-bg-vignette"),
                        bind_group_layouts: &[Some(&layout)],
                        immediate_size: 0,
                    });
                    gpu.vignette_pipeline = Some(frame.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("folia-image-bg-vignette"),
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
                                format: frame.format,
                                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                        }),
                        primitive: wgpu::PrimitiveState::default(),
                        depth_stencil: None,
                        multisample: wgpu::MultisampleState::default(),
                        multiview_mask: None,
                        cache: None,
                    }));
                    gpu.vignette_buf = Some(frame.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("folia-image-bg-vignette"),
                        size: 16,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }));
                    gpu.vignette_layout = Some(layout);
                }
                if let (Some(pipeline), Some(buf), Some(layout)) =
                    (&gpu.vignette_pipeline, &gpu.vignette_buf, &gpu.vignette_layout)
                {
                    if gpu.vignette_bind.is_none() {
                        gpu.vignette_bind = Some(frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("folia-image-bg-vignette"),
                            layout,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: buf.as_entire_binding(),
                            }],
                        }));
                    }
                    frame.queue.write_buffer(buf, 0, bytemuck::bytes_of(&[width as f32, height as f32, 0.0, 0.0]));
                    if let Some(bind) = &gpu.vignette_bind {
                        pass.set_pipeline(pipeline);
                        pass.set_bind_group(0, bind, &[]);
                        pass.draw(0..3, 0..1);
                    }
                }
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

impl PosterTex {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        poster: &PosterPixels,
        layout: &wgpu::BindGroupLayout,
        uniform_buf: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        noise_view: &wgpu::TextureView,
        noise_sampler: &wgpu::Sampler,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-image-bg-poster"),
            size: wgpu::Extent3d {
                width: poster.width.max(1),
                height: poster.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            &poster.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(poster.width.max(1) * 4),
                rows_per_image: Some(poster.height.max(1)),
            },
            texture.size(),
        );
        let view = texture.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-image-bg-poster"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(noise_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(noise_sampler) },
            ],
        });
        Self { id: poster.id, texture, view, bind }
    }
}

// ---------------------------------------------------------------------------
// Private full-resolution target + premultiplied blit, same shape as the
// latent producer's.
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
            label: Some("folia-image-bg-target"),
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
            label: Some("folia-image-bg-target"),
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
            label: Some("folia-image-bg-target-uniforms"),
            size: folia_shell_rune::warp::WARP_UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-image-bg-target-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-image-bg-target-bind"),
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
                label: Some("folia-image-bg-blit"),
                source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-image-bg-blit"),
                bind_group_layouts: &[Some(bind_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-image-bg-blit"),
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
    fn monet_shader_is_valid_wgsl() {
        naga::front::wgsl::parse_str(include_str!("../../folia-visualizer/shaders/backgrounds/monet.wgsl"))
            .expect("monet WGSL parses");
    }

    #[test]
    #[test]
    fn vignette_shader_is_valid_wgsl() {
        naga::front::wgsl::parse_str(super::VIGNETTE_WGSL).expect("vignette WGSL parses");
    }

    fn blit_shader_is_valid_wgsl() {
        naga::front::wgsl::parse_str(super::BLIT_WGSL).expect("blit WGSL parses");
    }
}

/// `radial-gradient(circle, transparent 40%, rgba(0,0,0,0.6) 100%)` at
/// farthest-corner — upstream GeometricBackground's VignetteOverlay, exact.
const VIGNETTE_WGSL: &str = "
struct VU { res: vec2f, pad: vec2f };
@group(0) @binding(0) var<uniform> u: VU;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    var pos = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(pos[i], 0.0, 1.0);
}
@fragment fn fs(@builtin(position) coord: vec4f) -> @location(0) vec4f {
    let center = u.res * 0.5;
    let radius = length(u.res) * 0.5;
    let dist = distance(coord.xy, center);
    let t = clamp((dist - radius * 0.4) / (radius * 0.6), 0.0, 1.0);
    return vec4f(0.0, 0.0, 0.0, t * 0.6);
}
";
