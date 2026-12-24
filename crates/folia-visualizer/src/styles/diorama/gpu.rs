// The diorama GPU renderer: the point-cloud tunnel and formation clouds as instanced
// billboard quads through two passes sharing one shader — the additive glow halo first
// (renderOrder 3), then the opaque contrast discs (renderOrder 4), matching the original.
// wgpu has no point sprites, so each particle is a quad billboarded in view space; the
// shader converts the original's projected-pixel size clamp back into the world extent, so
// the billboards are exactly gl_PointSize-sized. No depth writes anywhere (the original's
// materials are all depthWrite:false); text planes will introduce the depth buffer when they
// land — see the porting doc.

use std::sync::Arc;
use std::sync::Weak;
use std::sync::atomic::AtomicBool;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::primitive::CorePrimitive as ShaderPrimitive;

use super::math3d::Mat4;
use super::particle_model::{ParticleGeometry, RIPPLE_COUNT};

pub const SHADER: &str = include_str!("../../../shaders/diorama/particle.wgsl");
pub const TEXT_SHADER: &str = include_str!("../../../shaders/diorama/text.wgsl");

/// Floats per text-quad instance: center(3) right(3) up(3) uv(4) color_base(4) color_glow(4)
/// additive_crisp(1).
const TEXT_INSTANCE_FLOATS: usize = 22;
const MAX_TEXT_QUADS: usize = 512;
/// Coverage atlases. Every bitmap shares one height (the fixed 1.4em band), so packing is
/// a fixed-height shelf; width is the only variable. The base atlas is wide because whole
/// lines rasterize long; the glow lives at half resolution by construction.
const BASE_ATLAS_W: u32 = 4096;
const BASE_ATLAS_H: u32 = 1024;
const GLOW_ATLAS_W: u32 = 2048;
const GLOW_ATLAS_H: u32 = 512;
const TEXT_UNIFORM_SIZE: usize = 160;

/// Floats per particle instance: position(3) normal(3) anchor(3) scale(3) phase(1) style(3)
/// wave(2), tightly packed — the shared buffer layout the WGSL reads.
pub const INSTANCE_FLOATS: usize = 18;
const MAX_PARTICLES: usize = 200_000;

/// One frame of input.
pub struct Frame {
    /// The deterministic point buffer for the active mode. Cached by `generation` — rebuilt
    /// only when the window slides or density changes.
    pub geometry: Arc<ParticleGeometry>,
    pub generation: u64,
    /// wgpu-clip-space view and projection matrices.
    pub view: Mat4,
    pub proj: Mat4,
    pub camera_pos: [f32; 3],
    /// The field driver's per-frame dynamics.
    pub time: f32,
    pub corridor: f32,
    pub amplitude: f32,
    pub max_swell: f32,
    pub wave_number_max: f32,
    pub detail: f32,
    pub offset_gain: f32,
    pub formation: f32,
    pub scatter: f32,
    pub pulse: f32,
    pub spectral_centroid: f32,
    pub size_base: f32,
    pub size_gain: f32,
    /// Point-cloud aura strength and toggle — independent of the lyric sung glow.
    pub particle_glow_intensity: f32,
    pub particle_glow_enabled: bool,
    /// Background motes: drift wall time, world size and opacity (already audio-driven).
    pub mote_time: f32,
    pub mote_size: f32,
    pub mote_alpha: f32,
    /// Contrast-adapted theme colours, linear space.
    pub primary: [f32; 3],
    pub accent: [f32; 3],
    pub secondary: [f32; 3],
    /// Live ripple pool: vec4 per source/shape.
    pub ripple_sources: [f32; RIPPLE_COUNT * 4],
    pub ripple_shapes: [f32; RIPPLE_COUNT * 4],
    /// Clear colour — the scene's fog/background tone. Doubles as the fog colour: the
    /// tunnel's haze IS the background.
    pub clear: [f32; 4],
    /// Fog near/far distances for the text planes.
    pub fog: [f32; 2],
    /// This frame's lyric text quads — the emit layer's output, sorted by the gpu layer
    /// into painter's order before upload.
    pub text_quads: Vec<super::emit::QuadDesc>,
}

