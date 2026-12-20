//! The canvas rasterizer — moved from `folia-render::scene`.
//!
//! Records [`crate::canvas::Geometry`] into a [`SceneData`] draw list (solid/gradient
//! vertex batches, image instances, glyph sprites) and rasterizes it through
//! [`SceneGpu`]'s three pipelines into an offscreen texture. `folia-render` keeps a
//! thin iced-side shim (`Program`/`Pass`) that converts `iced_wgpu` items and wires
//! the resulting texture into the glass-blur underlay; this module is the
//! UI-framework-free canonical implementation.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::PoisonError;

use parking_lot::Mutex;

use crate::core::image::{Handle, Id};
use crate::core::text::{Alignment, Shaping};
use crate::core::{Font, Pixels, Rectangle, Size, alignment};
use crate::image::Image;
use crate::mesh::Mesh;
use crate::primitive::CorePipeline;
use crate::text::Text;
use crate::Geometry;

use folia_render_text::glyphs::{Glyphs, Mark, ShapedGlyph, Sprite};

const SHADER: &str = include_str!("../shaders/scene.wgsl");
const SCREEN_BYTES: usize = 16;
const SOLID_STRIDE: u64 = 24;
const GRADIENT_STRIDE: u64 = 104;
const IMAGE_STRIDE: u64 = 64;
const MAX_SPRITES: usize = 8192;
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const TEXT_CACHE: usize = 64;
const IDLE_TRIMS: u32 = 120;

const SOLID_ATTRS: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 8, shader_location: 1 },
];

const GRADIENT_ATTRS: [wgpu::VertexAttribute; 7] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x4, offset: 8, shader_location: 1 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x4, offset: 24, shader_location: 2 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x4, offset: 40, shader_location: 3 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x4, offset: 56, shader_location: 4 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x4, offset: 72, shader_location: 5 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 88, shader_location: 6 },
];

const IMAGE_ATTRS: [wgpu::VertexAttribute; 6] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 8, shader_location: 1 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 24, shader_location: 2 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 40, shader_location: 3 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 56, shader_location: 4 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 60, shader_location: 5 },
];

/// A single indexed draw call over the shared solid/gradient vertex pool.
#[derive(Debug)]
pub struct MeshDraw {
    pub gradient: bool,
    pub first: u32,
    pub count: u32,
    pub clip: [f32; 4],
}

/// Decoded RGBA pixels waiting to be uploaded — the only image payload the
/// rasterizer can draw. Other [`Handle`] kinds record `key` only.
#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: crate::core::Bytes,
}

/// An instanced quad draw for a recorded image.
#[derive(Debug)]
pub struct ImageDraw {
    /// Hash of the recorded handle — the texture-cache key.
    pub key: u64,
    /// The RGBA payload, when the handle carries inline pixels.
    pub image: Option<RgbaImage>,
    pub bounds: [f32; 4],
    pub clip: [f32; 4],
    pub radius: [f32; 4],
    pub rotation: f32,
    pub opacity: f32,
}

/// A glyph-sprite range draw.
#[derive(Debug)]
pub struct TextDraw {
    pub first: u32,
    pub count: u32,
    pub clip: [f32; 4],
}

/// One shaped glyph placed in scene space.
#[derive(Debug)]
pub struct Placed {
    pub glyph: ShapedGlyph,
    pub pen: [f32; 2],
    pub size: f32,
}

/// A laid-out text item: its minimum bounds plus placed glyphs.
#[derive(Debug)]
pub struct TextLayout {
    pub min: Size,
    pub glyphs: Vec<Placed>,
}

/// The recorded picture: vertex pools, draw ranges, sprites, and a rolling hash
/// so hosts can cheaply detect content changes.
#[derive(Debug)]
pub struct SceneData {
    pub solid: Vec<u8>,
    pub solid_indices: Vec<u32>,
    pub gradient: Vec<u8>,
    pub gradient_indices: Vec<u32>,
    pub meshes: Vec<MeshDraw>,
    pub images: Vec<ImageDraw>,
    pub texts: Vec<TextDraw>,
    pub sprites: Vec<Sprite>,
    pub layouts: Vec<(u64, std::sync::Arc<TextLayout>)>,
    pub hash: u64,
    pub frame: u64,
    pub valid: bool,
}

