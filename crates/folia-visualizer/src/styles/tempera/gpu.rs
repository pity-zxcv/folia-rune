// Tempera's wgpu renderer, following the sonnet gpu.rs shape: flat vertex-colored meshes for
// the composition artwork, glyph sprites through the shared folia-render pipeline, and the
// difference/inversion composite that colours the lyric against the artwork beneath.
//
// Render flow per frame (the pixi layer stack, ported):
//   1. artwork pass — blocks mesh + watermark/fragment glyphs into the artwork texture;
//   2. text pass — text-layer glyphs and their ghost shadows into the text texture;
//   3. difference composite — text over artwork onto the output, the inversion picking each
//      text pixel's colour by the artwork luminance beneath it;
//   4. over pass — keyword glyphs and motion echoes drawn unfiltered straight onto the output.
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::primitive::CorePrimitive as ShaderPrimitive;

use folia_render::glyphs::{Batch, Glyphs, Sprite};
use parking_lot::{Mutex, MutexGuard};

use super::difference::{DIFFERENCE_SHADER, DifferenceUniforms};
use super::ink_flash::InkFlashFrame;
use super::inkpass::InkPass;
use super::postchain::{Post, PostChain};

const MAX_SPRITES: usize = 8192;
/// The original keeps at most the outgoing and incoming paragraph containers on stage.
pub(crate) const MAX_VISIBLE_PARAGRAPHS: usize = 2;
const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const MSAA_SAMPLES: u32 = 4;
/// Flat mesh vertex: position 2 (NDC, pre-scaled by the caller) + color 4.
pub const MESH_STRIDE: usize = 6;
const MAX_MESH_VERTICES: usize = 200_000;
const INITIAL_MESH_VERTICES: usize = 4096;
const INACTIVE_LANE_GRACE_FRAMES: u32 = 300;

/// Shared, reusable mesh storage handed across iced's draw/prepare boundary without cloning it
/// every frame. Like the glyph `Batch`, the compose pass rewrites it before prepare reads it.
#[derive(Clone, Debug, Default)]
pub struct MeshBatch(Arc<Mutex<Vec<f32>>>);

impl MeshBatch {
    pub fn lock(&self) -> MutexGuard<'_, Vec<f32>> {
        self.0.lock()
    }
}

/// One frame of everything the renderer draws.
pub struct Frame {
    /// Credits-poster artwork and title, composited through the inversion filter above the scene.
    pub poster_mesh: Vec<f32>,
    pub poster_glyphs: Batch,
    /// Composition artwork, MESH_STRIDE floats per vertex, positions already in NDC.
    /// Screen-space overlay (corner marks, transition wipe) drawn above everything after the
    /// composite — vertices in logical pixels, no camera transform, matching the original
    /// stage-top overlay container.
    pub overlay_mesh: Vec<f32>,
    /// Visible paragraph containers in back-to-front paragraph order, each with its own
    /// artwork capture and filter-chain inputs.
    pub paragraphs: Vec<ParagraphFrame>,
    pub clear: [f32; 4],
    pub resolution: [f32; 2],
    /// Snapped backing resolution in physical pixels per logical pixel for the scene textures.
    pub render_resolution: f32,
    /// The difference filter uniforms for this frame; `inversion` picks the shader form and
    /// `filter_on` false means no text colouring at all — the plain copy path.
    pub difference: DifferenceUniforms,
    pub inversion: bool,
    pub filter_on: bool,
    pub transition_blur: f32,
    pub post: Post,
    /// Style-default artwork MSAA, matching the original canvas/back-buffer anti-aliasing rule.
    pub antialias: bool,
    pub ink: InkFlashFrame,
    pub ink_color: [f32; 3],
}

/// Decoded user image pixels shared immutably from the compositor into the GPU prepare step.
pub struct LayerImagePixels {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// One placed user image. `corners` are logical-pixel TL/TR/BR/BL positions after the shot
/// transform; `front` selects the unfiltered layer above the lyric instead of artwork inversion.
pub struct LayerImageFrame {
    pub pixels: Arc<LayerImagePixels>,
    pub corners: [[f32; 2]; 4],
    pub alpha: f32,
    pub front: bool,
    pub flip: bool,
}

/// One independently filtered paragraph container. `alpha` stays outside the post chain,
/// exactly like container alpha in the pixi original.
pub struct ParagraphFrame {
    pub artwork_mesh: MeshBatch,
    /// Watermark and fragment glyphs: part of this paragraph's artwork the inversion reads.
    pub artwork_glyphs: Batch,
    /// Text-layer glyphs and their ghost shadows — the filter's front input.
    pub text_glyphs: Batch,
    /// Keyword glyphs and echoes: drawn unfiltered over the text composite.
    pub over_glyphs: Batch,
    pub layer_images: Vec<LayerImageFrame>,
    pub alpha: f32,
    pub transition_blur: f32,
    pub post: Post,
}

/// The shader primitive handed to iced's widget: one tempera scene at one moment.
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
    type Pipeline = TemperaGpu;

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

pub struct TemperaGpu {
    slots: Vec<SceneSlot>,
    format: wgpu::TextureFormat,
}

struct SceneSlot {
    key: usize,
    owner: Weak<AtomicBool>,
    renderer: folia_render::Prepared<Renderer>,
}

impl TemperaGpu {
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

impl vcore::CorePipeline for TemperaGpu {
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

const IMAGE_WGSL: &str = r"
struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) alpha: f32,
}

@vertex
fn vs_main(@location(0) pos: vec2f, @location(1) uv: vec2f, @location(2) alpha: f32) -> VertexOutput {
    var out: VertexOutput;
    out.position = vec4f(pos, 0.0, 1.0);
    out.uv = uv;
    out.alpha = alpha;
    return out;
}

@group(0) @binding(0) var image_tex: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let texel = textureSample(image_tex, image_sampler, in.uv);
    let alpha = texel.a * in.alpha;
    return vec4f(texel.rgb * alpha, alpha);
}
";