pub struct Primitive {
    pub frame: Frame,
    pub owner: Weak<AtomicBool>,
}

impl std::fmt::Debug for Primitive {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Primitive").finish_non_exhaustive()
    }
}

impl ShaderPrimitive for Primitive {
    type Pipeline = DioramaGpu;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &vcore::primitive::Viewport,
    ) {
        let key = self.owner.as_ptr() as usize;
        let scale = viewport.scale_factor();
        let Some(renderer) = pipeline.slot(key, self.owner.clone(), device, queue) else { return };
        renderer.prepare(device, queue, &self.frame, [bounds.width, bounds.height], scale);
    }

    fn draw(&self, _pipeline: &Self::Pipeline, _pass: &mut wgpu::RenderPass<'_>) -> bool {
        false
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let key = self.owner.as_ptr() as usize;
        if let Some(renderer) = pipeline.renderer(key) {
            renderer.render(encoder, target, [clip_bounds.x, clip_bounds.y, clip_bounds.width, clip_bounds.height]);
        }
    }
}

pub struct DioramaGpu {
    slots: Vec<SceneSlot>,
    format: wgpu::TextureFormat,
}

struct SceneSlot {
    key: usize,
    owner: Weak<AtomicBool>,
    renderer: folia_render::Prepared<Renderer>,
}

impl DioramaGpu {
    fn slot(
        &mut self,
        key: usize,
        owner: Weak<AtomicBool>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<&mut Renderer> {
        if let Some(index) = self.slots.iter().position(|slot| slot.key == key) {
            self.slots[index].owner = owner;
            return self.slots[index].renderer.poll();
        }
        let (device, queue, format) = (device.clone(), queue.clone(), self.format);
        let renderer = folia_render::Prepared::new(owner.clone(), move || Renderer::new(&device, &queue, format));
        self.slots.push(SceneSlot { key, owner, renderer });
        let index = self.slots.len() - 1;
        self.slots[index].renderer.poll()
    }

    fn renderer(&self, key: usize) -> Option<&Renderer> {
        self.slots.iter().find(|slot| slot.key == key).and_then(|slot| slot.renderer.get())
    }
}

impl vcore::CorePipeline for DioramaGpu {
    fn new(_device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self { slots: Vec::new(), format }
    }