impl SceneData {
    const fn new() -> Self {
        Self {
            solid: Vec::new(),
            solid_indices: Vec::new(),
            gradient: Vec::new(),
            gradient_indices: Vec::new(),
            meshes: Vec::new(),
            images: Vec::new(),
            texts: Vec::new(),
            sprites: Vec::new(),
            layouts: Vec::new(),
            hash: 0,
            frame: 0,
            valid: false,
        }
    }
}

impl Default for SceneData {
    fn default() -> Self {
        Self::new()
    }
}

/// The global capture target: `record*` writes here, [`SceneGpu::prepare_scene`]
/// reads. Later layers paint over earlier ones.
static SCENE: Mutex<SceneData> = Mutex::new(SceneData::new());

/// Locks the captured scene draw list.
pub fn scene() -> parking_lot::MutexGuard<'static, SceneData> {
    SCENE.lock()
}

/// Records `geometries` as the whole picture.
///
/// `active` mirrors the original glass-blur gate: when `false` the scene is
/// cleared and marked invalid (the GPU side goes idle and releases targets).
pub fn record(geometries: &[Geometry], active: bool) {
    record_layers(&[geometries], active);
}

/// Records `layers` from back to front. A later record replaces the whole picture.
pub fn record_layers(layers: &[&[Geometry]], active: bool) {
    let mut data = SCENE.lock();
    clear(&mut data);
    data.valid = false;
    if !active {
        return;
    }
    data.frame = data.frame.wrapping_add(1);
    let mut hash = Fnv(0xcbf2_9ce4_8422_2325);
    for geometries in layers {
        for geometry in *geometries {
            capture_geometry(&mut data, geometry, &mut hash);
        }
    }
    data.hash = hash.finish();
    data.valid = true;
}

/// Captures one [`Geometry`] into the draw list — `Cached` variants are
/// flattened through [`Geometry::flatten`].
fn capture_geometry(data: &mut SceneData, geometry: &Geometry, hash: &mut Fnv) {
    let flat = geometry.flatten();
    for mesh in flat.meshes.as_slice() {
        capture_mesh(data, mesh, hash);
    }
    for image in flat.images.as_slice() {
        capture_image(data, image, hash);
    }
    for text in flat.text.as_slice() {
        capture_text(data, text, hash);
    }
}

fn clear(data: &mut SceneData) {
    data.solid.clear();
    data.solid_indices.clear();
    data.gradient.clear();
    data.gradient_indices.clear();
    data.meshes.clear();
    data.images.clear();
    data.texts.clear();
    data.sprites.clear();
}

/// Appends a [`Mesh`] to the vertex pools + draw list.
pub fn capture_mesh(data: &mut SceneData, mesh: &Mesh, hash: &mut Fnv) {
    match mesh {
        Mesh::Solid { buffers, clip_bounds, .. } => {
            let base = (data.solid.len() / SOLID_STRIDE as usize) as u32;
            data.solid.extend_from_slice(bytemuck::cast_slice(&buffers.vertices));
            let count = buffers.indices.len() as u32;
            data.solid_indices.extend(buffers.indices.iter().map(|index| index + base));
            hash.write(bytemuck::cast_slice(&buffers.vertices));
            hash.write(&buffers.indices.len().to_le_bytes());
            hash_clip(hash, *clip_bounds);
            data.meshes.push(MeshDraw {
                gradient: false,
                first: data.solid_indices.len() as u32 - count,
                count,
                clip: clip(*clip_bounds),
            });
        }
        Mesh::Gradient { buffers, clip_bounds, .. } => {
            let base = (data.gradient.len() / GRADIENT_STRIDE as usize) as u32;
            data.gradient.extend_from_slice(bytemuck::cast_slice(&buffers.vertices));
            let count = buffers.indices.len() as u32;
            data.gradient_indices.extend(buffers.indices.iter().map(|index| index + base));
            hash.write(bytemuck::cast_slice(&buffers.vertices));
            hash.write(&buffers.indices.len().to_le_bytes());
            hash_clip(hash, *clip_bounds);
            data.meshes.push(MeshDraw {
                gradient: true,
                first: data.gradient_indices.len() as u32 - count,
                count,
                clip: clip(*clip_bounds),
            });
        }
    }
}

