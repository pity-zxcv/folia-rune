// Sonnet's wgpu renderer: glyph sprites through the shared folia-render pipeline plus a flat
// color mesh for the backdrop strokes (and later the motion graphics). v1 draws text and
// backdrop; the post-process chain (lens/glitch/print) is validated in shaders/sonnet/ and
// wired in a later pass — see porting/pi-styles-breakdown.md.
use std::sync::Weak;
use std::sync::atomic::AtomicBool;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::primitive::CorePrimitive as ShaderPrimitive;

use folia_render::glyphs::{Batch, Glyphs};

const MAX_SPRITES: usize = 8192;
/// The scene texture matches the output so the composite reads one-to-one when idle.
const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Flat mesh vertex: position 2 (NDC, pre-scaled by the caller) + color 4.
pub const MESH_STRIDE: usize = 6;

/// One frame of everything the renderer draws.
pub struct Frame {
    pub glyphs: Batch,
    /// The drop-shadow copies of the glowing glyphs — blurred and screened under the scene,
    /// the original's per-text dropShadow. Same pipeline as the body sprites.
    pub glow: Batch,
    /// Glow blur radius in logical pixels for this frame (max(12, fontSize * 0.18) of the
    /// emphasis glyphs, layer-wide like a pixi drop shadow at the shot's dominant size).
    pub glow_blur: f32,
    /// Flat color triangles (backdrop strokes, motion graphics), MESH_STRIDE floats per vertex.
    pub mesh: Vec<f32>,
    pub clear: [f32; 4],
    pub transparent: bool,
    pub resolution: [f32; 2],
    /// Internal scene-texture density as a multiple of the output density. The original pixi
    /// runtime defaults this to 1.5; the poster still composites at output density.
    pub texture_resolution: f32,
    /// The transition frame the composite applies: alpha, blur radius px, glitch amount/seed,
    /// and the container transform about the viewport centre.
    pub composite: Composite,
    /// The opt-in post-process chain amounts, resolved from tuning by the composer.
    pub post: Post,
    /// The end-credits poster: drawn straight onto the output target AFTER the composite,
    /// because the original's poster container sits above the defocused scene — the lyric
    /// blur and fade must never touch it.
    pub poster_mesh: Vec<f32>,
    pub poster_glyphs: Batch,
}

/// The post-process chain amounts for one frame; all zero means the chain is skipped entirely
/// and the composite renders straight to the target, exactly the original's default-off opt-in.
#[derive(Clone, Copy, Default)]
pub struct Post {
    pub lens_distortion: f32,
    pub lens_dispersion: f32,
    pub grain: f32,
    pub contrast: f32,
    pub rgb_shift: f32,
    pub halftone: f32,
    pub vignette: f32,
    /// Deterministic print grain seed: `(sceneSeed % 10000) / 10000` in the original.
    pub grain_seed: f32,
}

impl Post {
    pub fn active(&self) -> bool {
        self.lens_distortion > 0.0
            || self.lens_dispersion > 0.0
            || self.grain > 0.0
            || self.contrast > 0.0
            || self.rgb_shift > 0.0
            || self.halftone > 0.0
            || self.vignette > 0.0
    }
}

/// Transition amounts for one frame; the default is a clean copy.
#[derive(Clone, Copy)]
pub struct Composite {
    pub alpha: f32,
    pub blur: f32,
    pub glitch: f32,
    pub glitch_seed: f32,
    pub scale: f32,
    pub x: f32,
    pub y: f32,
}

impl Default for Composite {
    fn default() -> Self {
        Composite { alpha: 1.0, blur: 0.0, glitch: 0.0, glitch_seed: 0.0, scale: 1.0, x: 0.0, y: 0.0 }
    }
}

/// The shader primitive handed to iced's widget: one sonnet scene at one moment.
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
    type Pipeline = SonnetGpu;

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

pub struct SonnetGpu {
    slots: Vec<SceneSlot>,
    format: wgpu::TextureFormat,
}

struct SceneSlot {
    key: usize,
    owner: Weak<AtomicBool>,
    renderer: folia_render::Prepared<Renderer>,
}