    fn trim(&mut self) {
        self.slots.retain(|slot| slot.owner.strong_count() > 0);
    }
}

// ─── Uniform packing — the exact WGSL struct layout, everything vec4-aligned ──

const UNIFORM_SIZE: usize = 560;

fn pack_uniforms(frame: &Frame, viewport_height: f32, glow_pass: f32) -> [u8; UNIFORM_SIZE] {
    fn write_f32(bytes: &mut [u8], offset: usize, value: f32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn write_vec3(bytes: &mut [u8], offset: usize, v: [f32; 3]) {
        for (i, c) in v.iter().enumerate() {
            write_f32(bytes, offset + i * 4, *c);
        }
    }
    let mut bytes = [0u8; UNIFORM_SIZE];
    macro_rules! w32 {
        ($offset:expr, $value:expr) => {
            write_f32(&mut bytes, $offset, $value)
        };
    }
    macro_rules! wv3 {
        ($offset:expr, $value:expr) => {
            write_vec3(&mut bytes, $offset, $value)
        };
    }
    // view / proj: column-major mat4s at 0 and 64.
    for (i, c) in frame.view.0.iter().enumerate() {
        w32!(i * 4, *c);
    }
    for (i, c) in frame.proj.0.iter().enumerate() {
        w32!(64 + i * 4, *c);
    }
    wv3!(128, frame.camera_pos);
    // params: time, corridor, amplitude, max_swell
    w32!(144, frame.time);
    w32!(148, frame.corridor);
    w32!(152, frame.amplitude);
    w32!(156, frame.max_swell);
    // params2: wave_number_max, detail, offset_gain, flow
    w32!(160, frame.wave_number_max);
    w32!(164, frame.detail);
    w32!(168, frame.offset_gain);
    w32!(172, frame.corridor); // flow = 1 in corridor mode, 0 otherwise
    // params3: formation, scatter, pulse, spectral_centroid
    w32!(176, frame.formation);
    w32!(180, frame.scatter);
    w32!(184, frame.pulse);
    w32!(188, frame.spectral_centroid);
    // params4: viewport_height, size_base, size_gain, glow
    w32!(192, viewport_height);
    w32!(196, frame.size_base);
    w32!(200, frame.size_gain);
    w32!(204, frame.particle_glow_intensity);
    // params5: glow pass plus the background-mote uniforms.
    w32!(208, glow_pass);
    w32!(212, frame.mote_time);
    w32!(216, frame.mote_size);
    w32!(220, frame.mote_alpha);
    // colours
    wv3!(224, frame.primary);
    wv3!(240, frame.accent);
    wv3!(256, frame.secondary);
    // ripple arrays
    for (i, c) in frame.ripple_sources.iter().enumerate() {
        w32!(272 + i * 4, *c);
    }
    for (i, c) in frame.ripple_shapes.iter().enumerate() {
        w32!(272 + RIPPLE_COUNT * 16 + i * 4, *c);
    }
    bytes
}

// ─── The renderer ───────────────────────────────────────────────────────────

pub struct Renderer {
    contrast_pipeline: wgpu::RenderPipeline,
    glow_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    uniform_buffers: [wgpu::Buffer; 2],
    quad_buffer: wgpu::Buffer,
    instance_buffer: wgpu::Buffer,
    bind_groups: [wgpu::BindGroup; 2],
    instance_count: usize,
    cached_generation: u64,
    clear: [f32; 4],
    glow_enabled: bool,
    // ─── Text planes ───
    text_base_pipeline: wgpu::RenderPipeline,
    text_glow_pipeline: wgpu::RenderPipeline,
    text_uniform_buffers: [wgpu::Buffer; 2],
    text_bind_groups: [wgpu::BindGroup; 2],
    text_instance_buffer: wgpu::Buffer,
    text_instance_count: usize,
    base_atlas: wgpu::Texture,
    glow_atlas: wgpu::Texture,
    /// Atlas contents: raster identity (Arc pointer) → uv rect, plus the pack cursor.
    atlas_entries: std::collections::HashMap<usize, [f32; 4]>,
    atlas_cursor: [u32; 2],
    atlas_row_height: u32,
}

fn alpha_blend() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn additive_premultiplied() -> wgpu::BlendState {
    // The glow fragment writes premultiplied colour (color * alpha), so the blend is a pure add.
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

impl Renderer {
    pub fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("diorama-particle"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("diorama-uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(UNIFORM_SIZE as u64),
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("diorama-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        // Quad corners: 6 vertices of a triangle-list quad in [-1, 1].
        let corner_vertex = wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            }],
        };
        // Instance attributes: the shared 18-float particle layout.
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: (INSTANCE_FLOATS * 4) as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 24, shader_location: 3 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 36, shader_location: 4 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 48, shader_location: 5 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 52, shader_location: 6 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 64, shader_location: 7 },
            ],
        };