/// Appends a mesh described by raw vertex bytes + indices (the shim path casts
/// `iced_wgpu` vertex buffers — the layouts are identical).
pub fn capture_mesh_raw(
    data: &mut SceneData,
    vertices: &[u8],
    indices: &[u32],
    gradient: bool,
    clip_rect: Rectangle,
    hash: &mut Fnv,
) {
    let stride = if gradient { GRADIENT_STRIDE } else { SOLID_STRIDE };
    let (pool, pool_indices) = if gradient {
        (&mut data.gradient, &mut data.gradient_indices)
    } else {
        (&mut data.solid, &mut data.solid_indices)
    };
    let base = (pool.len() / stride as usize) as u32;
    pool.extend_from_slice(vertices);
    let count = indices.len() as u32;
    pool_indices.extend(indices.iter().map(|index| index + base));
    hash.write(vertices);
    hash.write(&indices.len().to_le_bytes());
    hash_clip(hash, clip_rect);
    let first = pool_indices.len() as u32 - count;
    data.meshes.push(MeshDraw { gradient, first, count, clip: clip(clip_rect) });
}

pub fn hash_clip(hash: &mut Fnv, rect: Rectangle) {
    for value in [rect.x, rect.y, rect.width, rect.height] {
        hash.write_u64(u64::from(value.to_bits()));
    }
}

/// Appends an [`Image`] to the draw list. Only raster images are drawn;
/// `Vector` records nothing (same as the original).
pub fn capture_image(data: &mut SceneData, image: &Image, hash: &mut Fnv) {
    let Image::Raster { image, bounds, clip_bounds } = image else { return };
    let key = pack_id(&image.handle.id());
    let rgba = match &image.handle {
        Handle::Rgba { width, height, pixels, .. } => Some(RgbaImage {
            width: *width,
            height: *height,
            pixels: pixels.clone(),
        }),
        _ => None,
    };
    hash.write_u64(key);
    hash.write(&bounds.x.to_bits().to_le_bytes());
    hash.write(&bounds.y.to_bits().to_le_bytes());
    hash.write(&bounds.width.to_bits().to_le_bytes());
    hash.write(&bounds.height.to_bits().to_le_bytes());
    hash.write_u64(u64::from(image.rotation.0.to_bits()));
    hash.write_u64(u64::from(image.opacity.to_bits()));
    for radius in [
        image.border_radius.top_left,
        image.border_radius.top_right,
        image.border_radius.bottom_right,
        image.border_radius.bottom_left,
    ] {
        hash.write_u64(u64::from(radius.to_bits()));
    }
    hash_clip(hash, *clip_bounds);
    data.images.push(ImageDraw {
        key,
        image: rgba,
        bounds: [bounds.x, bounds.y, bounds.width, bounds.height],
        clip: clip(*clip_bounds),
        radius: [
            image.border_radius.top_left,
            image.border_radius.top_right,
            image.border_radius.bottom_right,
            image.border_radius.bottom_left,
        ],
        rotation: image.rotation.0,
        opacity: image.opacity,
    });
}

/// Appends an image described by its decomposed parts (the shim path — it
/// cannot construct a vendored [`Handle`] from `iced`'s opaque `Id`).
pub fn capture_image_desc(
    data: &mut SceneData,
    key: u64,
    image: Option<RgbaImage>,
    bounds: Rectangle,
    clip_rect: Rectangle,
    radius: [f32; 4],
    rotation: f32,
    opacity: f32,
    hash: &mut Fnv,
) {
    hash.write_u64(key);
    hash.write(&bounds.x.to_bits().to_le_bytes());
    hash.write(&bounds.y.to_bits().to_le_bytes());
    hash.write(&bounds.width.to_bits().to_le_bytes());
    hash.write(&bounds.height.to_bits().to_le_bytes());
    hash.write_u64(u64::from(rotation.to_bits()));
    hash.write_u64(u64::from(opacity.to_bits()));
    for r in radius {
        hash.write_u64(u64::from(r.to_bits()));
    }
    hash_clip(hash, clip_rect);
    data.images.push(ImageDraw {
        key,
        image,
        bounds: [bounds.x, bounds.y, bounds.width, bounds.height],
        clip: clip(clip_rect),
        radius,
        rotation,
        opacity,
    });
}

fn pack_id(id: &Id) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

