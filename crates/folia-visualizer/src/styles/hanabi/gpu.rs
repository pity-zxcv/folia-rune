// The hanabi GPU renderer, v1: one pass straight onto the output. Draw order follows the
// original's stage — sky, stage mesh (colour blocks, collage, ornament strokes), particle
// sprites (normal then additive flashes), lyric glyphs, the overlay frame on top. Bloom/glow
// and transition blur are not yet piped (see the porting doc); everything else — affines,
// crossfade alphas, the camera — is already baked into vertex positions by the emit layer.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};

use parking_lot::{Mutex, MutexGuard};

use folia_render::glyphs::{Batch, Glyphs};
use folia_visualizer_core as vcore;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::primitive::CorePrimitive as ShaderPrimitive;

use super::emit::{MESH_STRIDE, SPRITE_FLOATS};
use super::textures::create_hanabi_textures;

const MAX_MESH_VERTICES: usize = 400_000;
const MAX_SPRITE_INSTANCES: usize = 65_536;
const INITIAL_MESH_VERTICES: usize = 4096;
const INITIAL_SPRITE_INSTANCES: usize = 1024;
const MAX_GLYPH_SPRITES: usize = 8192;
/// The particle atlas cell edge: every bitmap at the atlas resolution fits (ring is 240px).
const CELL: u32 = 256;
const CELLS: u32 = 8;
/// Atlas resolution: particle sprites are soft shapes — fixed moderate supersampling.
const ATLAS_RESOLUTION: f64 = 1.5;

/// Geometry floats of one frame. Shared for the same reason as the glyph Batch: composition
/// fills the vector and prepare reads it, so the backing allocation survives across frames.
#[derive(Clone, Debug, Default)]
pub struct FloatBatch(Arc<Mutex<Vec<f32>>>);

impl FloatBatch {
    pub fn lock(&self) -> MutexGuard<'_, Vec<f32>> {
        self.0.lock()
    }

    pub fn take(&self) -> Vec<f32> {
        std::mem::take(&mut *self.lock())
    }

    pub fn replace(&self, value: Vec<f32>) {
        *self.lock() = value;
    }

    pub fn clear(&self) {
        self.lock().clear();
    }
}

impl From<Vec<f32>> for FloatBatch {
    fn from(value: Vec<f32>) -> Self {
        FloatBatch(Arc::new(Mutex::new(value)))
    }
}

/// The shared geometry allocation set reused by composition. Cloning it clones the Arc handles,
/// not the frame data.
#[derive(Clone, Debug, Default)]
pub struct GeometryBuffers {
    pub sky_mesh: FloatBatch,
    pub mesh: FloatBatch,
    pub sprites: FloatBatch,
    pub additive: FloatBatch,
    pub overlay_mesh: FloatBatch,
}

impl GeometryBuffers {
    pub fn clear(&self) {
        self.sky_mesh.clear();
        self.mesh.clear();
        self.sprites.clear();
        self.additive.clear();
        self.overlay_mesh.clear();
    }
}

/// One frame of input: emitted meshes and sprite instances in logical pixels, glyphs as the
/// shared batch.
pub struct Frame {
    pub sky_mesh: FloatBatch,
    pub mesh: FloatBatch,
    pub sprites: FloatBatch,
    pub additive: FloatBatch,
    pub overlay_mesh: FloatBatch,
    pub glyphs: Batch,
    /// Clear colour (the shared background shows through where the sky is translucent).
    pub clear: [f32; 4],
    /// Screen bloom over the scene layer (not the sky, not the overlay), the original's
    /// strength 1.1 × amount / threshold 0.2 / knee 0.25 / levels 5 / spread 0.85 family.
    /// Strength zero skips the pyramid entirely.
    pub bloom: super::tuning::BloomPreset,
    /// Paragraph transition / credits lyric blur in logical pixels, applied to the scene
    /// layer before bloom; credits and the frame overlay draw after it.
    pub blur: f32,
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
    type Pipeline = HanabiGpu;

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

pub struct HanabiGpu {
    slots: Vec<SceneSlot>,
    format: wgpu::TextureFormat,
}

struct SceneSlot {
    key: usize,
    owner: Weak<AtomicBool>,
    renderer: folia_render::Prepared<Renderer>,
}

impl HanabiGpu {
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

impl vcore::CorePipeline for HanabiGpu {
    fn new(_device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self { slots: Vec::new(), format }
    }