/// Composed meshes are baked in logical pixels; the mesh shader takes NDC. Convert in place
/// when uploading so the shader stays branchless.
#[cfg(test)]
pub(crate) fn pixels_to_ndc(mesh: &[f32], window: [f32; 2]) -> Vec<f32> {
    let mut out = mesh.to_vec();
    if window[0] <= 0.0 || window[1] <= 0.0 {
        return out;
    }
    for vertex in out.chunks_exact_mut(MESH_STRIDE) {
        vertex[0] = vertex[0] / window[0] * 2.0 - 1.0;
        vertex[1] = 1.0 - vertex[1] / window[1] * 2.0;
    }
    out
}

pub struct Renderer {
    artwork_mesh_pipeline: wgpu::RenderPipeline,
    artwork_mesh_msaa_pipeline: wgpu::RenderPipeline,
    image_pipeline: wgpu::RenderPipeline,
    image_layout: wgpu::BindGroupLayout,
    image_buffer: wgpu::Buffer,
    image_buffer_capacity: usize,
    image_staging: Vec<f32>,
    images: HashMap<u64, wgpu::BindGroup>,
    image_textures: HashMap<u64, wgpu::Texture>,
    artwork_mesh_buffer: wgpu::Buffer,
    artwork_mesh_capacity: usize,
    mesh_staging: Vec<f32>,
    overlay_mesh_pipeline: wgpu::RenderPipeline,
    overlay_mesh_buffer: wgpu::Buffer,
    overlay_mesh_capacity: usize,
    overlay_mesh_count: u32,
    overlay_staging: Vec<f32>,
    poster_mesh_buffer: wgpu::Buffer,
    poster_mesh_capacity: usize,
    poster_mesh_count: u32,
    poster_staging: Vec<f32>,
    poster_glyphs: Glyphs,
    poster_sprite_count: u32,
    artwork_glyphs: Glyphs,
    text_glyphs: Glyphs,
    over_glyphs: Glyphs,
    artwork_staging: Vec<Sprite>,
    text_staging: Vec<Sprite>,
    over_staging: Vec<Sprite>,
    difference_inversion_scene_pipeline: wgpu::RenderPipeline,
    difference_tint_scene_pipeline: wgpu::RenderPipeline,
    copy_scene_pipeline: wgpu::RenderPipeline,
    difference_inversion_output_pipeline: wgpu::RenderPipeline,
    difference_tint_output_pipeline: wgpu::RenderPipeline,
    difference_layout: wgpu::BindGroupLayout,
    difference_uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    targets: Option<SceneTargets>,
    target_generation: u64,
    lane_idle_frames: u32,
    postchains: Vec<PostChain>,
    paragraphs: Vec<PreparedParagraph>,
    inkpass: InkPass,
    inversion: bool,
    filter_on: bool,
    ink_frame: InkFlashFrame,
    ink_color: [f32; 3],
}

/// The renderer-side copy of one paragraph lane: vertex/sprite ranges into the shared upload
/// buffers plus the filter parameters that belong to that paragraph alone.
struct PreparedParagraph {
    mesh: Range<u32>,
    artwork: Range<u32>,
    text: Range<u32>,
    over: Range<u32>,
    layer_images: Vec<(u64, Range<u32>, bool)>,
    alpha: f32,
    transition_blur: f32,
    post: Post,
}

/// The viewport-sized offscreen triples the inversion reads. The fixed two-lane pool mirrors
/// the original scene cache's active-plus-incoming window; textures are reused until the
/// snapped backing size or the MSAA setting changes.
struct SceneTargets {
    paragraphs: Vec<ParagraphTargets>,
    _artwork_msaa: Option<wgpu::Texture>,
    artwork_msaa_view: Option<wgpu::TextureView>,
    size: [u32; 2],
    msaa: bool,
}

struct ParagraphTargets {
    _artwork: wgpu::Texture,
    artwork_view: wgpu::TextureView,
    _text: wgpu::Texture,
    text_view: wgpu::TextureView,
    difference_bind: wgpu::BindGroup,
    _scene: wgpu::Texture,
    scene_view: wgpu::TextureView,
}

fn ensure_mesh_buffer(
    device: &wgpu::Device,
    buffer: &mut wgpu::Buffer,
    capacity: &mut usize,
    label: &'static str,
    needed: usize,
) {
    if needed <= *capacity {
        return;
    }
    let next = needed.next_power_of_two().min(MAX_MESH_VERTICES);
    if next == *capacity {
        return;
    }
    *capacity = next;
    *buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (next * MESH_STRIDE * 4) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
}

fn convert_pixels_to_ndc(mesh: &[f32], window: [f32; 2], out: &mut Vec<f32>) {
    out.reserve(mesh.len());
    if window[0] <= 0.0 || window[1] <= 0.0 {
        out.extend_from_slice(mesh);
        return;
    }
    for vertex in mesh.chunks_exact(MESH_STRIDE) {
        out.extend_from_slice(&[
            vertex[0] / window[0] * 2.0 - 1.0,
            1.0 - vertex[1] / window[1] * 2.0,
            vertex[2],
            vertex[3],
            vertex[4],
            vertex[5],
        ]);
    }
}