/// Appends a [`Text`] item — `Cached` text lays out glyphs through the shared
/// font system into sprites; other variants record nothing.
pub fn capture_text(data: &mut SceneData, text: &Text, hash: &mut Fnv) {
    let Text::Cached { content, bounds, color, size, line_height, font, align_x, align_y, shaping, clip_bounds } =
        text;
    let request = TextRequest {
        key: text_key(content, *size, *line_height, *font, *align_x, *bounds, *shaping),
        content,
        size: *size,
        line_height: *line_height,
        font: *font,
        align_x: *align_x,
        bounds: *bounds,
        shaping: *shaping,
    };
    hash.write_u64(request.key);
    hash_text_position(hash, *bounds);
    for value in [color.r, color.g, color.b, color.a] {
        hash.write_u64(u64::from(value.to_bits()));
    }
    hash.write_u64(match align_y {
        alignment::Vertical::Top => 0,
        alignment::Vertical::Center => 1,
        alignment::Vertical::Bottom => 2,
    });
    hash_clip(hash, *clip_bounds);
    let first = data.sprites.len() as u32;
    let layout = layout_of(data, &request);
    let left = match align_x {
        Alignment::Center => bounds.x - layout.min.width / 2.0,
        Alignment::Right => bounds.x - layout.min.width,
        _ => bounds.x,
    };
    let top = match align_y {
        alignment::Vertical::Center => bounds.y - layout.min.height / 2.0,
        alignment::Vertical::Bottom => bounds.y - layout.min.height,
        alignment::Vertical::Top => bounds.y,
    };
    let ink = [color.r, color.g, color.b, color.a];
    for placed in &layout.glyphs {
        data.sprites.push(Sprite {
            mark: Mark::Glyph { glyph: placed.glyph, size: placed.size, outline: 0.0, max_scale: 3.0 },
            anchor: [left, top],
            pen: placed.pen,
            axes: [1.0, 0.0, 0.0, 1.0],
            color: ink,
        });
    }
    data.texts.push(TextDraw { first, count: layout.glyphs.len() as u32, clip: clip(*clip_bounds) });
}

/// Emits the sprites + [`TextDraw`] for an already-laid-out request (the shim
/// path — it owns iced-side text items converted to these primitives).
pub fn capture_text_layout(
    data: &mut SceneData,
    request: &TextRequest<'_>,
    color: [f32; 4],
    align_x: Alignment,
    align_y: alignment::Vertical,
    clip_rect: Rectangle,
    hash: &mut Fnv,
) {
    hash.write_u64(request.key);
    hash_text_position(hash, request.bounds);
    for value in color {
        hash.write_u64(u64::from(value.to_bits()));
    }
    hash.write_u64(match align_y {
        alignment::Vertical::Top => 0,
        alignment::Vertical::Center => 1,
        alignment::Vertical::Bottom => 2,
    });
    hash_clip(hash, clip_rect);
    let first = data.sprites.len() as u32;
    let layout = layout_of(data, request);
    let left = match align_x {
        Alignment::Center => request.bounds.x - layout.min.width / 2.0,
        Alignment::Right => request.bounds.x - layout.min.width,
        _ => request.bounds.x,
    };
    let top = match align_y {
        alignment::Vertical::Center => request.bounds.y - layout.min.height / 2.0,
        alignment::Vertical::Bottom => request.bounds.y - layout.min.height,
        alignment::Vertical::Top => request.bounds.y,
    };
    for placed in &layout.glyphs {
        data.sprites.push(Sprite {
            mark: Mark::Glyph { glyph: placed.glyph, size: placed.size, outline: 0.0, max_scale: 3.0 },
            anchor: [left, top],
            pen: placed.pen,
            axes: [1.0, 0.0, 0.0, 1.0],
            color,
        });
    }
    data.texts.push(TextDraw { first, count: layout.glyphs.len() as u32, clip: clip(clip_rect) });
}

/// The hashed identity of a text item — cached layouts are keyed by it.
pub struct TextRequest<'a> {
    pub key: u64,
    pub content: &'a str,
    pub size: Pixels,
    pub line_height: Pixels,
    pub font: Font,
    pub align_x: Alignment,
    pub bounds: Rectangle,
    pub shaping: Shaping,
}

/// Computes the layout key for a text item — the shim reuses it for `TextRequest`.
pub fn text_key(
    content: &str,
    size: Pixels,
    line_height: Pixels,
    font: Font,
    align_x: Alignment,
    bounds: Rectangle,
    shaping: Shaping,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut hasher);
    size.0.to_bits().hash(&mut hasher);
    line_height.0.to_bits().hash(&mut hasher);
    font.hash(&mut hasher);
    align_x.hash(&mut hasher);
    bounds.width.to_bits().hash(&mut hasher);
    bounds.height.to_bits().hash(&mut hasher);
    shaping.hash(&mut hasher);
    hasher.finish()
}

/// Text position is not part of the layout key, but it is still picture content:
/// moving otherwise-identical text must invalidate the scene hash.
fn hash_text_position(hash: &mut Fnv, bounds: Rectangle) {
    hash.write_u64(u64::from(bounds.x.to_bits()));
    hash.write_u64(u64::from(bounds.y.to_bits()));
}