    fn trim(&mut self) {
        self.slots.retain(|slot| slot.owner.strong_count() > 0);
    }
}

fn premultiplied_alpha() -> wgpu::BlendState {
    wgpu::BlendState {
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
    }
}

fn additive() -> wgpu::BlendState {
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

const MESH_WGSL: &str = r"
struct MeshUniforms {
    viewport: vec2f,
    pad: vec2f,
};

@group(0) @binding(0) var<uniform> uniforms: MeshUniforms;

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn vs_main(@location(0) pos: vec2f, @location(1) color: vec4f) -> VertexOutput {
    var out: VertexOutput;
    let ndc = vec2f(pos.x / uniforms.viewport.x * 2.0 - 1.0, 1.0 - pos.y / uniforms.viewport.y * 2.0);
    out.position = vec4f(ndc, 0.0, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    return vec4f(in.color.rgb * in.color.a, in.color.a);
}
";

// Instanced textured quads. Instances carry logical-pixel centres and sizes; the shader
// rotates in logical pixels (NDC rotation would distort on non-square viewports) and converts
// with the viewport uniform afterwards. The atlas UV rects ride in the same uniform block,
// indexed by the instance's texture slot.
const SPRITE_WGSL: &str = r"
struct SpriteUniforms {
    viewport: vec2f,
    pad: vec2f,
    rects: array<vec4f, 8>,
};

@group(0) @binding(0) var<uniform> uniforms: SpriteUniforms;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
}

@vertex
fn vs_main(
    @location(0) corner: vec2f,
    @location(1) centre_size: vec4f,
    @location(2) rot_alpha_tex: vec4f,
    @location(3) tint: vec4f,
) -> VertexOutput {
    var out: VertexOutput;
    let centre = centre_size.xy;
    let size = centre_size.zw;
    let rotation = rot_alpha_tex.x;
    let texture_index = u32(rot_alpha_tex.z + 0.5);
    let c = cos(rotation);
    let s = sin(rotation);
    let local = (corner - vec2f(0.5, 0.5)) * size;
    let rotated = vec2f(local.x * c - local.y * s, local.x * s + local.y * c);
    let pixel = centre + rotated;
    let ndc = vec2f(pixel.x / uniforms.viewport.x * 2.0 - 1.0, 1.0 - pixel.y / uniforms.viewport.y * 2.0);
    out.position = vec4f(ndc, 0.0, 1.0);
    let rect = uniforms.rects[texture_index];
    out.uv = rect.xy + corner * rect.zw;
    out.color = vec4f(tint.rgb, rot_alpha_tex.y);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let texel = textureSample(atlas, atlas_sampler, in.uv);
    let alpha = texel.a * in.color.a;
    return vec4f(in.color.rgb * alpha, alpha);
}
";

pub struct Renderer {
    mesh_pipeline: wgpu::RenderPipeline,
    mesh_uniform: wgpu::Buffer,
    mesh_bind: wgpu::BindGroup,
    sky_buffer: wgpu::Buffer,
    sky_capacity: usize,
    sky_count: u32,
    mesh_buffer: wgpu::Buffer,
    mesh_capacity: usize,
    mesh_count: u32,
    overlay_buffer: wgpu::Buffer,
    overlay_capacity: usize,
    overlay_count: u32,
    sprite_pipeline: wgpu::RenderPipeline,
    additive_pipeline: wgpu::RenderPipeline,
    quad_buffer: wgpu::Buffer,
    sprite_buffer: wgpu::Buffer,
    sprite_capacity: usize,
    sprite_count: u32,
    additive_buffer: wgpu::Buffer,
    additive_capacity: usize,
    additive_count: u32,
    sprite_uniform: wgpu::Buffer,
    sprite_bind: wgpu::BindGroup,
    _atlas: wgpu::Texture,
    glyphs: Glyphs,
    glyph_count: u32,
    clear: [f32; 4],
    bloom: crate::gpu_bloom::Filter,
    bloom_preset: super::tuning::BloomPreset,
    blur_pipeline: wgpu::RenderPipeline,
    blur_layout: wgpu::BindGroupLayout,
    blur_sampler: wgpu::Sampler,
    blur_uniform_h: wgpu::Buffer,
    blur_uniform_v: wgpu::Buffer,
    blur_aux: Option<(wgpu::Texture, wgpu::TextureView)>,
    blur_bind_h: Option<wgpu::BindGroup>,
    blur_bind_v: Option<wgpu::BindGroup>,
    blur_size: (u32, u32),
    blur_radius: f32,
    format: wgpu::TextureFormat,
}

fn ensure_units_buffer(
    device: &wgpu::Device,
    buffer: &mut wgpu::Buffer,
    capacity: &mut usize,
    label: &'static str,
    needed: usize,
    unit_floats: usize,
    maximum: usize,
) {
    if needed <= *capacity {
        return;
    }
    let next = needed.next_power_of_two().min(maximum);
    if next == *capacity {
        return;
    }
    *capacity = next;
    *buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (next * unit_floats * 4) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let mesh_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-hanabi-mesh"),
            source: wgpu::ShaderSource::Wgsl(MESH_WGSL.into()),
        });
        let mesh_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-hanabi-mesh"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            }],
        });
        let mesh_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-hanabi-mesh"),
            bind_group_layouts: &[Some(&mesh_bind_layout)],
            immediate_size: 0,
        });
        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-hanabi-mesh"),
            layout: Some(&mesh_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &mesh_module,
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
                module: &mesh_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(premultiplied_alpha()),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let buffer = |label: &str, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let sky_buffer = buffer("folia-hanabi-sky", INITIAL_MESH_VERTICES * MESH_STRIDE * 4);
        let mesh_buffer = buffer("folia-hanabi-mesh", INITIAL_MESH_VERTICES * MESH_STRIDE * 4);
        let overlay_buffer = buffer("folia-hanabi-overlay", INITIAL_MESH_VERTICES * MESH_STRIDE * 4);

        // The particle atlas: 8 cells in a horizontal strip, each bitmap top-left in its cell.
        let textures = create_hanabi_textures(ATLAS_RESOLUTION);
        let bitmaps = [
            &textures.dot,
            &textures.glow,
            &textures.star4,
            &textures.streak,
            &textures.ring,
            &textures.square,
            &textures.triangle,
            &textures.petal,
        ];
        let atlas_width = CELL * CELLS;
        let mut atlas_pixels = vec![0u8; (atlas_width * CELL * 4) as usize];
        let mut rects = [0.0f32; 32];
        for (index, bitmap) in bitmaps.iter().enumerate() {
            assert!(bitmap.width <= CELL && bitmap.height <= CELL, "bitmap fits its cell");
            for y in 0..bitmap.height {
                let src = (y * bitmap.width * 4) as usize;
                let dst = ((y * atlas_width + index as u32 * CELL) * 4) as usize;
                atlas_pixels[dst..dst + bitmap.width as usize * 4]
                    .copy_from_slice(&bitmap.pixels[src..src + bitmap.width as usize * 4]);
            }
            rects[index * 4] = (index as u32 * CELL) as f32 / atlas_width as f32;
            rects[index * 4 + 1] = 0.0;
            rects[index * 4 + 2] = bitmap.width as f32 / atlas_width as f32;
            rects[index * 4 + 3] = bitmap.height as f32 / CELL as f32;
        }
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-hanabi-atlas"),
            size: wgpu::Extent3d { width: atlas_width, height: CELL, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &atlas,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas_pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(atlas_width * 4), rows_per_image: Some(CELL) },
            wgpu::Extent3d { width: atlas_width, height: CELL, depth_or_array_layers: 1 },
        );
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-hanabi-atlas"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // Uniform block: viewport vec2 + pad vec2 + 8 uv rects.
        let sprite_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-hanabi-sprite-uniform"),
            size: 16 + 128,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&sprite_uniform, 16, bytemuck::cast_slice(&rects));
        let sprite_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-hanabi-sprite"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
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
        let sprite_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-hanabi-sprite"),
            layout: &sprite_bind_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: sprite_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });

        let sprite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-hanabi-sprite"),
            source: wgpu::ShaderSource::Wgsl(SPRITE_WGSL.into()),
        });
        let sprite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-hanabi-sprite"),
            bind_group_layouts: &[Some(&sprite_bind_layout)],
            immediate_size: 0,
        });
        let sprite_vertex_buffers = [
            wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                }],
            },
            wgpu::VertexBufferLayout {
                array_stride: (SPRITE_FLOATS * 4) as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 1 },
                    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 2 },
                    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 3 },
                ],
            },
        ];
        let sprite_vertex_layouts = sprite_vertex_buffers.map(Some);
        let sprite_pipeline_of = |blend: wgpu::BlendState, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&sprite_layout),
                vertex: wgpu::VertexState {
                    module: &sprite_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &sprite_vertex_layouts,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &sprite_module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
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
        let sprite_pipeline = sprite_pipeline_of(premultiplied_alpha(), "folia-hanabi-sprites");
        let additive_pipeline = sprite_pipeline_of(additive(), "folia-hanabi-additive");

        // The unit quad: two triangles, corners 0..1.
        let quad: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
        let quad_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-hanabi-quad"),
            size: 48,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&quad_buffer, 0, bytemuck::cast_slice(&quad));

        let sprite_buffer = buffer("folia-hanabi-instances", INITIAL_SPRITE_INSTANCES * SPRITE_FLOATS * 4);
        let additive_buffer = buffer("folia-hanabi-additive-instances", INITIAL_SPRITE_INSTANCES * SPRITE_FLOATS * 4);

        // Transition/credits defocus: separable blur over the already-composited scene layer.
        let blur_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-hanabi-blur"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/hanabi/blur.wgsl").into()),
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-hanabi-blur"),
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
            label: Some("folia-hanabi-blur"),
            bind_group_layouts: &[Some(&blur_layout)],
            immediate_size: 0,
        });
        let blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-hanabi-blur"),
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
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let blur_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-hanabi-blur"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let blur_uniform_h = uniform("folia-hanabi-blur-h");
        let blur_uniform_v = uniform("folia-hanabi-blur-v");
        let mesh_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-hanabi-mesh-uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mesh_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-hanabi-mesh"),
            layout: &mesh_bind_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: mesh_uniform.as_entire_binding() }],
        });

        Renderer {
            mesh_pipeline,
            mesh_uniform,
            mesh_bind,
            sky_buffer,
            sky_capacity: INITIAL_MESH_VERTICES,
            sky_count: 0,
            mesh_buffer,
            mesh_capacity: INITIAL_MESH_VERTICES,
            mesh_count: 0,
            overlay_buffer,
            overlay_capacity: INITIAL_MESH_VERTICES,
            overlay_count: 0,
            sprite_pipeline,
            additive_pipeline,
            quad_buffer,
            sprite_buffer,
            sprite_capacity: INITIAL_SPRITE_INSTANCES,
            sprite_count: 0,
            additive_buffer,
            additive_capacity: INITIAL_SPRITE_INSTANCES,
            additive_count: 0,
            sprite_uniform,
            sprite_bind,
            _atlas: atlas,
            glyphs: Glyphs::new(device, format, MAX_GLYPH_SPRITES, Vec::new()),
            glyph_count: 0,
            clear: [0.0; 4],
            bloom: crate::gpu_bloom::Filter::new(device, format, premultiplied_alpha()),
            bloom_preset: super::tuning::BloomPreset::default(),
            blur_pipeline,
            blur_layout,
            blur_sampler,
            blur_uniform_h,
            blur_uniform_v,
            blur_aux: None,
            blur_bind_h: None,
            blur_bind_v: None,
            blur_size: (0, 0),
            blur_radius: 0.0,
            format,
        }
    }

    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame, window: [f32; 2], scale: f32) {
        let sky_mesh = frame.sky_mesh.lock();
        let mesh = frame.mesh.lock();
        let overlay_mesh = frame.overlay_mesh.lock();
        let sprites = frame.sprites.lock();
        let additive = frame.additive.lock();
        let upload_mesh = |mesh: &[f32], buffer: &wgpu::Buffer, cap: usize| -> u32 {
            let floats = mesh.len().min(cap * MESH_STRIDE);
            if floats == 0 {
                return 0;
            }
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&mesh[..floats]));
            (floats / MESH_STRIDE) as u32
        };
        let mesh_viewport = [window[0].max(1.0), window[1].max(1.0), 0.0, 0.0];
        queue.write_buffer(&self.mesh_uniform, 0, bytemuck::cast_slice(&mesh_viewport));
        ensure_units_buffer(
            device,
            &mut self.sky_buffer,
            &mut self.sky_capacity,
            "folia-hanabi-sky",
            sky_mesh.len() / MESH_STRIDE,
            MESH_STRIDE,
            MAX_MESH_VERTICES / 8,
        );
        ensure_units_buffer(
            device,
            &mut self.mesh_buffer,
            &mut self.mesh_capacity,
            "folia-hanabi-mesh",
            mesh.len() / MESH_STRIDE,
            MESH_STRIDE,
            MAX_MESH_VERTICES,
        );
        ensure_units_buffer(
            device,
            &mut self.overlay_buffer,
            &mut self.overlay_capacity,
            "folia-hanabi-overlay",
            overlay_mesh.len() / MESH_STRIDE,
            MESH_STRIDE,
            MAX_MESH_VERTICES / 4,
        );
        self.sky_count = upload_mesh(&sky_mesh, &self.sky_buffer, self.sky_capacity);
        self.mesh_count = upload_mesh(&mesh, &self.mesh_buffer, self.mesh_capacity);
        self.overlay_count = upload_mesh(&overlay_mesh, &self.overlay_buffer, self.overlay_capacity);

        // Sprites stay in logical pixels — the shader needs them there to rotate before the
        // NDC conversion, so only the viewport uniform uploads.
        let viewport = [window[0].max(1.0), window[1].max(1.0), 0.0, 0.0];
        queue.write_buffer(&self.sprite_uniform, 0, bytemuck::cast_slice(&viewport));
        let upload_sprites = |data: &[f32], buffer: &wgpu::Buffer, capacity: usize| -> u32 {
            let floats = data.len().min(capacity * SPRITE_FLOATS);
            if floats == 0 {
                return 0;
            }
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&data[..floats]));
            (floats / SPRITE_FLOATS) as u32
        };
        ensure_units_buffer(
            device,
            &mut self.sprite_buffer,
            &mut self.sprite_capacity,
            "folia-hanabi-instances",
            sprites.len() / SPRITE_FLOATS,
            SPRITE_FLOATS,
            MAX_SPRITE_INSTANCES,
        );
        ensure_units_buffer(
            device,
            &mut self.additive_buffer,
            &mut self.additive_capacity,
            "folia-hanabi-additive-instances",
            additive.len() / SPRITE_FLOATS,
            SPRITE_FLOATS,
            MAX_SPRITE_INSTANCES,
        );
        self.sprite_count = upload_sprites(&sprites, &self.sprite_buffer, self.sprite_capacity);
        self.additive_count = upload_sprites(&additive, &self.additive_buffer, self.additive_capacity);

        let glyphs = frame.glyphs.lock();
        self.glyph_count = glyphs.len() as u32;
        folia_render::glyphs::prepare(&mut self.glyphs, device, queue, &glyphs, window, scale);
        drop(glyphs);
        self.clear = frame.clear;
        self.bloom_preset = frame.bloom;
        let preset = crate::gpu_bloom::Preset {
            strength: frame.bloom.strength,
            threshold: frame.bloom.threshold,
            knee: frame.bloom.knee,
            levels: frame.bloom.levels,
            spread: frame.bloom.spread,
        };
        let physical = [(window[0] * scale).round().max(1.0) as u32, (window[1] * scale).round().max(1.0) as u32];
        self.bloom.sync(device, queue, physical[0], physical[1], &preset);

        // The blur works at the same physical resolution as the bloom scene texture. Pixi runs
        // its quality-3 blur at half the render resolution; folding that factor into the radius
        // keeps both the look and the cost envelope close while staying in one full-res target.
        self.blur_radius = if frame.blur > 0.3 { frame.blur * scale * 0.5 } else { 0.0 };
        if self.blur_radius > 0.0 {
            if self.blur_size != (physical[0], physical[1]) || self.blur_aux.is_none() {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("folia-hanabi-blur-aux"),
                    size: wgpu::Extent3d { width: physical[0], height: physical[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                self.blur_aux = Some((texture, view));
                self.blur_size = (physical[0], physical[1]);
            }
            queue.write_buffer(&self.blur_uniform_h, 0, bytemuck::cast_slice(&[1.0f32, 0.0, self.blur_radius, 0.0]));
            queue.write_buffer(&self.blur_uniform_v, 0, bytemuck::cast_slice(&[0.0f32, 1.0, self.blur_radius, 0.0]));
            if let (Some(scene_view), Some((_, aux_view))) = (self.bloom.scene(), self.blur_aux.as_ref()) {
                let bind = |uniform: &wgpu::Buffer, view: &wgpu::TextureView| {
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("folia-hanabi-blur"),
                        layout: &self.blur_layout,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&self.blur_sampler),
                            },
                        ],
                    })
                };
                self.blur_bind_h = Some(bind(&self.blur_uniform_h, scene_view));
                self.blur_bind_v = Some(bind(&self.blur_uniform_v, aux_view));
            }
        } else {
            self.blur_bind_h = None;
            self.blur_bind_v = None;
        }
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, clip: [u32; 4]) {
        // Two-stage composite mirroring the original's layering: the sky paints straight
        // onto the output; the scene layer (blocks, collage, fireworks, text) renders into
        // the bloom filter's scene texture and composites back with its glow; the overlay
        // frame draws last, above the bloom, exactly as the original keeps it unfiltered.
        // Pass 1: sky onto the target.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-hanabi-sky"),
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
            if self.sky_count > 0 {
                pass.set_pipeline(&self.mesh_pipeline);
                pass.set_bind_group(0, &self.mesh_bind, &[]);
                pass.set_vertex_buffer(0, self.sky_buffer.slice(..));
                pass.draw(0..self.sky_count, 0..1);
            }
        }

        // Pass 2: the scene layer into the bloom filter's scene texture, transparent clear.
        if let Some(scene_view) = self.bloom.scene().cloned() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-hanabi-scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &scene_view,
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
            pass.set_scissor_rect(0, 0, clip[2], clip[3]);
            pass.set_pipeline(&self.mesh_pipeline);
            pass.set_bind_group(0, &self.mesh_bind, &[]);
            if self.mesh_count > 0 {
                pass.set_vertex_buffer(0, self.mesh_buffer.slice(..));
                pass.draw(0..self.mesh_count, 0..1);
            }
            if self.sprite_count > 0 {
                pass.set_pipeline(&self.sprite_pipeline);
                pass.set_bind_group(0, &self.sprite_bind, &[]);
                pass.set_vertex_buffer(0, self.quad_buffer.slice(..));
                pass.set_vertex_buffer(1, self.sprite_buffer.slice(..));
                pass.draw(0..6, 0..self.sprite_count);
            }
            if self.additive_count > 0 {
                pass.set_pipeline(&self.additive_pipeline);
                pass.set_bind_group(0, &self.sprite_bind, &[]);
                pass.set_vertex_buffer(0, self.quad_buffer.slice(..));
                pass.set_vertex_buffer(1, self.additive_buffer.slice(..));
                pass.draw(0..6, 0..self.additive_count);
            }
            if self.glyph_count > 0 {
                self.glyphs.draw(&mut pass, 0..self.glyph_count);
            }
        }

        // Pass 3: paragraph transition / credits defocus, horizontal then vertical, before
        // the bloom bright-pass sees the scene. The first pass reads the scene texture into
        // the auxiliary target; the second reads auxiliary and writes back into the scene.
        if self.blur_radius > 0.0 {
            if let (Some(scene_view), Some((_, aux_view)), Some(bind_h), Some(bind_v)) =
                (self.bloom.scene(), self.blur_aux.as_ref(), self.blur_bind_h.as_ref(), self.blur_bind_v.as_ref())
            {
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("folia-hanabi-blur-h"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: aux_view,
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
                    pass.set_bind_group(0, bind_h, &[]);
                    pass.draw(0..3, 0..1);
                }
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("folia-hanabi-blur-v"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: scene_view,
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
                    pass.set_bind_group(0, bind_v, &[]);
                    pass.draw(0..3, 0..1);
                }
            }
        }

        // Pass 4: bloom composites the scene layer plus its glow onto the output.
        self.bloom.encode(encoder, target, clip[0], clip[1], clip[2], clip[3]);

        // Pass 4: the overlay frame above everything, unfiltered.
        if self.overlay_count > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-hanabi-overlay"),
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
            pass.set_pipeline(&self.mesh_pipeline);
            pass.set_bind_group(0, &self.mesh_bind, &[]);
            pass.set_vertex_buffer(0, self.overlay_buffer.slice(..));
            pass.draw(0..self.overlay_count, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal busy-poll executor, same as tempera's harness.
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake, Waker};
        struct Nop;
        impl Wake for Nop {
            fn wake(self: Arc<Self>) {}
        }
        let waker = Waker::from(Arc::new(Nop));
        let mut cx = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn read_pixel(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> [u8; 4] {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (width * height * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        loop {
            if device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).is_ok() {
                break;
            }
        }
        let data = slice.get_mapped_range().expect("mapped buffer");
        let offset = ((y * width + x) * 4) as usize;
        let pixel = [data[offset], data[offset + 1], data[offset + 2], data[offset + 3]];
        drop(data);
        buffer.unmap();
        pixel
    }

    /// End-to-end: sky mesh + a block-colour rect mesh + a normal sprite + an additive sprite
    /// through the real pipelines — pixels must land in their own draw order.
    #[test]
    fn frame_renders_sky_mesh_sprites() {
        let _gpu_serial = crate::gpu_test_lock();
        let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
            eprintln!("no GPU available; skipping");
            return;
        };
        let size = [320u32, 200u32];
        let target_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test-target"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = target_texture.create_view(&Default::default());

        // Sky: a solid navy wash across the whole frame (two triangles, logical pixels).
        let mut sky_mesh = Vec::new();
        let navy = [0.05f32, 0.05, 0.16, 1.0];
        for (x, y) in [(0.0f32, 0.0f32), (320.0, 0.0), (320.0, 200.0), (0.0, 0.0), (320.0, 200.0), (0.0, 200.0)] {
            sky_mesh.extend_from_slice(&[x, y, navy[0], navy[1], navy[2], navy[3]]);
        }
        // Mesh: a solid pink block over the centre.
        let mut mesh = Vec::new();
        let pink = [1.0f32, 0.4, 0.7, 1.0];
        for (x, y) in
            [(100.0f32, 60.0f32), (220.0, 60.0), (220.0, 140.0), (100.0, 60.0), (220.0, 140.0), (100.0, 140.0)]
        {
            mesh.extend_from_slice(&[x, y, pink[0], pink[1], pink[2], pink[3]]);
        }
        // One glow sprite (normal blend) centred in the block, one additive flash beside it.
        // Instance layout: x,y,w,h, rotation, alpha, texture, pad, r,g,b, pad.
        let mut sprites = Vec::new();
        sprites.extend_from_slice(&[160.0, 100.0, 60.0, 60.0, 0.0, 0.8, 1.0, 0.0, 1.0, 0.9, 0.6, 0.0]);
        let mut additive = Vec::new();
        additive.extend_from_slice(&[60.0, 100.0, 40.0, 40.0, 0.0, 0.6, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0]);

        let frame = Frame {
            sky_mesh: sky_mesh.into(),
            mesh: mesh.into(),
            sprites: sprites.into(),
            additive: additive.into(),
            overlay_mesh: Vec::new().into(),
            glyphs: Batch::default(),
            clear: [0.0, 0.0, 0.0, 0.0],
            bloom: crate::styles::hanabi::tuning::BloomPreset::default(),
            blur: 8.0,
        };

        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer::new(&device, &queue, format);
        renderer.prepare(&device, &queue, &frame, [320.0, 200.0], 1.0);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("test") });
        renderer.render(&mut encoder, &target, [0, 0, size[0], size[1]]);
        queue.submit([encoder.finish()]);

        // Corner: the sky wash, no block.
        let corner = read_pixel(&device, &queue, &target_texture, 10, 10, size[0], size[1]);
        assert!(corner[2] > 20, "navy sky at the corner: {corner:?}");
        // Centre of the pink block (away from the sprite core): pink dominates.
        let block = read_pixel(&device, &queue, &target_texture, 130, 70, size[0], size[1]);
        assert!(block[0] > 120, "pink block present: {block:?}");
        // The additive flash lifts its centre above what the sky alone gives.
        let flash = read_pixel(&device, &queue, &target_texture, 60, 100, size[0], size[1]);
        let plain = read_pixel(&device, &queue, &target_texture, 60, 20, size[0], size[1]);
        assert!(flash[0] > plain[0] + 10, "additive flash brightens: {flash:?} vs {plain:?}");
    }
    /// The full path end to end: lyrics -> compile -> scene build -> compose -> emit -> the
    /// real GPU pipeline -> a PNG on disk for eyeballing. The visual smoke harness every
    /// further hanabi change can lean on.
    #[test]
    fn composed_frame_renders_and_saves() {
        let _gpu_serial = crate::gpu_test_lock();
        use folia_core::{Line, Rgb, Theme, Word};
        use std::borrow::Cow;

        let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
            eprintln!("no GPU available; skipping");
            return;
        };
        let timed_line = |text: &str, start: f64| -> Line {
            let end = start + text.chars().count() as f64 * 0.28 + 0.6;
            let words: Vec<&str> = text.split_whitespace().collect();
            let words: Vec<Word> = if words.len() > 1 {
                let span = (end - start) / words.len() as f64;
                words
                    .into_iter()
                    .enumerate()
                    .map(|(index, text)| Word {
                        text: text.to_owned(),
                        start: start + index as f64 * span,
                        end: start + (index as f64 + 1.0) * span,
                        syllables: None,
                    })
                    .collect()
            } else {
                let count = text.chars().count().max(1) as f64;
                let step = (end - start) / count;
                text.chars()
                    .enumerate()
                    .map(|(index, ch)| Word {
                        text: ch.to_string(),
                        start: start + index as f64 * step,
                        end: start + (index as f64 + 1.0) * step,
                        syllables: None,
                    })
                    .collect()
            };
            Line { words, start, end, text: text.to_owned(), ..Default::default() }
        };
        let lines = vec![
            timed_line("the summer sky is burning bright", 0.5),
            timed_line("hanabi flowers bloom tonight", 5.5),
            timed_line("we watch them falling out of sight", 10.5),
        ];
        let lyrics = folia_core::Lyrics { lines, ..Default::default() };
        let theme = Theme {
            name: Cow::Borrowed("test-night"),
            background: Rgb { r: 20, g: 20, b: 34 },
            primary: Rgb { r: 245, g: 240, b: 235 },
            accent: Rgb { r: 255, g: 95, b: 162 },
            secondary: Rgb { r: 116, g: 97, b: 255 },
            intensity: folia_core::AnimationIntensity::Normal,
            word_colors: Vec::new(),
            lyrics_icons: Vec::new(),
            description: None,
            font_style: folia_core::ThemeFontStyle::Sans,
            font_family: None,
            font_family_stack: Vec::new(),
            font_weight: None,
        };
        let audio = folia_core::AudioFrame::default();
        let credits_start = crate::styles::hanabi::program::compile(
            &lyrics.lines,
            "visual-test-seed",
            &crate::styles::hanabi::program::DEFAULT_PARAMS,
            None,
        )
        .lyric_end_time
        .expect("timed lyrics have a credits start");
        let render_at = |time: f64, name: &str| {
            let scene = crate::Scene {
                render_quality: folia_core::LyricRenderQuality::default(),
                static_mode: false,
                typography: crate::Typography::default(),
                style: crate::Style::Hanabi,
                lyrics: &lyrics,
                time,
                duration: None,
                theme: &theme,
                daylight: false,
                smart_beat: folia_core::SmartBeat::default(),
                paused: false,
                font_scale: 1.0,
                seed: "visual-test-seed",
                stage: None,
                tuning: crate::tuning::Values::default(),
                backdrop: true,
                title: "Hanabi Night".to_string(),
                artist: "Test".to_string(),
                album: String::new(),
                portrait: None,
                automix_handoff_progress: None,
                handoff: None,
                preview: false,
                audio: &audio,
                cappella_custom: None,
                harmony_reserve_top: 0.0,
                transparent: false,
            };
            let state = crate::styles::hanabi::view::ViewState::default();
            let size = crate::Size { width: 640.0, height: 400.0 };
            let frame = crate::styles::hanabi::view::compose(&scene, &state, size);
            eprintln!(
                "t={time}: sky={} mesh={} sprites={} additive={} overlay={} glyphs={}",
                frame.sky_mesh.lock().len(),
                frame.mesh.lock().len(),
                frame.sprites.lock().len(),
                frame.additive.lock().len(),
                frame.overlay_mesh.lock().len(),
                frame.glyphs.lock().len()
            );
            assert!(!frame.mesh.lock().is_empty(), "blocks/collage baked mesh at t={time}");

            let format = wgpu::TextureFormat::Rgba8Unorm;
            let mut renderer = Renderer::new(&device, &queue, format);
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("visual-target"),
                size: wgpu::Extent3d { width: 640, height: 400, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let target = texture.create_view(&Default::default());
            renderer.prepare(&device, &queue, &frame, [640.0, 400.0], 1.0);
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("visual") });
            renderer.render(&mut encoder, &target, [0, 0, 640, 400]);
            let bytes_per_row = (640u32 * 4).div_ceil(256) * 256;
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: (bytes_per_row * 400) as u64,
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
                        bytes_per_row: Some(bytes_per_row),
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d { width: 640, height: 400, depth_or_array_layers: 1 },
            );
            queue.submit([encoder.finish()]);
            let slice = readback.slice(..);
            let mapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = mapped.clone();
            slice.map_async(wgpu::MapMode::Read, move |_| {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
            });
            for _ in 0..100_000 {
                let _ = device.poll(wgpu::PollType::Poll);
                if mapped.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                std::thread::yield_now();
            }
            assert!(mapped.load(std::sync::atomic::Ordering::SeqCst), "readback mapped");
            let data = slice.get_mapped_range().expect("mapped buffer");
            let mut tight = Vec::with_capacity(640 * 400 * 4);
            for row in 0..400u32 {
                let start = (row * bytes_per_row) as usize;
                tight.extend_from_slice(&data[start..start + 640 * 4]);
            }
            drop(data);
            let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/hanabi-visual");
            std::fs::create_dir_all(&out_dir).ok();
            let png = out_dir.join(name);
            image::save_buffer(&png, &tight, 640, 400, image::ColorType::Rgba8).expect("png writes");
            eprintln!("saved {}", png.display());
            let distinct: std::collections::HashSet<[u8; 4]> =
                tight.chunks(4).map(|px| [px[0], px[1], px[2], px[3]]).collect();
            assert!(distinct.len() > 8, "a composed frame has many distinct tones at t={time}, got {}", distinct.len());
        };
        render_at(2.8, "composed-t2.8.png");
        render_at(7.0, "composed-t7.0.png");
        // Credits-local 1.35s keeps the bloom icon pop alive; 6.8s has both strips fully
        // wiped in, all four corner stickers landed, and four balloons visibly rising.
        render_at(credits_start + 1.35, "credits-icon-pop.png");
        render_at(credits_start + 6.8, "credits-arrangement.png");
    }

    #[test]
    fn flash_probe_scans_for_additive_frames() {
        use folia_core::{Line, Word};
        let timed_line = |text: &str, start: f64| -> Line {
            let end = start + text.chars().count() as f64 * 0.28 + 0.6;
            let words: Vec<&str> = text.split_whitespace().collect();
            let words: Vec<Word> = if words.len() > 1 {
                let span = (end - start) / words.len() as f64;
                words
                    .into_iter()
                    .enumerate()
                    .map(|(index, text)| Word {
                        text: text.to_owned(),
                        start: start + index as f64 * span,
                        end: start + (index as f64 + 1.0) * span,
                        syllables: None,
                    })
                    .collect()
            } else {
                vec![]
            };
            Line { words, start, end, text: text.to_owned(), ..Default::default() }
        };
        let _ = timed_line;
        // Direct burst-level probe instead: one kiku burst at t=2.0, scan after ignition.
        use crate::styles::hanabi::burst_plan::{SparkTexture, draw_bursts, plan_burst};
        use crate::styles::hanabi::types::{BurstEvent, BurstKind, BurstSpec};
        let event = BurstEvent {
            x: 200.0,
            y: 150.0,
            at: 2.0,
            spec: BurstSpec {
                kind: BurstKind::Kiku,
                count: 60,
                radius: 0.3,
                duration: 2.0,
                colors: vec![0xffffff],
                trail: 0.5,
                twinkle: 0.5,
            },
            seed: "1".to_owned(),
            instance: crate::styles::hanabi::types::next_burst_instance(),
            scale: 1.0,
            squash: 1.0,
            rotation: 0.0,
        };
        use crate::styles::hanabi::burst_plan::BurstEnv;
        use crate::styles::hanabi::color::{ColorMode, resolve_palette};
        use crate::styles::hanabi::types::PaletteRole;
        let palette = resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x0b0d24, ColorMode::Vivid);
        let plan = plan_burst(&event, &palette, BurstEnv { unit: 400.0, amount: 1.0 });
        let mut max_flash = 0usize;
        for k in 0..80 {
            let time = 2.0 + k as f64 * 0.025;
            let sprites = draw_bursts(&[plan.clone()], time, 4000);
            let flashes = sprites.iter().filter(|s| matches!(s.texture, SparkTexture::Flash)).count();
            max_flash = max_flash.max(flashes);
        }
        eprintln!("max flash sprites in scan: {max_flash}");
        assert!(max_flash > 0, "flashes appear shortly after ignition");
    }
}