impl SonnetGpu {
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

impl vcore::CorePipeline for SonnetGpu {
    fn new(_device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self { slots: Vec::new(), format }
    }

    fn trim(&mut self) {
        self.slots.retain(|slot| slot.owner.strong_count() > 0);
    }
}

fn premultiplied_alpha() -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState {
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
    })
}

const COMPOSITE_WGSL: &str = include_str!("../../../shaders/sonnet/composite.wgsl");
const LENS_WGSL: &str = include_str!("../../../shaders/sonnet/lens.wgsl");
const PRINT_WGSL: &str = include_str!("../../../shaders/sonnet/print.wgsl");
const GRADE_WGSL: &str = include_str!("../../../shaders/sonnet/grade.wgsl");
/// Dynamic-offset slots of the shared post uniform buffer, 256-byte aligned.
const POST_SLOT: u64 = 256;
const POST_SLOT_LENS: u32 = 0;
const POST_SLOT_GRADE: u32 = 1;
const POST_SLOT_RGB: u32 = 2;
const POST_SLOT_HALFTONE: u32 = 3;
const POST_SLOT_VIGNETTE: u32 = 4;
const POST_SLOT_COPY: u32 = 5;
const BLUR_WGSL: &str = include_str!("../../../shaders/sonnet/blur.wgsl");