/// Lays out `request` through the shared font system, cached by key.
///
/// Shapes in `folia_render_text`'s font system so the resulting `font_id`s are
/// valid for [`Glyphs::prepare`] — the two must always be the same system.
pub fn layout_of(data: &mut SceneData, request: &TextRequest<'_>) -> std::sync::Arc<TextLayout> {
    let TextRequest { key, content, size, line_height, font, align_x, bounds, shaping } = *request;
    if let Some((_, layout)) = data.layouts.iter().find(|(held, _)| *held == key) {
        return layout.clone();
    }
    let px = size.0;
    let line = line_height.0.max(f32::MIN_POSITIVE);
    let mut fonts = folia_render_text::font_system().write().unwrap_or_else(PoisonError::into_inner);
    let system = &mut *fonts;
    let mut buffer = cosmic_text::Buffer::new(system, cosmic_text::Metrics::new(px, line));
    buffer.set_size(system, Some(bounds.width), Some(bounds.height.max(line)));
    buffer.set_text(
        system,
        content,
        &folia_render_text::to_attributes(font),
        folia_render_text::text::to_shaping(shaping, content),
        None,
    );
    let min = folia_render_text::text::align(&mut buffer, system, align_x);
    let mut glyphs = Vec::new();
    for run in buffer.layout_runs() {
        for glyph in run.glyphs {
            let y = run.line_y + glyph.y;
            glyphs.push(Placed {
                glyph: ShapedGlyph {
                    font: glyph.font_id,
                    id: glyph.glyph_id,
                    weight: glyph.font_weight.0,
                    flags: glyph.cache_key_flags,
                    cluster: glyph.start,
                    x: glyph.x,
                    y,
                },
                pen: [glyph.x, y],
                size: glyph.font_size,
            });
        }
    }
    drop(fonts);
    let layout = std::sync::Arc::new(TextLayout { min, glyphs });
    if data.layouts.len() == TEXT_CACHE {
        data.layouts.remove(0);
    }
    data.layouts.push((key, layout.clone()));
    layout
}

fn clip(rect: Rectangle) -> [f32; 4] {
    [rect.x, rect.y, rect.width, rect.height]
}

/// FNV-1a hasher for the rolling content hash — hosts compare `hash` between
/// frames to detect picture changes.
pub struct Fnv(u64);

impl Fnv {
    /// A fresh hasher with the same seed `record_layers` uses.
    pub fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Default for Fnv {
    fn default() -> Self {
        Self::new()
    }
}

impl Hasher for Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01B3);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// The GPU half of the rasterizer: three pipelines (solid, gradient, image)
/// plus the glyph-sprite pass, an internal scene target, and a content-keyed
/// image texture cache.
pub struct SceneGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    solid: wgpu::RenderPipeline,
    gradient: wgpu::RenderPipeline,
    image: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    screen_bind: wgpu::BindGroup,
    solid_verts: wgpu::Buffer,
    solid_cap: u64,
    solid_indices: wgpu::Buffer,
    solid_index_cap: u64,
    gradient_verts: wgpu::Buffer,
    gradient_cap: u64,
    gradient_indices: wgpu::Buffer,
    gradient_index_cap: u64,
    images: ImageGpu,
    image_instances: wgpu::Buffer,
    image_cap: u64,
    image_staging: Vec<[f32; 16]>,
    binds: Vec<Option<wgpu::BindGroup>>,
    glyphs: Glyphs,
    targets: Option<Targets>,
    window: [f32; 2],
    scale: f32,
    stamp: u64,
    valid: bool,
    idle: u32,
}