        let make_pipeline = |blend: wgpu::BlendState, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(corner_vertex.clone()), Some(instance_layout.clone())],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let contrast_pipeline = make_pipeline(alpha_blend(), "diorama-contrast");
        let glow_pipeline = make_pipeline(additive_premultiplied(), "diorama-glow");

        let uniform_buffers = [
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("diorama-uniform-contrast"),
                size: UNIFORM_SIZE as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("diorama-uniform-glow"),
                size: UNIFORM_SIZE as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        ];
        let bind_groups = [
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("diorama-bind-contrast"),
                layout: &bind_group_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buffers[0].as_entire_binding() }],
            }),
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("diorama-bind-glow"),
                layout: &bind_group_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buffers[1].as_entire_binding() }],
            }),
        ];

        let corners: [f32; 12] = [-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
        let quad_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("diorama-quad"),
            size: (corners.len() * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("diorama-instances"),
            size: (MAX_PARTICLES * INSTANCE_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // ─── Text planes: one shader, two passes (additive halo under alpha glyphs) ───
        let text_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("diorama-text"),
            source: wgpu::ShaderSource::Wgsl(TEXT_SHADER.into()),
        });
        let text_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("diorama-text-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(TEXT_UNIFORM_SIZE as u64),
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let text_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("diorama-text-pipeline-layout"),
            bind_group_layouts: &[Some(&text_bind_layout)],
            immediate_size: 0,
        });
        let text_instance_layout = wgpu::VertexBufferLayout {
            array_stride: (TEXT_INSTANCE_FLOATS * 4) as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 24, shader_location: 3 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 36, shader_location: 4 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 52, shader_location: 5 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 68, shader_location: 6 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 84, shader_location: 7 },
            ],
        };
        let make_text_pipeline = |blend: wgpu::BlendState, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&text_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &text_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(corner_vertex.clone()), Some(text_instance_layout.clone())],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &text_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let text_glow_pipeline = make_text_pipeline(additive_premultiplied(), "diorama-text-glow");
        let text_base_pipeline = make_text_pipeline(alpha_blend(), "diorama-text-base");

        let base_atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("diorama-base-atlas"),
            size: wgpu::Extent3d { width: BASE_ATLAS_W, height: BASE_ATLAS_H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let glow_atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("diorama-glow-atlas"),
            size: wgpu::Extent3d { width: GLOW_ATLAS_W, height: GLOW_ATLAS_H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let base_view = base_atlas.create_view(&Default::default());
        let glow_view = glow_atlas.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("diorama-text-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let text_uniform_buffers = [
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("diorama-text-uniform-base"),
                size: TEXT_UNIFORM_SIZE as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("diorama-text-uniform-glow"),
                size: TEXT_UNIFORM_SIZE as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        ];
        let make_text_bind = |index: usize| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("diorama-text-bind"),
                layout: &text_bind_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: text_uniform_buffers[index].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&base_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&glow_view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            })
        };
        let text_bind_groups = [make_text_bind(0), make_text_bind(1)];
        let text_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("diorama-text-instances"),
            size: (MAX_TEXT_QUADS * TEXT_INSTANCE_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let renderer = Renderer {
            contrast_pipeline,
            glow_pipeline,
            bind_group_layout,
            uniform_buffers,
            quad_buffer,
            instance_buffer,
            bind_groups,
            instance_count: 0,
            cached_generation: 0,
            clear: [0.0; 4],
            glow_enabled: true,
            text_base_pipeline,
            text_glow_pipeline,
            text_uniform_buffers,
            text_bind_groups,
            text_instance_buffer,
            text_instance_count: 0,
            base_atlas,
            glow_atlas,
            atlas_entries: std::collections::HashMap::new(),
            atlas_cursor: [0, 0],
            atlas_row_height: 0,
        };
        let _ = &renderer.bind_group_layout;
        renderer
    }

    pub fn prepare(
        &mut self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
        bounds: [f32; 2],
        scale: f32,
    ) {
        // Upload the deterministic point buffer only when it actually changed — the window
        // slides line by line, not per frame.
        if frame.generation != self.cached_generation {
            let count = frame.geometry.point_count.min(MAX_PARTICLES);
            let mut interleaved = vec![0f32; count * INSTANCE_FLOATS];
            for i in 0..count {
                let base = i * INSTANCE_FLOATS;
                interleaved[base..base + 3].copy_from_slice(&frame.geometry.positions[i * 3..i * 3 + 3]);
                interleaved[base + 3..base + 6].copy_from_slice(&frame.geometry.normals[i * 3..i * 3 + 3]);
                interleaved[base + 6..base + 9].copy_from_slice(&frame.geometry.anchors[i * 3..i * 3 + 3]);
                interleaved[base + 9..base + 12].copy_from_slice(&frame.geometry.scales[i * 3..i * 3 + 3]);
                interleaved[base + 12] = frame.geometry.phases[i];
                interleaved[base + 13..base + 16].copy_from_slice(&frame.geometry.styles[i * 3..i * 3 + 3]);
                interleaved[base + 16..base + 18].copy_from_slice(&frame.geometry.waves[i * 2..i * 2 + 2]);
            }
            queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(&interleaved));
            self.instance_count = count;
            self.cached_generation = frame.generation;
        }
        let corners: [f32; 12] = [-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
        queue.write_buffer(&self.quad_buffer, 0, bytemuck::cast_slice(&corners));
        let viewport_height = (bounds[1] * scale) as f32;
        queue.write_buffer(&self.uniform_buffers[0], 0, &pack_uniforms(frame, viewport_height, 0.0));
        queue.write_buffer(&self.uniform_buffers[1], 0, &pack_uniforms(frame, viewport_height, 1.0));
        self.clear = frame.clear;
        self.glow_enabled = frame.particle_glow_enabled;
        self.prepare_text(queue, frame);
    }

    /// Pack the frame's text rasters into the coverage atlases and upload the per-frame
    /// quad instances in painter's order. The atlas repacks wholesale only when the raster
    /// set changes — window slides are line-by-line, so most frames upload instances only.
    fn prepare_text(&mut self, queue: &wgpu::Queue, frame: &Frame) {
        use std::sync::Arc;
        // Unique rasters keyed by their Arc identity — stable because the emit cache
        // keeps them alive across frames.
        let mut rasters: Vec<(usize, Arc<super::text::UnitRaster>)> = Vec::new();
        for quad in &frame.text_quads {
            let key = Arc::as_ptr(&quad.raster) as usize;
            if !rasters.iter().any(|(k, _)| *k == key) {
                rasters.push((key, quad.raster.clone()));
            }
        }
        // Height-descending: unit rasters (glow-padded, tall) and line rasters (small pad)
        // differ in height, so rows must form at the row's own tallest bitmap — a fixed
        // row height from the first-packed bitmap overlaps the taller neighbours into the
        // next row and the glyphs shatter into fragments.
        rasters.sort_by_key(|(k, r)| (std::cmp::Reverse(r.height), *k));
        let needs_repack = rasters.len() != self.atlas_entries.len()
            || rasters.iter().any(|(k, _)| !self.atlas_entries.contains_key(k));
        if needs_repack && !rasters.is_empty() {
            self.atlas_entries.clear();
            self.atlas_cursor = [0, 0];
            self.atlas_row_height = 0;
            for (key, raster) in &rasters {
                if raster.width == 0 || raster.height == 0 || raster.width > BASE_ATLAS_W {
                    continue;
                }
                let (mut x, mut y) = (self.atlas_cursor[0], self.atlas_cursor[1]);
                if self.atlas_row_height == 0 {
                    self.atlas_row_height = raster.height;
                }
                if x + raster.width > BASE_ATLAS_W {
                    x = 0;
                    y += self.atlas_row_height;
                    // The new row's height is its own first bitmap's — sorted order keeps
                    // rows near-uniform without wasting the line bitmaps' smaller pad.
                    self.atlas_row_height = raster.height;
                }
                if y + raster.height > BASE_ATLAS_H {
                    continue; // Atlas full — the window is bounded so this is a bug guard.
                }
                upload_r8(queue, &self.base_atlas, x, y, raster.width, raster.height, &raster.base);
                if !raster.glow.is_empty() && raster.glow_width > 0 {
                    upload_r8(
                        queue,
                        &self.glow_atlas,
                        x / 2,
                        y / 2,
                        raster.glow_width,
                        raster.glow_height,
                        &raster.glow,
                    );
                }
                let uv = [
                    x as f32 / BASE_ATLAS_W as f32,
                    y as f32 / BASE_ATLAS_H as f32,
                    raster.width as f32 / BASE_ATLAS_W as f32,
                    raster.height as f32 / BASE_ATLAS_H as f32,
                ];
                self.atlas_entries.insert(*key, uv);
                self.atlas_cursor = [x + raster.width, y];
            }
        }
        // Painter's order: farthest first. No depth buffer anywhere in this scene.
        let mut order: Vec<&super::emit::QuadDesc> = frame.text_quads.iter().collect();
        order.sort_by(|a, b| b.distance.partial_cmp(&a.distance).unwrap_or(std::cmp::Ordering::Equal));
        let mut instances = Vec::with_capacity(order.len().min(MAX_TEXT_QUADS) * TEXT_INSTANCE_FLOATS);
        let mut count = 0usize;
        for quad in order {
            if count >= MAX_TEXT_QUADS {
                break;
            }
            let key = Arc::as_ptr(&quad.raster) as usize;
            let Some(uv) = self.atlas_entries.get(&key) else { continue };
            instances.extend_from_slice(&quad.center);
            instances.extend_from_slice(&quad.right);
            instances.extend_from_slice(&quad.up);
            instances.extend_from_slice(uv);
            instances.extend_from_slice(&quad.color_base);
            instances.extend_from_slice(&quad.color_glow);
            instances.push(if quad.additive_crisp { 1.0 } else { 0.0 });
            count += 1;
        }
        if count > 0 {
            queue.write_buffer(&self.text_instance_buffer, 0, bytemuck::cast_slice(&instances));
        }
        self.text_instance_count = count;
        // Text uniforms: view/proj shared with the particles, fog from the frame.
        for (index, pass_flag) in [(0usize, 0.0f32), (1usize, 1.0f32)] {
            let mut bytes = [0u8; TEXT_UNIFORM_SIZE];
            for (i, c) in frame.view.0.iter().enumerate() {
                bytes[i * 4..i * 4 + 4].copy_from_slice(&c.to_le_bytes());
            }
            for (i, c) in frame.proj.0.iter().enumerate() {
                bytes[64 + i * 4..64 + i * 4 + 4].copy_from_slice(&c.to_le_bytes());
            }
            bytes[128..132].copy_from_slice(&pass_flag.to_le_bytes());
            bytes[132..136].copy_from_slice(&frame.fog[0].to_le_bytes());
            bytes[136..140].copy_from_slice(&frame.fog[1].to_le_bytes());
            for i in 0..4 {
                bytes[144 + i * 4..148 + i * 4].copy_from_slice(&frame.clear[i].to_le_bytes());
            }
            queue.write_buffer(&self.text_uniform_buffers[index], 0, &bytes);
        }
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, clip: [u32; 4]) {
        if self.instance_count == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("diorama-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: self.clear[0] as f64,
                        g: self.clear[1] as f64,
                        b: self.clear[2] as f64,
                        a: self.clear[3] as f64,
                    }),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
        pass.set_vertex_buffer(0, self.quad_buffer.slice(..));
        pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
        // Glow first (renderOrder 3), then the contrast discs (renderOrder 4) — additive
        // underneath, legible discs on top, exactly the original's draw order.
        if self.glow_enabled {
            pass.set_pipeline(&self.glow_pipeline);
            pass.set_bind_group(0, &self.bind_groups[1], &[]);
            pass.draw(0..6, 0..self.instance_count as u32);
        }
        pass.set_pipeline(&self.contrast_pipeline);
        pass.set_bind_group(0, &self.bind_groups[0], &[]);
        pass.draw(0..6, 0..self.instance_count as u32);
        // Text planes after the particles — the lyrics read over the tunnel. Halo first
        // (additive), crisp glyphs on top (alpha), same two-act order as the points.
        if self.text_instance_count > 0 {
            pass.set_vertex_buffer(1, self.text_instance_buffer.slice(..));
            pass.set_pipeline(&self.text_glow_pipeline);
            pass.set_bind_group(0, &self.text_bind_groups[1], &[]);
            pass.draw(0..6, 0..self.text_instance_count as u32);
            pass.set_pipeline(&self.text_base_pipeline);
            pass.set_bind_group(0, &self.text_bind_groups[0], &[]);
            pass.draw(0..6, 0..self.text_instance_count as u32);
        }
    }
}