const MESH_WGSL: &str = r"
struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn vs_main(@location(0) pos: vec2f, @location(1) color: vec4f) -> VertexOutput {
    var out: VertexOutput;
    out.position = vec4f(pos, 0.0, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    return vec4f(in.color.rgb * in.color.a, in.color.a);
}
";

pub struct Renderer {
    glyphs: Glyphs,
    mesh_pipeline: wgpu::RenderPipeline,
    mesh_buffer: wgpu::Buffer,
    mesh_capacity: usize,
    mesh_count: u32,
    sprite_count: u32,
    clear: [f32; 4],
    transparent: bool,
    composite_pipeline: wgpu::RenderPipeline,
    composite_layout: wgpu::BindGroupLayout,
    composite_uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    scene: Option<SceneTargets>,
    composite: Composite,
    glow: Glyphs,
    glow_count: u32,
    glow_blur: f32,
    blur_pipeline: wgpu::RenderPipeline,
    blur_layout: wgpu::BindGroupLayout,
    blur_uniform_h: wgpu::Buffer,
    blur_uniform_v: wgpu::Buffer,
    lens_pipeline: wgpu::RenderPipeline,
    grade_pipeline: wgpu::RenderPipeline,
    rgb_pipeline: wgpu::RenderPipeline,
    halftone_pipeline: wgpu::RenderPipeline,
    vignette_pipeline: wgpu::RenderPipeline,
    copy_pipeline: wgpu::RenderPipeline,
    post_layout: wgpu::BindGroupLayout,
    post_uniform: wgpu::Buffer,
    post: Post,
    poster_glyphs: Glyphs,
    poster_sprite_count: u32,
    poster_mesh_pipeline: wgpu::RenderPipeline,
    poster_mesh_buffer: wgpu::Buffer,
    poster_mesh_capacity: usize,
    poster_mesh_count: u32,
}

/// The viewport-sized textures the frame is painted through: the scene the camera poses, the
/// glow copies ping-ponged through the two blur passes, and the bind groups wiring them.
struct SceneTargets {
    _scene: wgpu::Texture,
    scene_view: wgpu::TextureView,
    _glow_a: wgpu::Texture,
    glow_a_view: wgpu::TextureView,
    _glow_b: wgpu::Texture,
    glow_b_view: wgpu::TextureView,
    composite_bind: wgpu::BindGroup,
    blur_bind_a: wgpu::BindGroup,
    blur_bind_b: wgpu::BindGroup,
    _post_a: wgpu::Texture,
    post_a_view: wgpu::TextureView,
    _post_b: wgpu::Texture,
    post_b_view: wgpu::TextureView,
    post_bind_a: wgpu::BindGroup,
    post_bind_b: wgpu::BindGroup,
    size: [u32; 2],
}

impl Renderer {
    pub fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-sonnet-mesh"),
            source: wgpu::ShaderSource::Wgsl(MESH_WGSL.into()),
        });
        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-sonnet-mesh"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (MESH_STRIDE * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 8, shader_location: 1 },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: premultiplied_alpha(),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let mesh_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-sonnet-mesh"),
            size: 65536,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let composite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-sonnet-composite"),
            source: wgpu::ShaderSource::Wgsl(COMPOSITE_WGSL.into()),
        });
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-sonnet-composite"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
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
            ],
        });
        let composite_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-sonnet-composite"),
            bind_group_layouts: &[Some(&composite_layout)],
            immediate_size: 0,
        });
        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-sonnet-composite"),
            layout: Some(&composite_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &composite_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: premultiplied_alpha(),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let composite_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-sonnet-composite"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-sonnet-composite"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let blur_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-sonnet-blur"),
            source: wgpu::ShaderSource::Wgsl(BLUR_WGSL.into()),
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-sonnet-blur"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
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
            ],
        });
        let blur_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-sonnet-blur"),
            bind_group_layouts: &[Some(&blur_layout)],
            immediate_size: 0,
        });
        let blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-sonnet-blur"),
            layout: Some(&blur_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &blur_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &blur_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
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
        let blur_uniform_h = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-sonnet-blur-h"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let blur_uniform_v = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-sonnet-blur-v"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The opt-in post-process chain: lens warp, grain+contrast grade, then the print passes
        // (rgb shift, halftone, vignette), all sharing one dynamic-offset uniform layout and
        // ping-ponging two viewport textures. The copy finale blits into the output target.
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-sonnet-post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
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
            ],
        });
        let post_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-sonnet-post"),
            bind_group_layouts: &[Some(&post_layout)],
            immediate_size: 0,
        });
        let lens_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-sonnet-lens"),
            source: wgpu::ShaderSource::Wgsl(LENS_WGSL.into()),
        });
        let print_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-sonnet-print"),
            source: wgpu::ShaderSource::Wgsl(PRINT_WGSL.into()),
        });
        let grade_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-sonnet-grade"),
            source: wgpu::ShaderSource::Wgsl(GRADE_WGSL.into()),
        });
        let post_pipeline =
            |module: &wgpu::ShaderModule, entry: &str, target_format: wgpu::TextureFormat, label: &str| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&post_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: target_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let lens_pipeline = post_pipeline(&lens_module, "fs_main", SCENE_FORMAT, "folia-sonnet-lens");
        let grade_pipeline = post_pipeline(&grade_module, "fs_main", SCENE_FORMAT, "folia-sonnet-grade");
        let rgb_pipeline = post_pipeline(&print_module, "fs_rgb_shift", SCENE_FORMAT, "folia-sonnet-rgb-shift");
        let halftone_pipeline = post_pipeline(&print_module, "fs_halftone", SCENE_FORMAT, "folia-sonnet-halftone");
        let vignette_pipeline = post_pipeline(&print_module, "fs_vignette", SCENE_FORMAT, "folia-sonnet-vignette");
        let copy_pipeline = post_pipeline(&grade_module, "fs_copy", format, "folia-sonnet-copy");
        let post_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-sonnet-post"),
            size: POST_SLOT * 6,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The poster pass draws into the output target directly, so its mesh pipeline and
        // glyph batch are built at the surface format rather than the scene format.
        let poster_mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-sonnet-poster-mesh"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (MESH_STRIDE * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 8, shader_location: 1 },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: premultiplied_alpha(),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let poster_mesh_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-sonnet-poster-mesh"),
            size: 65536,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Renderer {
            glyphs: Glyphs::new(device, SCENE_FORMAT, MAX_SPRITES, Vec::new()),
            poster_glyphs: Glyphs::new(device, format, MAX_SPRITES, Vec::new()),
            poster_sprite_count: 0,
            poster_mesh_pipeline,
            poster_mesh_buffer,
            poster_mesh_capacity: 16384,
            poster_mesh_count: 0,
            mesh_pipeline,
            mesh_buffer,
            mesh_capacity: 16384,
            mesh_count: 0,
            sprite_count: 0,
            clear: [0.0; 4],
            transparent: false,
            composite_pipeline,
            composite_layout,
            composite_uniform,
            sampler,
            scene: None,
            composite: Composite::default(),
            glow: Glyphs::new(device, SCENE_FORMAT, MAX_SPRITES, Vec::new()),
            glow_count: 0,
            glow_blur: 0.0,
            blur_pipeline,
            blur_layout,
            blur_uniform_h,
            blur_uniform_v,
            lens_pipeline,
            grade_pipeline,
            rgb_pipeline,
            halftone_pipeline,
            vignette_pipeline,
            copy_pipeline,
            post_layout,
            post_uniform,
            post: Post::default(),
        }
    }

    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame, window: [f32; 2], scale: f32) {
        let _ = window;
        let scene_scale = scale * frame.texture_resolution.max(0.0);
        let sprites = frame.glyphs.lock();
        folia_render::glyphs::prepare(&mut self.glyphs, device, queue, &sprites, window, scene_scale);
        self.sprite_count = sprites.len().min(MAX_SPRITES) as u32;
        drop(sprites);
        let glow_sprites = frame.glow.lock();
        folia_render::glyphs::prepare(&mut self.glow, device, queue, &glow_sprites, window, scene_scale);
        self.glow_count = glow_sprites.len().min(MAX_SPRITES) as u32;
        self.glow_blur = frame.glow_blur * scene_scale;
        drop(glow_sprites);
        if !frame.mesh.is_empty() {
            if frame.mesh.len() > self.mesh_capacity {
                self.mesh_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("folia-sonnet-mesh"),
                    size: (frame.mesh.len() * 4) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.mesh_capacity = frame.mesh.len();
            }
            queue.write_buffer(&self.mesh_buffer, 0, bytemuck::cast_slice(&frame.mesh));
            self.mesh_count = (frame.mesh.len() / MESH_STRIDE) as u32;
        } else {
            self.mesh_count = 0;
        }
        // The poster pass: sprites and mesh destined for the output target, after composite.
        let poster_sprites = frame.poster_glyphs.lock();
        folia_render::glyphs::prepare(&mut self.poster_glyphs, device, queue, &poster_sprites, window, scale);
        self.poster_sprite_count = poster_sprites.len().min(MAX_SPRITES) as u32;
        drop(poster_sprites);
        if !frame.poster_mesh.is_empty() {
            if frame.poster_mesh.len() > self.poster_mesh_capacity {
                self.poster_mesh_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("folia-sonnet-poster-mesh"),
                    size: (frame.poster_mesh.len() * 4) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.poster_mesh_capacity = frame.poster_mesh.len();
            }
            queue.write_buffer(&self.poster_mesh_buffer, 0, bytemuck::cast_slice(&frame.poster_mesh));
            self.poster_mesh_count = (frame.poster_mesh.len() / MESH_STRIDE) as u32;
        } else {
            self.poster_mesh_count = 0;
        }
        self.clear = frame.clear;
        self.transparent = frame.transparent;
        self.composite = frame.composite;
        let width = (window[0] * scene_scale).round().max(1.0) as u32;
        let height = (window[1] * scene_scale).round().max(1.0) as u32;
        if self.scene.as_ref().is_none_or(|targets| targets.size != [width, height]) {
            let extent = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            let descriptor = wgpu::TextureDescriptor {
                label: Some("folia-sonnet-target"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SCENE_FORMAT,
                usage,
                view_formats: &[],
            };
            let scene_tex = device.create_texture(&descriptor);
            let glow_a = device.create_texture(&descriptor);
            let glow_b = device.create_texture(&descriptor);
            let scene_view = scene_tex.create_view(&Default::default());
            let glow_a_view = glow_a.create_view(&Default::default());
            let glow_b_view = glow_b.create_view(&Default::default());
            let composite_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("folia-sonnet-composite"),
                layout: &self.composite_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.composite_uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&scene_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&glow_a_view) },
                ],
            });
            let blur_bind = |uniform: &wgpu::Buffer, view: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("folia-sonnet-blur"),
                    layout: &self.blur_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                })
            };
            let blur_bind_a = blur_bind(&self.blur_uniform_h, &glow_a_view);
            let blur_bind_b = blur_bind(&self.blur_uniform_v, &glow_b_view);
            let post_a = device.create_texture(&descriptor);
            let post_b = device.create_texture(&descriptor);
            let post_a_view = post_a.create_view(&Default::default());
            let post_b_view = post_b.create_view(&Default::default());
            let post_bind = |view: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("folia-sonnet-post"),
                    layout: &self.post_layout,
                    entries: &[
                        // Each pass binds only its own 48-byte uniform payload; the dynamic
                        // offset then steps the 256-byte-aligned slot into the shared buffer.
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.post_uniform,
                                offset: 0,
                                size: std::num::NonZeroU64::new(48),
                            }),
                        },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                })
            };
            let post_bind_a = post_bind(&post_a_view);
            let post_bind_b = post_bind(&post_b_view);
            self.scene = Some(SceneTargets {
                _scene: scene_tex,
                scene_view,
                _glow_a: glow_a,
                glow_a_view,
                _glow_b: glow_b,
                glow_b_view,
                composite_bind,
                blur_bind_a,
                blur_bind_b,
                _post_a: post_a,
                post_a_view,
                _post_b: post_b,
                post_b_view,
                post_bind_a,
                post_bind_b,
                size: [width, height],
            });
        }
        // Blur uniforms follow the frame's glow radius, scaled into physical pixels.
        {
            let radius = if self.glow_count > 0 { self.glow_blur } else { 0.0 };
            let texel = [1.0 / width as f32, 1.0 / height as f32];
            queue.write_buffer(&self.blur_uniform_h, 0, bytemuck::cast_slice(&[texel[0], texel[1], radius, 1.0]));
            queue.write_buffer(&self.blur_uniform_v, 0, bytemuck::cast_slice(&[texel[0], texel[1], radius, 0.0]));
        }
        self.post = frame.post;
        // Every pass shares the uniform layout: input size + output frame + four scalars.
        // Slots are written for every pass whether active or not; inactive ones never run.
        {
            let frame_size = [width as f32, height as f32, 1.0 / width as f32, 1.0 / height as f32];
            let output = [0.0, 0.0, width as f32, height as f32];
            let write_slot = |slot: u32, scalars: [f32; 4]| {
                let mut data = [0.0f32; 12];
                data[0..4].copy_from_slice(&frame_size);
                data[4..8].copy_from_slice(&output);
                data[8..12].copy_from_slice(&scalars);
                queue.write_buffer(&self.post_uniform, u64::from(slot) * POST_SLOT, bytemuck::cast_slice(&data));
            };
            write_slot(POST_SLOT_LENS, [frame.post.lens_distortion, frame.post.lens_dispersion, 0.0, 0.0]);
            write_slot(POST_SLOT_GRADE, [frame.post.grain, frame.post.contrast, frame.post.grain_seed, 0.0]);
            write_slot(POST_SLOT_RGB, [frame.post.rgb_shift, 0.0, 0.0, 0.0]);
            write_slot(POST_SLOT_HALFTONE, [frame.post.halftone, 0.0, 0.0, 0.0]);
            write_slot(POST_SLOT_VIGNETTE, [frame.post.vignette, 0.0, 0.0, 0.0]);
            write_slot(POST_SLOT_COPY, [0.0, 0.0, 0.0, 0.0]);
        }
        let uniforms: [f32; 12] = [
            width as f32,
            height as f32,
            1.0 / width as f32,
            1.0 / height as f32,
            frame.composite.alpha,
            frame.composite.blur * scale,
            frame.composite.glitch,
            frame.composite.glitch_seed,
            frame.composite.scale,
            frame.composite.x,
            frame.composite.y,
            0.0,
        ];
        queue.write_buffer(&self.composite_uniform, 0, bytemuck::cast_slice(&uniforms));
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, clip: [u32; 4]) {
        if clip[2] == 0 || clip[3] == 0 {
            return;
        }
        let Some(targets) = &self.scene else { return };
        let clear_color = if self.transparent {
            wgpu::Color::TRANSPARENT
        } else {
            wgpu::Color {
                r: f64::from(self.clear[0]),
                g: f64::from(self.clear[1]),
                b: f64::from(self.clear[2]),
                a: 1.0,
            }
        };
        // The glow copies render alone, then blur horizontally into B and vertically back into A.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-sonnet-glow"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.glow_a_view,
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
            if self.glow_count > 0 {
                self.glow.draw(&mut pass, 0..self.glow_count);
            }
        }
        if self.glow_count > 0 && self.glow_blur >= 0.5 {
            for (bind, view, label) in [
                (&targets.blur_bind_a, &targets.glow_b_view, "folia-sonnet-blur-h"),
                (&targets.blur_bind_b, &targets.glow_a_view, "folia-sonnet-blur-v"),
            ] {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(label),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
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
                pass.set_pipeline(&self.blur_pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-sonnet-scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.scene_view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear_color), store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                multiview_mask: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if self.mesh_count > 0 {
                pass.set_pipeline(&self.mesh_pipeline);
                pass.set_vertex_buffer(0, self.mesh_buffer.slice(..));
                pass.draw(0..self.mesh_count, 0..1);
            }
            if self.sprite_count > 0 {
                self.glyphs.draw(&mut pass, 0..self.sprite_count);
            }
        }
        let chain = self.post.active();
        {
            let load = if self.transparent && !chain {
                wgpu::LoadOp::Load
            } else {
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-sonnet-composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: if chain { &targets.post_a_view } else { target },
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                multiview_mask: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &targets.composite_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        if chain {
            // Chain order of the original: lens warp, grain + contrast grade, then the print
            // passes rgb shift, halftone and vignette. Each runs only when its amount is
            // non-zero; the copy finale blits whichever texture the chain ended in.
            let mut source_is_a = true;
            let mut run = |encoder: &mut wgpu::CommandEncoder,
                           pipeline: &wgpu::RenderPipeline,
                           slot: u32,
                           source_is_a: &mut bool,
                           final_target: Option<&wgpu::TextureView>| {
                let (bind, view): (&wgpu::BindGroup, &wgpu::TextureView) = if *source_is_a {
                    (&targets.post_bind_a, &targets.post_b_view)
                } else {
                    (&targets.post_bind_b, &targets.post_a_view)
                };
                let (bind, view, owned): (&wgpu::BindGroup, &wgpu::TextureView, bool) = match final_target {
                    Some(final_view) => (bind, final_view, true),
                    None => (bind, view, false),
                };
                let _ = owned;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-sonnet-post"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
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
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bind, &[slot * POST_SLOT as u32]);
                pass.draw(0..3, 0..1);
                if final_target.is_none() {
                    *source_is_a = !*source_is_a;
                }
            };
            if self.post.lens_distortion > 0.0 || self.post.lens_dispersion > 0.0 {
                run(encoder, &self.lens_pipeline, POST_SLOT_LENS, &mut source_is_a, None);
            }
            if self.post.grain > 0.0 || self.post.contrast > 0.0 {
                run(encoder, &self.grade_pipeline, POST_SLOT_GRADE, &mut source_is_a, None);
            }
            if self.post.rgb_shift > 0.0 {
                run(encoder, &self.rgb_pipeline, POST_SLOT_RGB, &mut source_is_a, None);
            }
            if self.post.halftone > 0.0 {
                run(encoder, &self.halftone_pipeline, POST_SLOT_HALFTONE, &mut source_is_a, None);
            }
            if self.post.vignette > 0.0 {
                run(encoder, &self.vignette_pipeline, POST_SLOT_VIGNETTE, &mut source_is_a, None);
            }
            run(encoder, &self.copy_pipeline, POST_SLOT_COPY, &mut source_is_a, Some(target));
        }
        // The poster pass: credits content drawn over whatever the composite produced,
        // never blurred or faded by it — the original's poster container sits above.
        if self.poster_mesh_count > 0 || self.poster_sprite_count > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-sonnet-poster"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                multiview_mask: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
            if self.poster_mesh_count > 0 {
                pass.set_pipeline(&self.poster_mesh_pipeline);
                pass.set_vertex_buffer(0, self.poster_mesh_buffer.slice(..));
                pass.draw(0..self.poster_mesh_count, 0..1);
            }
            if self.poster_sprite_count > 0 {
                self.poster_glyphs.draw(&mut pass, 0..self.poster_sprite_count);
            }
        }
    }
}