impl SceneGpu {
    /// Creates the pipelines and buffers for `format`.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-scene"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-scene-screen"),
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
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-scene-image"),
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
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-scene-screen"),
            size: SCREEN_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-scene-screen"),
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() }],
        });
        let solid = pipeline(
            device,
            &module,
            format,
            Pipe {
                groups: &[Some(&screen_layout)],
                vertex: "solid_vs",
                fragment: "solid_fs",
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: SOLID_STRIDE,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &SOLID_ATTRS,
                })],
                blend: wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            },
        );
        let gradient = pipeline(
            device,
            &module,
            format,
            Pipe {
                groups: &[Some(&screen_layout)],
                vertex: "gradient_vs",
                fragment: "gradient_fs",
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: GRADIENT_STRIDE,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &GRADIENT_ATTRS,
                })],
                blend: wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            },
        );
        let image = pipeline(
            device,
            &module,
            format,
            Pipe {
                groups: &[Some(&screen_layout), Some(&image_layout)],
                vertex: "image_vs",
                fragment: "image_fs",
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: IMAGE_STRIDE,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &IMAGE_ATTRS,
                })],
                blend: wgpu::BlendState::ALPHA_BLENDING,
            },
        );
        let solid_verts = buffer(device, "folia-scene-solid", 4096, wgpu::BufferUsages::VERTEX);
        let solid_indices = buffer(device, "folia-scene-solid-index", 4096, wgpu::BufferUsages::INDEX);
        let gradient_verts = buffer(device, "folia-scene-gradient", 4096, wgpu::BufferUsages::VERTEX);
        let gradient_indices = buffer(device, "folia-scene-gradient-index", 4096, wgpu::BufferUsages::INDEX);
        let image_instances = buffer(device, "folia-scene-images", 4096, wgpu::BufferUsages::VERTEX);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-scene-image"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..wgpu::SamplerDescriptor::default()
        });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            format,
            solid,
            gradient,
            image,
            screen,
            screen_bind,
            solid_verts,
            solid_cap: 4096,
            solid_indices,
            solid_index_cap: 4096,
            gradient_verts,
            gradient_cap: 4096,
            gradient_indices,
            gradient_index_cap: 4096,
            images: ImageGpu { layout: image_layout, sampler, textures: HashMap::new() },
            image_instances,
            image_cap: 4096,
            image_staging: Vec::new(),
            binds: Vec::new(),
            glyphs: Glyphs::new(device, format, MAX_SPRITES, Vec::new()),
            targets: None,
            window: [1.0, 1.0],
            scale: 1.0,
            stamp: 0,
            valid: false,
            idle: 0,
        }
    }

    /// Per-frame cache maintenance — releases the offscreen target + glyph
    /// atlas after [`IDLE_TRIMS`] consecutive idle frames.
    pub fn trim(&mut self) {
        self.idle = self.idle.saturating_add(1);
        if self.idle == IDLE_TRIMS {
            self.release();
        }
    }

    fn release(&mut self) {
        self.targets = None;
        self.glyphs.release();
        self.images.textures.clear();
        self.binds.clear();
        tracing::debug!("style scene textures released");
    }

    fn ensure_targets(&mut self, width: u32, height: u32) {
        if self.targets.as_ref().is_some_and(|targets| targets.width == width && targets.height == height) {
            return;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-scene"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.targets = Some(Targets { _texture: texture, view, width, height });
    }

    /// Uploads the captured [`SceneData`] to the GPU for `bounds` at `scale`.
    ///
    /// Mirrors the original iced `Primitive::prepare`.
    pub fn prepare_scene(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        scale: f32,
    ) {
        self.window = [bounds.width.max(1.0), bounds.height.max(1.0)];
        self.scale = scale;
        let data = SCENE.lock();
        self.stamp = data.hash;
        self.valid = data.valid;
        if !data.valid {
            self.idle = self.idle.saturating_add(1);
            if self.idle == IDLE_TRIMS {
                self.release();
            }
            return;
        }
        self.idle = 0;
        let width = (self.window[0] * self.scale).round().max(1.0) as u32;
        let height = (self.window[1] * self.scale).round().max(1.0) as u32;
        self.ensure_targets(width, height);
        write_screen(self, queue);
        self.glyphs.prepare(
            &mut folia_render_text::font_system().write().unwrap_or_else(std::sync::PoisonError::into_inner),
            device,
            queue,
            &data.sprites,
            self.window,
            self.scale,
        );
        upload(device, queue, &mut self.solid_verts, &mut self.solid_cap, &data.solid, wgpu::BufferUsages::VERTEX);
        upload(
            device,
            queue,
            &mut self.solid_indices,
            &mut self.solid_index_cap,
            bytemuck::cast_slice(&data.solid_indices),
            wgpu::BufferUsages::INDEX,
        );
        upload(
            device,
            queue,
            &mut self.gradient_verts,
            &mut self.gradient_cap,
            &data.gradient,
            wgpu::BufferUsages::VERTEX,
        );
        upload(
            device,
            queue,
            &mut self.gradient_indices,
            &mut self.gradient_index_cap,
            bytemuck::cast_slice(&data.gradient_indices),
            wgpu::BufferUsages::INDEX,
        );
        prepare_images(self, device, queue, &data);
    }

    /// Paints the captured picture into `view` (`width`×`height` physical
    /// pixels). `load` lets callers composite under the picture — the glass
    /// underlay paints first with `LoadOp::Load`, otherwise `Clear`.
    pub fn paint(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        load: wgpu::LoadOp<wgpu::Color>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("folia-scene"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        self.paint_in(&mut pass, width, height);
    }

    /// Paints the captured picture inside an existing render pass — used by
    /// `VisualizerCore` to interleave canvas draws with `draw`-mode primitives
    /// in z-order inside one shared pass.
    pub fn paint_in(&self, pass: &mut wgpu::RenderPass<'_>, width: u32, height: u32) {
        let data = SCENE.lock();
        for mesh in &data.meshes {
            let (pipe, verts, indices) = if mesh.gradient {
                (&self.gradient, &self.gradient_verts, &self.gradient_indices)
            } else {
                (&self.solid, &self.solid_verts, &self.solid_indices)
            };
            set_scissor(pass, mesh.clip, self.scale, width, height);
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &self.screen_bind, &[]);
            pass.set_vertex_buffer(0, verts.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(mesh.first..mesh.first + mesh.count, 0, 0..1);
        }
        for (index, image) in data.images.iter().enumerate() {
            let Some(bind) = self.binds.get(index).and_then(Option::as_ref) else { continue };
            set_scissor(pass, image.clip, self.scale, width, height);
            pass.set_pipeline(&self.image);
            pass.set_bind_group(0, &self.screen_bind, &[]);
            pass.set_bind_group(1, bind, &[]);
            pass.set_vertex_buffer(0, self.image_instances.slice(..));
            pass.draw(0..6, index as u32..index as u32 + 1);
        }
        for text in &data.texts {
            if text.count == 0 {
                continue;
            }
            set_scissor(pass, text.clip, self.scale, width, height);
            self.glyphs.draw(pass, text.first..text.first + text.count);
        }
    }

    /// The internal scene target (`view`, `width`, `height`) — what hosts
    /// composite or export.
    pub fn target(&self) -> Option<(&wgpu::TextureView, u32, u32)> {
        self.targets.as_ref().map(|t| (&t.view, t.width, t.height))
    }

    /// The device this pipeline was created on.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The queue this pipeline was created with.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// The target format.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The logical window size the scene is being rasterized at.
    pub fn window(&self) -> [f32; 2] {
        self.window
    }

    /// The content hash of the last prepared scene.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    /// Whether the last prepared scene held a valid picture.
    pub fn valid(&self) -> bool {
        self.valid
    }
}

impl CorePipeline for SceneGpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self::new(device, queue, format)
    }

    fn trim(&mut self) {
        self.trim();
    }
}