/// Upload one coverage bitmap into an atlas region. Rows are padded to wgpu's 256-byte
/// copy stride — atlas writes are rare (window slides), so the staging copy is cheap.
fn upload_r8(queue: &wgpu::Queue, texture: &wgpu::Texture, x: u32, y: u32, width: u32, height: u32, pixels: &[u8]) {
    if width == 0 || height == 0 || pixels.len() < (width * height) as usize {
        return;
    }
    let stride = (width as usize + 255) & !255;
    let mut padded = vec![0u8; stride * height as usize];
    for row in 0..height as usize {
        let src_start = row * width as usize;
        padded[row * stride..row * stride + width as usize]
            .copy_from_slice(&pixels[src_start..src_start + width as usize]);
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        &padded,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride as u32), rows_per_image: Some(height) },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::diorama::camera_path::DioramaVec;
    use crate::styles::diorama::math3d::Mat4;
    use crate::styles::diorama::motes::{CORRIDOR_RADIUS, build_corridor_window};
    use crate::styles::diorama::particle_model::build_corridor_geometry;
    use crate::styles::diorama::sequencer::Sequencer;
    use folia_core::Line;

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

    fn lines(count: usize) -> Vec<Line> {
        (0..count)
            .map(|i| Line {
                text: format!("l{i}"),
                start: i as f64 * 3.0,
                end: i as f64 * 3.0 + 2.5,
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn corridor_particles_render_through_the_real_pipeline() {
        let _gpu_serial = crate::gpu_test_lock();
        let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
            eprintln!("no GPU available; skipping");
            return;
        };
        let (device, queue) = (&device, &queue);
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = Renderer::new(device, queue, format);

        // A real corridor buffer, camera trailing line 1 down the tunnel.
        let mut seq = Sequencer::new();
        seq.append("gpu-test", lines(6), 0, DioramaVec::default());
        let spans = build_corridor_window(&seq, 1, 2, 5);
        let geometry = Arc::new(build_corridor_geometry(&spans, 384, CORRIDOR_RADIUS));
        let frame_z = -8.0;
        let frame = Frame {
            geometry: geometry.clone(),
            generation: 1,
            view: Mat4::view(DioramaVec { x: 0.0, y: 0.5, z: 5.0 }, [0.0, 0.0, 0.0, 1.0]),
            proj: Mat4::perspective(55.0, 1.6, 0.1, 200.0),
            camera_pos: [0.0, 0.5, 5.0],
            time: 1.0,
            corridor: 1.0,
            amplitude: 0.2,
            max_swell: 0.38,
            wave_number_max: 8.0,
            detail: 0.0,
            offset_gain: 0.0,
            formation: 1.0,
            scatter: 6.0,
            pulse: 1.0,
            spectral_centroid: 0.5,
            size_base: 0.072,
            size_gain: 0.34,
            particle_glow_intensity: 0.7,
            particle_glow_enabled: true,
            mote_time: 0.0,
            mote_size: 0.03,
            mote_alpha: 0.0,
            primary: [0.9, 0.6, 0.3],
            accent: [0.4, 0.8, 0.9],
            secondary: [0.9, 0.4, 0.6],
            ripple_sources: [0.0; RIPPLE_COUNT * 4],
            ripple_shapes: [0.0; RIPPLE_COUNT * 4],
            clear: [0.02, 0.02, 0.05, 1.0],
            fog: [12.0, 30.0],
            text_quads: Vec::new(),
        };
        let _ = frame_z;

        let size = 512u32;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("diorama-test-target"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
        renderer.prepare(device, queue, &frame, [size as f32, size as f32], 1.0);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.render(&mut encoder, &target, [0, 0, size, size]);

        // Read back and verify real geometry landed: the clear colour must not be alone.
        let bytes_per_row = size * 4;
        let padded = (bytes_per_row + 255) / 256 * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("diorama-readback"),
            size: (padded * size) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(size),
                },
            },
            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let mapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = mapped.clone();
        slice.map_async(wgpu::MapMode::Read, move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        for _ in 0..10_000 {
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            if mapped.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(mapped.load(std::sync::atomic::Ordering::SeqCst), "readback mapped");
        let data = slice.get_mapped_range().expect("mapped buffer");
        let mut non_background = 0usize;
        let bg = [5u8, 5, 13]; // roughly the clear colour in sRGB
        for row in 0..size {
            for col in 0..size {
                let offset = (row * padded + col * 4) as usize;
                let px = [data[offset], data[offset + 1], data[offset + 2]];
                let dist = (px[0] as i32 - bg[0] as i32).abs()
                    + (px[1] as i32 - bg[1] as i32).abs()
                    + (px[2] as i32 - bg[2] as i32).abs();
                if dist > 24 {
                    non_background += 1;
                }
            }
        }
        drop(data);
        readback.unmap();
        assert!(non_background > 2000, "the tunnel wall covers real screen area: {non_background} px");
    }
}