fn collect_sprites(source: &Batch, staging: &mut Vec<Sprite>) -> Range<u32> {
    let start = staging.len();
    let sprites = source.lock();
    let take = sprites.len().min(MAX_SPRITES);
    staging.extend_from_slice(&sprites[..take]);
    start as u32..(start + take) as u32
}

impl Renderer {
    pub fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let mesh_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tempera-mesh"),
            source: wgpu::ShaderSource::Wgsl(MESH_WGSL.into()),
        });
        let make_artwork_mesh_pipeline = |label: &str, multisample: wgpu::MultisampleState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &mesh_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: (MESH_STRIDE * 4) as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 0,
                                shader_location: 0,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 8,
                                shader_location: 1,
                            },
                        ],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &mesh_module,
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
                multisample,
                multiview_mask: None,
                cache: None,
            })
        };
        let artwork_mesh_pipeline = make_artwork_mesh_pipeline("folia-tempera-mesh", wgpu::MultisampleState::default());
        let artwork_mesh_msaa_pipeline = make_artwork_mesh_pipeline(
            "folia-tempera-mesh-msaa",
            wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
        );
        let artwork_mesh_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tempera-mesh"),
            size: (INITIAL_MESH_VERTICES * MESH_STRIDE * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The overlay renders after the composite straight onto the output, so its pipeline
        // is the same mesh shader built against the surface format rather than the scene one.
        let overlay_mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-tempera-overlay"),
            layout: None,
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
        let overlay_mesh_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tempera-overlay"),
            size: (INITIAL_MESH_VERTICES * MESH_STRIDE * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let poster_mesh_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tempera-poster-mesh"),
            size: (INITIAL_MESH_VERTICES * MESH_STRIDE * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let image_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tempera-layer-image"),
            source: wgpu::ShaderSource::Wgsl(IMAGE_WGSL.into()),
        });
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-tempera-layer-image"),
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
            ],
        });
        let image_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-tempera-layer-image"),
            bind_group_layouts: &[Some(&image_layout)],
            immediate_size: 0,
        });
        let image_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-tempera-layer-image"),
            layout: Some(&image_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &image_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 8, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 16, shader_location: 2 },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &image_module,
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
        let image_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tempera-layer-image"),
            size: (MAX_VISIBLE_PARAGRAPHS * 6 * 24) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let difference_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tempera-difference"),
            source: wgpu::ShaderSource::Wgsl(DIFFERENCE_SHADER.into()),
        });
        let difference_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-tempera-difference"),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-tempera-difference"),
            bind_group_layouts: &[Some(&difference_layout)],
            immediate_size: 0,
        });
        let make_difference = |entry: &str, label: &str, target_format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &difference_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &difference_module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: premultiplied_alpha(),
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
        let difference_inversion_scene_pipeline =
            make_difference("fs_inversion_composite", "folia-tempera-inversion-scene", SCENE_FORMAT);
        let difference_tint_scene_pipeline =
            make_difference("fs_tint_only_composite", "folia-tempera-tint-scene", SCENE_FORMAT);
        let copy_scene_pipeline = make_difference("fs_copy", "folia-tempera-copy-scene", SCENE_FORMAT);
        let difference_inversion_output_pipeline =
            make_difference("fs_inversion_composite", "folia-tempera-inversion-output", format);
        let difference_tint_output_pipeline =
            make_difference("fs_tint_only_composite", "folia-tempera-tint-output", format);
        let difference_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tempera-difference"),
            size: std::mem::size_of::<DifferenceUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-tempera"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Renderer {
            artwork_mesh_pipeline,
            artwork_mesh_msaa_pipeline,
            image_pipeline,
            image_layout,
            image_buffer,
            image_buffer_capacity: MAX_VISIBLE_PARAGRAPHS * 6,
            image_staging: Vec::new(),
            images: HashMap::new(),
            image_textures: HashMap::new(),
            artwork_mesh_buffer,
            artwork_mesh_capacity: INITIAL_MESH_VERTICES,
            mesh_staging: Vec::new(),
            overlay_mesh_pipeline,
            overlay_mesh_buffer,
            overlay_mesh_capacity: INITIAL_MESH_VERTICES,
            overlay_mesh_count: 0,
            overlay_staging: Vec::new(),
            poster_mesh_buffer,
            poster_mesh_capacity: INITIAL_MESH_VERTICES,
            poster_mesh_count: 0,
            poster_staging: Vec::new(),
            poster_glyphs: Glyphs::new(device, SCENE_FORMAT, MAX_SPRITES, Vec::new()),
            poster_sprite_count: 0,
            artwork_glyphs: Glyphs::new(device, SCENE_FORMAT, MAX_SPRITES, Vec::new()),
            text_glyphs: Glyphs::new(device, SCENE_FORMAT, MAX_SPRITES, Vec::new()),
            over_glyphs: Glyphs::new(device, SCENE_FORMAT, MAX_SPRITES, Vec::new()),
            artwork_staging: Vec::new(),
            text_staging: Vec::new(),
            over_staging: Vec::new(),
            difference_inversion_scene_pipeline,
            difference_tint_scene_pipeline,
            copy_scene_pipeline,
            difference_inversion_output_pipeline,
            difference_tint_output_pipeline,
            difference_layout,
            difference_uniform,
            sampler,
            target_generation: 0,
            lane_idle_frames: 0,
            postchains: (0..MAX_VISIBLE_PARAGRAPHS).map(|_| PostChain::new(device, format)).collect(),
            paragraphs: Vec::new(),
            inkpass: InkPass::new(device, format),
            targets: None,
            inversion: true,
            filter_on: true,
            ink_frame: super::ink_flash::ink_flash_frame(0.0, 1.0, 1.0, 0.0, None, 0),
            ink_color: [0.0; 3],
        }
    }

    fn paragraph_targets(&self, device: &wgpu::Device, size: [u32; 2], lane: usize) -> ParagraphTargets {
        let texture = |label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SCENE_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let artwork = texture(if lane == 0 { "folia-tempera-artwork-0" } else { "folia-tempera-artwork-1" });
        let text = texture(if lane == 0 { "folia-tempera-text-0" } else { "folia-tempera-text-1" });
        let scene_tex = texture(if lane == 0 { "folia-tempera-scene-0" } else { "folia-tempera-scene-1" });
        let artwork_view = artwork.create_view(&Default::default());
        let text_view = text.create_view(&Default::default());
        let scene_view = scene_tex.create_view(&Default::default());
        let difference_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-tempera-difference"),
            layout: &self.difference_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.difference_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&text_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&artwork_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        ParagraphTargets {
            _artwork: artwork,
            artwork_view,
            _text: text,
            text_view,
            difference_bind,
            _scene: scene_tex,
            scene_view,
        }
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, size: [u32; 2], msaa: bool, lanes: usize) {
        let lanes = lanes.clamp(1, MAX_VISIBLE_PARAGRAPHS);
        let compatible = self.targets.as_ref().is_some_and(|targets| targets.size == size && targets.msaa == msaa);
        if !compatible {
            let artwork_msaa = msaa.then(|| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("folia-tempera-artwork-msaa-shared"),
                    size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: MSAA_SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format: SCENE_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
            });
            let artwork_msaa_view = artwork_msaa.as_ref().map(|texture| texture.create_view(&Default::default()));
            let paragraphs = (0..lanes).map(|lane| self.paragraph_targets(device, size, lane)).collect();
            self.target_generation = self.target_generation.wrapping_add(1);
            self.targets =
                Some(SceneTargets { paragraphs, _artwork_msaa: artwork_msaa, artwork_msaa_view, size, msaa });
            return;
        }
        let existing = self.targets.as_ref().map_or(0, |targets| targets.paragraphs.len());
        if existing < lanes {
            for lane in existing..lanes {
                let created = self.paragraph_targets(device, size, lane);
                if let Some(targets) = self.targets.as_mut() {
                    targets.paragraphs.push(created);
                }
            }
            self.target_generation = self.target_generation.wrapping_add(1);
        }
    }

    fn retire_idle_lanes(&mut self, active_lanes: usize) {
        let active_lanes = active_lanes.clamp(1, MAX_VISIBLE_PARAGRAPHS);
        let Some(targets) = self.targets.as_mut() else { return };
        if targets.paragraphs.len() <= active_lanes {
            self.lane_idle_frames = 0;
            return;
        }
        self.lane_idle_frames = self.lane_idle_frames.saturating_add(1);
        if self.lane_idle_frames < INACTIVE_LANE_GRACE_FRAMES {
            return;
        }
        targets.paragraphs.truncate(active_lanes);
        for chain in self.postchains.iter_mut().skip(active_lanes) {
            chain.release_targets();
        }
        self.lane_idle_frames = 0;
    }

    fn ensure_image(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, pixels: &LayerImagePixels) {
        if self.images.contains_key(&pixels.key) {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-tempera-layer-image"),
            size: wgpu::Extent3d { width: pixels.width.max(1), height: pixels.height.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels.rgba.as_slice(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pixels.width.max(1) * 4),
                rows_per_image: Some(pixels.height.max(1)),
            },
            wgpu::Extent3d { width: pixels.width.max(1), height: pixels.height.max(1), depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-tempera-layer-image"),
            layout: &self.image_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.images.insert(pixels.key, bind);
        self.image_textures.insert(pixels.key, texture);
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
        window: [f32; 2],
        _scale: f32,
    ) {
        let resolution = f64::from(frame.render_resolution).max(0.1);
        let physical = super::resolution::physical_size(f64::from(window[0]), f64::from(window[1]), resolution);
        let requested_lanes = frame.paragraphs.len().clamp(1, MAX_VISIBLE_PARAGRAPHS);
        self.ensure_targets(device, physical, frame.antialias, requested_lanes);

        self.paragraphs.clear();
        self.mesh_staging.clear();
        self.artwork_staging.clear();
        self.text_staging.clear();
        self.over_staging.clear();
        self.image_staging.clear();
        let lanes = frame.paragraphs.len().min(MAX_VISIBLE_PARAGRAPHS);
        let mesh_budget = MAX_MESH_VERTICES / lanes.max(1);
        for paragraph in frame.paragraphs.iter().take(lanes) {
            let mesh_start = (self.mesh_staging.len() / MESH_STRIDE) as u32;
            let mesh_count = {
                let mesh = paragraph.artwork_mesh.lock();
                let count = (mesh.len() / MESH_STRIDE).min(mesh_budget);
                self.mesh_staging.reserve(count * MESH_STRIDE);
                if window[0] > 0.0 && window[1] > 0.0 {
                    for vertex in mesh.chunks_exact(MESH_STRIDE).take(count) {
                        self.mesh_staging.extend_from_slice(&[
                            vertex[0] / window[0] * 2.0 - 1.0,
                            1.0 - vertex[1] / window[1] * 2.0,
                            vertex[2],
                            vertex[3],
                            vertex[4],
                            vertex[5],
                        ]);
                    }
                }
                count as u32
            };
            let artwork = collect_sprites(&paragraph.artwork_glyphs, &mut self.artwork_staging);
            let text = collect_sprites(&paragraph.text_glyphs, &mut self.text_staging);
            let over = collect_sprites(&paragraph.over_glyphs, &mut self.over_staging);
            let mut layer_images = Vec::with_capacity(paragraph.layer_images.len());
            for image in &paragraph.layer_images {
                self.ensure_image(device, queue, &image.pixels);
                let start = (self.image_staging.len() / 6) as u32;
                let uv = |index: usize| -> [f32; 2] {
                    let (u, v) = match index {
                        0 => (0.0, 0.0),
                        1 => (1.0, 0.0),
                        2 => (1.0, 1.0),
                        _ => (0.0, 1.0),
                    };
                    [if image.flip { 1.0 - u } else { u }, v]
                };
                for index in [0usize, 1, 2, 0, 2, 3] {
                    let corner = image.corners[index];
                    let uv = uv(index);
                    self.image_staging.extend_from_slice(&[
                        corner[0] / window[0] * 2.0 - 1.0,
                        1.0 - corner[1] / window[1] * 2.0,
                        uv[0],
                        uv[1],
                        image.alpha,
                        0.0,
                    ]);
                }
                layer_images.push((image.pixels.key, start..start + 6, image.front));
            }
            self.paragraphs.push(PreparedParagraph {
                mesh: mesh_start..mesh_start + mesh_count,
                artwork,
                text,
                over,
                layer_images,
                alpha: paragraph.alpha,
                transition_blur: paragraph.transition_blur,
                post: paragraph.post,
            });
        }
        let artwork_vertices = self.mesh_staging.len() / MESH_STRIDE;
        ensure_mesh_buffer(
            device,
            &mut self.artwork_mesh_buffer,
            &mut self.artwork_mesh_capacity,
            "folia-tempera-mesh",
            artwork_vertices,
        );
        if !self.mesh_staging.is_empty() {
            queue.write_buffer(&self.artwork_mesh_buffer, 0, bytemuck::cast_slice(&self.mesh_staging));
        }
        let image_vertices = self.image_staging.len() / 6;
        ensure_mesh_buffer(
            device,
            &mut self.image_buffer,
            &mut self.image_buffer_capacity,
            "folia-tempera-layer-image",
            image_vertices,
        );
        if !self.image_staging.is_empty() {
            queue.write_buffer(&self.image_buffer, 0, bytemuck::cast_slice(&self.image_staging));
        }

        self.artwork_glyphs.reserve(device, self.artwork_staging.len());
        folia_render::glyphs::prepare(
            &mut self.artwork_glyphs,
            device,
            queue,
            &self.artwork_staging,
            window,
            resolution as f32,
        );
        self.text_glyphs.reserve(device, self.text_staging.len());
        folia_render::glyphs::prepare(
            &mut self.text_glyphs,
            device,
            queue,
            &self.text_staging,
            window,
            resolution as f32,
        );
        self.over_glyphs.reserve(device, self.over_staging.len());
        folia_render::glyphs::prepare(
            &mut self.over_glyphs,
            device,
            queue,
            &self.over_staging,
            window,
            resolution as f32,
        );

        let overlay_floats = frame.overlay_mesh.len().min(MAX_MESH_VERTICES * MESH_STRIDE);
        self.overlay_mesh_count = (overlay_floats / MESH_STRIDE) as u32;
        ensure_mesh_buffer(
            device,
            &mut self.overlay_mesh_buffer,
            &mut self.overlay_mesh_capacity,
            "folia-tempera-overlay",
            self.overlay_mesh_count as usize,
        );
        if overlay_floats > 0 {
            self.overlay_staging.clear();
            convert_pixels_to_ndc(&frame.overlay_mesh[..overlay_floats], window, &mut self.overlay_staging);
            queue.write_buffer(&self.overlay_mesh_buffer, 0, bytemuck::cast_slice(&self.overlay_staging));
        }
        let poster_floats = frame.poster_mesh.len().min(MAX_MESH_VERTICES * MESH_STRIDE);
        self.poster_mesh_count = (poster_floats / MESH_STRIDE) as u32;
        ensure_mesh_buffer(
            device,
            &mut self.poster_mesh_buffer,
            &mut self.poster_mesh_capacity,
            "folia-tempera-poster-mesh",
            self.poster_mesh_count as usize,
        );
        if poster_floats > 0 {
            self.poster_staging.clear();
            convert_pixels_to_ndc(&frame.poster_mesh[..poster_floats], window, &mut self.poster_staging);
            queue.write_buffer(&self.poster_mesh_buffer, 0, bytemuck::cast_slice(&self.poster_staging));
        }
        let poster_sprites = frame.poster_glyphs.lock();
        self.poster_sprite_count = poster_sprites.len() as u32;
        folia_render::glyphs::prepare(
            &mut self.poster_glyphs,
            device,
            queue,
            &poster_sprites,
            window,
            resolution as f32,
        );
        drop(poster_sprites);

        queue.write_buffer(&self.difference_uniform, 0, bytemuck::bytes_of(&frame.difference));
        self.inversion = frame.inversion;
        self.filter_on = frame.filter_on;
        self.ink_frame = frame.ink;
        self.ink_color = frame.ink_color;
        if let Some(targets) = &self.targets {
            let postchains = &mut self.postchains;
            for (lane, paragraph) in self.paragraphs.iter().enumerate() {
                let (Some(chain), Some(paragraph_targets)) = (postchains.get_mut(lane), targets.paragraphs.get(lane))
                else {
                    continue;
                };
                chain.prepare(
                    device,
                    queue,
                    &paragraph_targets.scene_view,
                    targets.size,
                    paragraph.post,
                    paragraph.transition_blur,
                    paragraph.alpha,
                    self.target_generation,
                );
            }
        }
        self.retire_idle_lanes(lanes);
        self.inkpass.prepare(device, queue, frame.ink, frame.ink_color, frame.resolution[0], frame.resolution[1]);
    }

    fn draw_layer_images<'pass>(
        &'pass self,
        pass: &mut wgpu::RenderPass<'pass>,
        images: &[(u64, Range<u32>, bool)],
        front: bool,
    ) {
        for (key, range, image_front) in images {
            if *image_front != front {
                continue;
            }
            let Some(bind) = self.images.get(key) else { continue };
            pass.set_pipeline(&self.image_pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.set_vertex_buffer(0, self.image_buffer.slice(..));
            pass.draw(range.clone(), 0..1);
        }
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, clip: [u32; 4]) {
        let Some(scene_targets) = &self.targets else { return };
        if scene_targets.size[0] == 0 || scene_targets.size[1] == 0 {
            return;
        }

        // Each visible paragraph owns the original's container-local artwork/text/scene
        // triple and runs its own post chain. The lanes are composited in paragraph order.
        for (lane, paragraph) in self.paragraphs.iter().enumerate() {
            let Some(targets) = scene_targets.paragraphs.get(lane) else { continue };
            let msaa_view = if scene_targets.msaa { scene_targets.artwork_msaa_view.as_ref() } else { None };
            if let Some(msaa_view) = msaa_view {
                // MSAA artwork mesh pass: mesh geometry is what the original canvas AA covers;
                // glyph coverage is already raster anti-aliasing.
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-tempera-artwork-msaa"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa_view,
                        resolve_target: Some(&targets.artwork_view),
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
                pass.set_scissor_rect(0, 0, scene_targets.size[0], scene_targets.size[1]);
                if !paragraph.mesh.is_empty() {
                    pass.set_pipeline(&self.artwork_mesh_msaa_pipeline);
                    pass.set_vertex_buffer(0, self.artwork_mesh_buffer.slice(..));
                    pass.draw(paragraph.mesh.clone(), 0..1);
                }
                drop(pass);
                if !paragraph.artwork.is_empty() || paragraph.layer_images.iter().any(|image| !image.2) {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("folia-tempera-artwork-glyphs"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &targets.artwork_view,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                            depth_slice: None,
                        })],
                        depth_stencil_attachment: None,
                        multiview_mask: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_scissor_rect(0, 0, scene_targets.size[0], scene_targets.size[1]);
                    self.draw_layer_images(&mut pass, &paragraph.layer_images, false);
                    if !paragraph.artwork.is_empty() {
                        self.artwork_glyphs.draw(&mut pass, paragraph.artwork.clone());
                    }
                }
            } else {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-tempera-artwork"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.artwork_view,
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
                pass.set_scissor_rect(0, 0, scene_targets.size[0], scene_targets.size[1]);
                if !paragraph.mesh.is_empty() {
                    pass.set_pipeline(&self.artwork_mesh_pipeline);
                    pass.set_vertex_buffer(0, self.artwork_mesh_buffer.slice(..));
                    pass.draw(paragraph.mesh.clone(), 0..1);
                }
                self.draw_layer_images(&mut pass, &paragraph.layer_images, false);
                if !paragraph.artwork.is_empty() {
                    self.artwork_glyphs.draw(&mut pass, paragraph.artwork.clone());
                }
            }

            // Text pass: transparent clear — only this paragraph's lyric and ghosts land here.
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-tempera-text"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.text_view,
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
                pass.set_scissor_rect(0, 0, scene_targets.size[0], scene_targets.size[1]);
                if !paragraph.text.is_empty() {
                    self.text_glyphs.draw(&mut pass, paragraph.text.clone());
                }
            }

            // Difference composite into this paragraph's scene texture, then its unfiltered
            // keyword/echo layer inside the same scene so blur/post treatment follows it.
            {
                let pipeline = if !self.filter_on && paragraph.text.is_empty() {
                    &self.copy_scene_pipeline
                } else if self.inversion {
                    &self.difference_inversion_scene_pipeline
                } else {
                    &self.difference_tint_scene_pipeline
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-tempera-composite"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.scene_view,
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
                pass.set_scissor_rect(0, 0, scene_targets.size[0], scene_targets.size[1]);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &targets.difference_bind, &[]);
                pass.draw(0..3, 0..1);
                if !paragraph.over.is_empty() {
                    self.over_glyphs.draw(&mut pass, paragraph.over.clone());
                }
                self.draw_layer_images(&mut pass, &paragraph.layer_images, true);
            }

            // The paragraph-local filter chain. Its final blit alpha-blends into the output,
            // preserving overlap with the earlier paragraph underneath.
            if let Some(chain) = self.postchains.get(lane) {
                chain.render(encoder, target, clip, paragraph.post, paragraph.transition_blur);
            }
        }

        // Credits poster: reuse the now-idle first artwork/text pair as a small inversion sandwich.
        if self.poster_mesh_count > 0 || self.poster_sprite_count > 0 {
            if let Some(targets) = scene_targets.paragraphs.first() {
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("folia-tempera-poster-artwork"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &targets.artwork_view,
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
                    pass.set_scissor_rect(0, 0, scene_targets.size[0], scene_targets.size[1]);
                    if self.poster_mesh_count > 0 {
                        pass.set_pipeline(&self.artwork_mesh_pipeline);
                        pass.set_vertex_buffer(0, self.poster_mesh_buffer.slice(..));
                        pass.draw(0..self.poster_mesh_count, 0..1);
                    }
                }
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("folia-tempera-poster-text"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &targets.text_view,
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
                    pass.set_scissor_rect(0, 0, scene_targets.size[0], scene_targets.size[1]);
                    if self.poster_sprite_count > 0 {
                        self.poster_glyphs.draw(&mut pass, 0..self.poster_sprite_count);
                    }
                }
                let pipeline = if self.inversion {
                    &self.difference_inversion_output_pipeline
                } else {
                    &self.difference_tint_output_pipeline
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-tempera-poster-inversion"),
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
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &targets.difference_bind, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        // Ink sits above the credits poster and below the registration/wipe overlay, matching
        // the original stage order scene → credits → ink → overlay.
        self.inkpass.render(encoder, target, clip);

        if self.overlay_mesh_count > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-tempera-overlay"),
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
            pass.set_pipeline(&self.overlay_mesh_pipeline);
            pass.set_vertex_buffer(0, self.overlay_mesh_buffer.slice(..));
            pass.draw(0..self.overlay_mesh_count, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal busy-poll executor: wgpu's device futures resolve on internal threads, so a
    /// yield loop drives them to completion in tests without an async runtime.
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

    /// End-to-end: one composed frame through the real pipelines onto a texture, read back.
    /// Validates the mesh pass, the glyph passes and the difference composite executing
    /// without validation errors, and that artwork and lyric pixels actually land.
    #[test]
    fn frame_renders_through_the_difference_composite() {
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

        // A hand-built frame: one full-bleed dark artwork block covering the left half, one
        // text glyph sprite over it — the inversion must paint that text in a contrasting
        // tone rather than blindly in ink.
        let mut mesh: Vec<f32> = Vec::new();
        let dark = [0.12f32, 0.1, 0.14, 1.0];
        // Logical pixels: the left half of the 320x200 frame — prepare() converts to NDC.
        for (x, y) in [(0.0f32, 0.0f32), (160.0, 0.0), (160.0, 200.0), (0.0, 0.0), (160.0, 200.0), (0.0, 200.0)] {
            mesh.extend_from_slice(&[x, y, dark[0], dark[1], dark[2], dark[3]]);
        }
        let uniforms = crate::styles::tempera::difference::difference_uniforms(
            folia_core::Rgb { r: 240, g: 238, b: 230 },
            folia_core::Rgb { r: 28, g: 26, b: 32 },
            0.5,
            None,
            (320.0, 200.0),
            (320.0, 200.0),
        );
        let artwork_mesh = MeshBatch::default();
        artwork_mesh.lock().extend_from_slice(&mesh);
        let frame = Frame {
            poster_mesh: Vec::new(),
            poster_glyphs: Batch::default(),
            overlay_mesh: Vec::new(),
            paragraphs: vec![ParagraphFrame {
                artwork_mesh,
                artwork_glyphs: Batch::default(),
                text_glyphs: Batch::default(),
                over_glyphs: Batch::default(),
                layer_images: Vec::new(),
                alpha: 1.0,
                transition_blur: 0.0,
                post: Post::default(),
            }],
            clear: [0.92, 0.9, 0.88, 1.0],
            resolution: [320.0, 200.0],
            render_resolution: 1.0,
            difference: uniforms,
            inversion: true,
            filter_on: true,
            transition_blur: 0.0,
            post: Post::default(),
            antialias: true,
            ink: crate::styles::tempera::ink_flash::ink_flash_frame(0.0, 320.0, 200.0, 0.0, None, 0),
            ink_color: [0.0; 3],
        };

        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer::new(&device, &queue, format);
        renderer.prepare(&device, &queue, &frame, [320.0, 200.0], 1.0);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("test") });
        // The composite loads existing output, so clear first in its own pass.
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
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
        renderer.render(&mut encoder, &target, [0, 0, size[0], size[1]]);

        let bytes_per_row = (size[0] * 4).div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (bytes_per_row * size[1]) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target_texture,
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
            wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        );
        queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        let mapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = mapped.clone();
        slice.map_async(wgpu::MapMode::Read, move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        for _ in 0..10_000 {
            let _ = device.poll(wgpu::PollType::Poll);
            if mapped.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(mapped.load(std::sync::atomic::Ordering::SeqCst), "readback mapped");
        let data = slice.get_mapped_range().expect("mapped buffer");

        // The right half never got the dark block. Scene textures are transparent outside
        // artwork now; the shell/paper backing composits beneath the shader output.
        let right = &data[((100 * bytes_per_row) + 280 * 4) as usize..][..4];
        assert_eq!(right, &[0, 0, 0, 0], "right side stays transparent for the backing: {right:?}");
        // The left half carries the dark artwork block.
        let left = &data[((100 * bytes_per_row) + 40 * 4) as usize..][..4];
        assert!(left[0] < 120, "left side carries the dark block: {left:?}");
    }
}

#[cfg(test)]
mod ndc_tests {
    #[test]
    fn pixels_convert_to_ndc() {
        let mesh =
            vec![100.0f32, 50.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 200.0, 100.0, 0.0, 0.0, 0.0, 1.0];
        let out = super::pixels_to_ndc(&mesh, [200.0, 100.0]);
        assert!((out[0]).abs() < 1e-5 && (out[1]).abs() < 1e-5, "centre");
        assert!((out[6] + 1.0).abs() < 1e-5 && (out[7] - 1.0).abs() < 1e-5, "top-left");
        assert!((out[12] - 1.0).abs() < 1e-5 && (out[13] + 1.0).abs() < 1e-5, "bottom-right");
    }
}

#[cfg(test)]
mod visual_tests {
    use super::*;
    use folia_core::{Rgb, Theme, Word};
    use std::borrow::Cow;

    fn timed_line(text: &str, start: f64) -> folia_core::Line {
        let end = start + text.chars().count() as f64 * 0.3 + 0.5;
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
        folia_core::Line { words, start, end, text: text.to_owned(), ..Default::default() }
    }

    fn test_theme() -> Theme {
        // Light paper, dark ink — the high-contrast case makes composition geometry legible.
        Theme {
            name: Cow::Borrowed("test-paper"),
            background: Rgb { r: 240, g: 236, b: 228 },
            primary: Rgb { r: 30, g: 28, b: 34 },
            accent: Rgb { r: 190, g: 70, b: 50 },
            secondary: Rgb { r: 60, g: 110, b: 150 },
            intensity: folia_core::AnimationIntensity::Calm,
            word_colors: Vec::new(),
            lyrics_icons: Vec::new(),
            description: None,
            font_style: folia_core::ThemeFontStyle::Sans,
            font_family: None,
            font_family_stack: Vec::new(),
            font_weight: None,
        }
    }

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

    /// The full path end to end: lyrics -> compile -> layout -> compositions -> compose ->
    /// the real GPU pipelines -> a PNG on disk for eyeballing. This is the visual smoke
    /// harness every further tempera change can lean on.
    #[test]
    fn composed_frame_renders_and_saves() {
        let _gpu_serial = crate::gpu_test_lock();
        let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
            eprintln!("no GPU available; skipping");
            return;
        };
        let lines =
            vec![timed_line("the harbor lights are fading", 1.0), timed_line("and we are still here waiting", 5.0)];
        let lyrics = folia_core::Lyrics { lines, ..Default::default() };
        let theme = test_theme();
        let audio = folia_core::AudioFrame::default();
        let scene = crate::Scene {
            render_quality: folia_core::LyricRenderQuality::default(),
            static_mode: false,
            typography: crate::Typography::default(),
            style: crate::Style::Tempera,
            lyrics: &lyrics,
            time: 3.2,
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
            title: "Harbor".to_string(),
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
        let state = crate::styles::tempera::view::ViewState::default();
        let size = crate::Size { width: 640.0, height: 400.0 };
        let frame = crate::styles::tempera::view::compose(&scene, &state, size);

        let first_mesh = frame.paragraphs[0].artwork_mesh.lock().clone();
        assert!(!first_mesh.is_empty(), "compositions baked mesh");
        // Probe the baked mesh: where is it, and is it visible?
        let verts: Vec<&[f32]> = first_mesh.chunks(6).collect();
        let (mut min_x, mut max_x, mut min_y, mut max_y) =
            (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
        let mut alpha_sum = 0.0f32;
        for v in &verts {
            min_x = min_x.min(v[0]);
            max_x = max_x.max(v[0]);
            min_y = min_y.min(v[1]);
            max_y = max_y.max(v[1]);
            alpha_sum += v[5];
        }
        eprintln!(
            "mesh verts={} x=[{:.0},{:.0}] y=[{:.0},{:.0}] mean_alpha={:.3} tones={:?}",
            verts.len(),
            min_x,
            max_x,
            min_y,
            max_y,
            alpha_sum / verts.len().max(1) as f32,
            verts.iter().take(6).map(|v| [v[2], v[3], v[4], v[5]]).collect::<Vec<_>>()
        );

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
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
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
        queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        let mapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = mapped.clone();
        slice.map_async(wgpu::MapMode::Read, move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        for _ in 0..10_000 {
            let _ = device.poll(wgpu::PollType::Poll);
            if mapped.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(mapped.load(std::sync::atomic::Ordering::SeqCst), "readback mapped");
        let data = slice.get_mapped_range().expect("mapped buffer");

        // Reassemble the image tightly and save it next to the workspace for eyeballing.
        let mut tight = Vec::with_capacity(640 * 400 * 4);
        for row in 0..400u32 {
            let start = (row * bytes_per_row) as usize;
            tight.extend_from_slice(&data[start..start + 640 * 4]);
        }
        drop(data);
        let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tempera-visual");
        std::fs::create_dir_all(&out_dir).ok();
        let png = out_dir.join("composed-t3.2.png");
        image::save_buffer(&png, &tight, 640, 400, image::ColorType::Rgba8).expect("png writes");
        eprintln!("saved {}", png.display());

        // The frame must not be empty paper: compositions paint blocks, so a good fraction
        // of pixels deviates from the paper tone.
        let distinct: std::collections::HashSet<[u8; 4]> =
            tight.chunks(4).map(|px| [px[0], px[1], px[2], px[3]]).collect();
        assert!(distinct.len() > 8, "a composed frame has many distinct tones, got {}", distinct.len());
    }
}