struct Targets {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

fn set_scissor(pass: &mut wgpu::RenderPass<'_>, clip: [f32; 4], scale: f32, width: u32, height: u32) {
    let x = (clip[0] * scale).floor().clamp(0.0, width as f32) as u32;
    let y = (clip[1] * scale).floor().clamp(0.0, height as f32) as u32;
    let right = ((clip[0] + clip[2]) * scale).ceil().clamp(0.0, width as f32) as u32;
    let bottom = ((clip[1] + clip[3]) * scale).ceil().clamp(0.0, height as f32) as u32;
    pass.set_scissor_rect(x, y, right.saturating_sub(x), bottom.saturating_sub(y));
}

struct Pipe<'a> {
    groups: &'a [Option<&'a wgpu::BindGroupLayout>],
    vertex: &'static str,
    fragment: &'static str,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    blend: wgpu::BlendState,
}

fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    pipe: Pipe<'_>,
) -> wgpu::RenderPipeline {
    let Pipe { groups, vertex, fragment, buffers, blend } = pipe;
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(fragment),
        bind_group_layouts: groups,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            buffers,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn buffer(device: &wgpu::Device, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &mut wgpu::Buffer,
    capacity: &mut u64,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
) {
    if bytes.is_empty() {
        return;
    }
    if bytes.len() as u64 > *capacity {
        *capacity = (bytes.len() as u64).next_power_of_two();
        *target = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-scene-buffer"),
            size: *capacity,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
    }
    queue.write_buffer(target, 0, bytes);
}

fn write_screen(gpu: &SceneGpu, queue: &wgpu::Queue) {
    let words = [gpu.window[0], gpu.window[1], gpu.scale, 0.0];
    queue.write_buffer(&gpu.screen, 0, bytemuck::cast_slice(&words));
}

struct Texture {
    bind: wgpu::BindGroup,
    seen: u64,
    bytes: usize,
}

struct ImageGpu {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    textures: HashMap<u64, Texture>,
}

fn prepare_images(gpu: &mut SceneGpu, device: &wgpu::Device, queue: &wgpu::Queue, data: &SceneData) {
    let frame = data.frame;
    gpu.binds.clear();
    gpu.binds.resize(data.images.len(), None);
    let mut instances = std::mem::take(&mut gpu.image_staging);
    instances.clear();
    instances.reserve(data.images.len());
    for (index, draw) in data.images.iter().enumerate() {
        let mut instance = [0.0_f32; 16];
        if let Some(rgba) = &draw.image {
            let key = draw.key;
            if !gpu.images.textures.contains_key(&key) {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("folia-scene-image"),
                    size: wgpu::Extent3d { width: rgba.width, height: rgba.height, depth_or_array_layers: 1 },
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
                    &rgba.pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(rgba.width * 4),
                        rows_per_image: Some(rgba.height),
                    },
                    wgpu::Extent3d { width: rgba.width, height: rgba.height, depth_or_array_layers: 1 },
                );
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("folia-scene-image"),
                    layout: &gpu.images.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&gpu.images.sampler),
                        },
                    ],
                });
                gpu.images.textures.insert(key, Texture { bind, seen: frame, bytes: rgba.pixels.len() });
            }
            if let Some(texture) = gpu.images.textures.get_mut(&key) {
                texture.seen = frame;
                gpu.binds[index] = Some(texture.bind.clone());
                let center = [draw.bounds[0] + draw.bounds[2] / 2.0, draw.bounds[1] + draw.bounds[3] / 2.0];
                instance = [
                    center[0],
                    center[1],
                    draw.bounds[0],
                    draw.bounds[1],
                    draw.bounds[2],
                    draw.bounds[3],
                    draw.clip[0],
                    draw.clip[1],
                    draw.clip[2],
                    draw.clip[3],
                    draw.radius[0],
                    draw.radius[1],
                    draw.radius[2],
                    draw.radius[3],
                    draw.rotation,
                    draw.opacity,
                ];
            }
        }
        instances.push(instance);
    }
    if !instances.is_empty() {
        let bytes = bytemuck::cast_slice(&instances);
        upload(device, queue, &mut gpu.image_instances, &mut gpu.image_cap, bytes, wgpu::BufferUsages::VERTEX);
    }
    gpu.image_staging = instances;
    let mut bytes: usize = gpu.images.textures.values().map(|texture| texture.bytes).sum();
    if bytes > MAX_IMAGE_BYTES {
        let mut stale: Vec<(u64, u64)> = gpu
            .images
            .textures
            .iter()
            .filter(|(_, texture)| texture.seen != frame)
            .map(|(key, texture)| (*key, texture.seen))
            .collect();
        stale.sort_by_key(|(_, seen)| *seen);
        for (key, _) in stale {
            if bytes <= MAX_IMAGE_BYTES {
                break;
            }
            if let Some(texture) = gpu.images.textures.remove(&key) {
                bytes -= texture.bytes;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_at(x: f32, y: f32, width: f32, height: f32) -> u64 {
        text_key(
            "moving lyrics",
            Pixels(24.0),
            Pixels(30.0),
            Font::DEFAULT,
            Alignment::Left,
            Rectangle { x, y, width, height },
            Shaping::Advanced,
        )
    }

    #[test]
    fn text_layout_key_ignores_position_but_keeps_size() {
        assert_eq!(key_at(10.0, 20.0, 300.0, 80.0), key_at(110.0, 220.0, 300.0, 80.0));
        assert_ne!(key_at(10.0, 20.0, 300.0, 80.0), key_at(10.0, 20.0, 301.0, 80.0));
        assert_ne!(key_at(10.0, 20.0, 300.0, 80.0), key_at(10.0, 20.0, 300.0, 81.0));
    }

    #[test]
    fn text_position_still_changes_the_scene_hash() {
        let bounds = Rectangle { x: 10.0, y: 20.0, width: 300.0, height: 80.0 };
        let moved = Rectangle { x: 11.0, y: 20.0, width: 300.0, height: 80.0 };
        let mut a = Fnv::new();
        let mut b = Fnv::new();
        hash_text_position(&mut a, bounds);
        hash_text_position(&mut b, moved);
        assert_ne!(a.finish(), b.finish());
    }
}
