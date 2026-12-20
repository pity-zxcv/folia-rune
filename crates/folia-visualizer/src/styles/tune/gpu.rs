// The tune WebGL port as a wgpu pass: grid shader, nearest-sampled actor sprite,
// and nearest-sampled lyric banner sprites.

use std::collections::HashMap;
use std::sync::Weak;
use std::sync::atomic::AtomicBool;

use folia_render_text::cosmic_text::{Align, Attrs, Buffer, Family, Metrics, Shaping, SwashCache, Weight};
use folia_render_text::font_system;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::primitive::{CorePipeline, CorePrimitive, Viewport};

use super::runtime::{SpriteImage, TuneFrame};

const BG_SHADER: &str = r#"
struct Uniforms {
    style: vec4<f32>,
    paper: vec4<f32>,
    ink: vec4<f32>,
    accent: vec4<f32>,
    params: vec4<f32>,
    transform: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var cells: texture_2d<f32>;
@group(0) @binding(2) var cells_sampler: sampler;
@group(0) @binding(3) var atlas: texture_2d<f32>;
@group(0) @binding(4) var atlas_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    var corner = vec2<f32>(f32(index & 1u), f32((index + 1u) & 3u) * 0.5);
    // indices 0,1,2,3,4,5 form two triangles: 00,10,01, 01,10,11
    let quad = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0)
    );
    corner = quad[index];
    var out: VertexOut;
    out.uv = corner;
    out.position = vec4(corner.x * uniforms.transform.x + uniforms.transform.z,
        corner.y * uniforms.transform.y + uniforms.transform.w, 0.0, 1.0);
    return out;
}

fn block_alpha(code: f32, y: f32) -> f32 {
    if (code < 253.0) {
        return 0.0;
    }
    if (code > 254.0) {
        return 1.0;
    }
    if (code > 253.0) {
        return step(0.5, y);
    }
    return 1.0 - step(0.5, y);
}

@fragment
fn fs_main(input: VertexOut) -> @location(0) vec4<f32> {
    let p = input.uv * uniforms.style.xy;
    let local = fract(p);
    let cell = textureSample(cells, cells_sampler, (floor(p) + vec2(0.5, 0.5)) / uniforms.style.xy).rgb;
    let code = floor(cell.r * 255.0 + 0.5);
    var a = cell.g * select(
        textureSample(atlas, atlas_sampler, vec2((code + local.x) / 128.0, local.y)).a,
        block_alpha(code, local.y),
        code > 252.0
    );
    if (cell.b == 0.0 && uniforms.params.x > 0.0 && local.x < uniforms.params.x && p.x >= 1.0) {
        let prev = textureSample(cells, cells_sampler, (floor(p) + vec2(-0.5, 0.5)) / uniforms.style.xy).rgb;
        if (prev.b == 0.0) {
            a = max(a, prev.g * block_alpha(floor(prev.r * 255.0 + 0.5), local.y));
        }
    } else if (cell.b == 0.0 && code > 252.0 && uniforms.params.x < 0.0 && local.x > 1.0 + uniforms.params.x) {
        let next = textureSample(cells, cells_sampler, (floor(p) + vec2(1.5, 0.5)) / uniforms.style.xy).rgb;
        a *= select(0.0, block_alpha(floor(next.r * 255.0 + 0.5), local.y), next.b == 0.0);
    }
    var accent = mix(uniforms.accent.rgb, uniforms.accent.rgb * 0.55, uniforms.style.z);
    if (uniforms.params.y > 0.5 && cell.b > 0.0) {
        accent = mix(vec3(0.35, 0.88, 1.0), vec3(1.0, 0.53, 0.93), smoothstep(0.56, 1.0, cell.b));
        accent *= 1.0 - uniforms.style.z * 0.45;
    }
    let ink = mix(uniforms.ink.rgb, accent, min(1.0, cell.b * 1.2));
    return mix(uniforms.paper * (1.0 - uniforms.style.w), vec4(ink, 1.0), a);
}
"#;

const SPRITE_SHADER: &str = r#"
struct VertexIn {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) alpha: f32,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
};

@vertex
fn vs_main(input: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.position = vec4(input.position, 0.0, 1.0);
    out.uv = input.uv;
    out.alpha = input.alpha;
    return out;
}

@group(0) @binding(0) var sprite: texture_2d<f32>;
@group(0) @binding(1) var sprite_sampler: sampler;

@fragment
fn fs_main(input: VertexOut) -> @location(0) vec4<f32> {
    let color = textureSample(sprite, sprite_sampler, input.uv);
    return vec4(color.rgb, color.a * input.alpha);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BgUniforms {
    style: [f32; 4],
    paper: [f32; 4],
    ink: [f32; 4],
    accent: [f32; 4],
    params: [f32; 4],
    transform: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SpriteVertex {
    position: [f32; 2],
    uv: [f32; 2],
    alpha: f32,
    pad: f32,
}

struct TextureEntry {
    bind: wgpu::BindGroup,
}

struct PreparedSprite {
    bind_index: u64,
    first: u32,
    count: u32,
}

pub struct LivePass {
    pub frame: TuneFrame,
    pub owner: Weak<AtomicBool>,
}

impl CorePrimitive for LivePass {
    type Pipeline = TuneGpu;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let key = self.owner.as_ptr() as usize;
        let Some(renderer) = pipeline.slot(key, self.owner.clone(), device) else { return };
        renderer.prepare(device, queue, &self.frame, *bounds, viewport);
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let key = self.owner.as_ptr() as usize;
        let Some(renderer) = pipeline.renderer(key) else { return };
        renderer.render(encoder, target, clip_bounds);
    }
}

struct Slot {
    key: usize,
    owner: Weak<AtomicBool>,
    renderer: Renderer,
}

pub struct TuneGpu {
    slots: Vec<Slot>,
    format: wgpu::TextureFormat,
}

impl CorePipeline for TuneGpu {
    fn new(_device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self { slots: Vec::new(), format }
    }

    fn trim(&mut self) {
        self.slots.retain(|slot| slot.owner.strong_count() > 0);
    }
}

impl TuneGpu {
    fn slot(&mut self, key: usize, owner: Weak<AtomicBool>, device: &wgpu::Device) -> Option<&mut Renderer> {
        if owner.strong_count() == 0 {
            return None;
        }
        if !self.slots.iter().any(|slot| slot.key == key) {
            self.slots.push(Slot { key, owner: owner.clone(), renderer: Renderer::new(device, self.format) });
        }
        self.slots.iter_mut().find(|slot| slot.key == key).map(|slot| &mut slot.renderer)
    }

    fn renderer(&self, key: usize) -> Option<&Renderer> {
        self.slots.iter().find(|slot| slot.key == key).map(|slot| &slot.renderer)
    }
}

fn blend() -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState {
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
    })
}

fn align256(value: u32) -> u32 {
    value.div_ceil(256) * 256
}

fn write_rgba(queue: &wgpu::Queue, texture: &wgpu::Texture, width: u32, height: u32, pixels: &[u8]) {
    let row = width * 4;
    let padded_row = align256(row);
    let mut padded = vec![0u8; padded_row as usize * height as usize];
    for y in 0..height as usize {
        let source = y * row as usize;
        let target = y * padded_row as usize;
        padded[target..target + row as usize].copy_from_slice(&pixels[source..source + row as usize]);
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &padded,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(padded_row),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

fn texture(device: &wgpu::Device, width: u32, height: u32, label: &str) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn grid_hash(data: &[u8]) -> u64 {
    let mut hash = 2166136261u64;
    for byte in data {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

pub struct Renderer {
    device: wgpu::Device,
    bg_pipeline: wgpu::RenderPipeline,
    sprite_pipeline: wgpu::RenderPipeline,
    bg_layout: wgpu::BindGroupLayout,
    sprite_layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    atlas_sampler: wgpu::Sampler,
    cells_size: (u32, u32),
    cells: Option<(wgpu::Texture, wgpu::TextureView)>,
    cells_key: u64,
    atlas_key: u32,
    atlas: Option<(wgpu::Texture, wgpu::TextureView)>,
    bg_bind: Option<wgpu::BindGroup>,
    textures: HashMap<u64, TextureEntry>,
    vertex_buffer: Option<wgpu::Buffer>,
    vertex_count: u32,
    sprites: Vec<PreparedSprite>,
    sprite_order: Vec<u64>,
    target_size: (u32, u32),
}

impl Renderer {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let bg_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-tune-bg-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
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
        let sprite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-tune-sprite-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-tune-nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        // Pixi's CanvasSource default is linear; only the cell buffer and sprites opt into nearest.
        let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-tune-atlas-linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tune-bg-shader"),
            source: wgpu::ShaderSource::Wgsl(BG_SHADER.into()),
        });
        let sprite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tune-sprite-shader"),
            source: wgpu::ShaderSource::Wgsl(SPRITE_SHADER.into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tune-uniforms"),
            size: std::mem::size_of::<BgUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-tune-bg-pipeline-layout"),
            bind_group_layouts: &[Some(&bg_layout)],
            immediate_size: 0,
        });
        let bg_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-tune-bg-pipeline"),
            layout: Some(&bg_pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, write_mask: wgpu::ColorWrites::ALL, blend: blend() })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sprite_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-tune-sprite-pipeline-layout"),
            bind_group_layouts: &[Some(&sprite_layout)],
            immediate_size: 0,
        });
        let sprite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-tune-sprite-pipeline"),
            layout: Some(&sprite_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &sprite_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<SpriteVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &sprite_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, write_mask: wgpu::ColorWrites::ALL, blend: blend() })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            device: device.clone(),
            bg_pipeline,
            sprite_pipeline,
            bg_layout,
            sprite_layout,
            uniform,
            sampler,
            atlas_sampler,
            cells_size: (0, 0),
            cells: None,
            cells_key: 0,
            atlas_key: 0,
            atlas: None,
            bg_bind: None,
            textures: HashMap::new(),
            vertex_buffer: None,
            vertex_count: 0,
            sprites: Vec::new(),
            sprite_order: Vec::new(),
            target_size: (1, 1),
        }
    }

    fn ensure_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, weight: u16) {
        if self.atlas_key == u32::from(weight) && self.atlas.is_some() {
            return;
        }
        let pixels = rasterize_atlas(weight);
        let tex = texture(device, 128 * 12, 24, "folia-tune-atlas");
        write_rgba(queue, &tex, 128 * 12, 24, &pixels);
        let view = tex.create_view(&Default::default());
        self.atlas = Some((tex, view));
        self.atlas_key = u32::from(weight);
        self.bg_bind = None;
    }

    fn ensure_image(&mut self, queue: &wgpu::Queue, image: &SpriteImage) {
        if self.textures.contains_key(&image.key) {
            return;
        }
        let tex = texture(&self.device, image.width, image.height, "folia-tune-sprite-texture");
        write_rgba(queue, &tex, image.width, image.height, &image.pixels);
        let view = tex.create_view(&Default::default());
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-tune-sprite-bind"),
            layout: &self.sprite_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.textures.insert(image.key, TextureEntry { bind });
    }

    fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &TuneFrame, bounds: Rectangle, viewport: &Viewport) {
        let scale = viewport.scale_factor();
        let physical_width = viewport.physical_width().max(1) as f32;
        let physical_height = viewport.physical_height().max(1) as f32;
        self.target_size = (viewport.physical_width(), viewport.physical_height());
        let point_transform = [
            2.0 * scale / physical_width,
            -2.0 * scale / physical_height,
            -1.0 + 2.0 * scale * bounds.x / physical_width,
            1.0 - 2.0 * scale * bounds.y / physical_height,
        ];
        let transform = [
            point_transform[0] * bounds.width,
            point_transform[1] * bounds.height,
            point_transform[2],
            point_transform[3],
        ];
        if self.cells_size != (frame.cols, frame.rows) {
            let tex = texture(device, frame.cols, frame.rows, "folia-tune-cells");
            let view = tex.create_view(&Default::default());
            self.cells = Some((tex, view));
            self.cells_size = (frame.cols, frame.rows);
            self.cells_key = 0;
            self.bg_bind = None;
        }
        let key = grid_hash(&frame.grid);
        if key != self.cells_key {
            let cells = self.cells.as_ref().expect("cells texture just ensured");
            write_rgba(queue, &cells.0, frame.cols, frame.rows, &frame.grid);
            self.cells_key = key;
        }
        self.ensure_atlas(device, queue, frame.font_weight);
        let uniforms = BgUniforms {
            style: [frame.cols as f32, frame.rows as f32, f32::from(frame.light), f32::from(frame.transparent)],
            paper: [frame.paper[0], frame.paper[1], frame.paper[2], 1.0],
            ink: [frame.ink[0], frame.ink[1], frame.ink[2], 1.0],
            accent: [frame.accent[0], frame.accent[1], frame.accent[2], 1.0],
            params: [frame.weight, f32::from(frame.prism), 0.0, 0.0],
            transform,
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniforms));
        if self.bg_bind.is_none() {
            let cells = self.cells.as_ref().expect("cells texture exists");
            let atlas = self.atlas.as_ref().expect("atlas exists");
            self.bg_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("folia-tune-bg-bind"),
                layout: &self.bg_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&cells.1) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&atlas.1) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.atlas_sampler) },
                ],
            }));
        }

        self.ensure_image(queue, &frame.actor);
        for sprite in &frame.sprites {
            self.ensure_image(queue, &sprite.image);
        }
        let mut used = vec![frame.actor.key];
        used.extend(frame.sprites.iter().map(|sprite| sprite.image.key));
        self.textures.retain(|key, _| used.contains(key));

        let mut vertices = Vec::new();
        let mut draws = Vec::new();
        let mut push_quad = |vertices: &mut Vec<SpriteVertex>, draws: &mut Vec<PreparedSprite>, key: u64, x: f32, y: f32, w: f32, h: f32, u0: f32, u1: f32, alpha: f32| {
            if w <= 0.0 || h <= 0.0 || alpha <= 0.0 {
                return;
            }
            let first = vertices.len() as u32;
            let px = |x: f32| x * point_transform[0] + point_transform[2];
            let py = |y: f32| y * point_transform[1] + point_transform[3];
            let (x0, x1) = (px(x), px(x + w));
            let (y0, y1) = (py(y), py(y + h));
            vertices.extend_from_slice(&[
                SpriteVertex { position: [x0, y0], uv: [u0, 0.0], alpha, pad: 0.0 },
                SpriteVertex { position: [x1, y0], uv: [u1, 0.0], alpha, pad: 0.0 },
                SpriteVertex { position: [x0, y1], uv: [u0, 1.0], alpha, pad: 0.0 },
                SpriteVertex { position: [x0, y1], uv: [u0, 1.0], alpha, pad: 0.0 },
                SpriteVertex { position: [x1, y0], uv: [u1, 0.0], alpha, pad: 0.0 },
                SpriteVertex { position: [x1, y1], uv: [u1, 1.0], alpha, pad: 0.0 },
            ]);
            draws.push(PreparedSprite { bind_index: key, first, count: 6 });
        };
        let actor_w = frame.actor.width as f32 * frame.actor_scale;
        let actor_h = frame.actor.height as f32 * frame.actor_scale;
        push_quad(
            &mut vertices,
            &mut draws,
            frame.actor.key,
            frame.actor_x - actor_w * 0.5,
            frame.actor_y - frame.actor_anchor * frame.actor_scale,
            actor_w,
            actor_h,
            0.0,
            1.0,
            1.0,
        );
        for sprite in &frame.sprites {
            push_quad(
                &mut vertices,
                &mut draws,
                sprite.image.key,
                sprite.x,
                sprite.y,
                sprite.width,
                sprite.height,
                sprite.u0,
                sprite.u1,
                sprite.alpha,
            );
        }
        use wgpu::util::DeviceExt;
        self.vertex_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("folia-tune-sprite-vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }));
        self.vertex_count = vertices.len() as u32;
        self.sprites = draws;
    }

    fn render(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, clip: &Rectangle<u32>) {
        let Some(bg_bind) = &self.bg_bind else { return };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("folia-tune"),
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
        let max_x = clip.x.saturating_add(clip.width).min(self.target_size.0);
        let max_y = clip.y.saturating_add(clip.height).min(self.target_size.1);
        if clip.x < max_x && clip.y < max_y {
            pass.set_scissor_rect(clip.x.min(self.target_size.0), clip.y.min(self.target_size.1), max_x - clip.x, max_y - clip.y);
        }
        pass.set_pipeline(&self.bg_pipeline);
        pass.set_bind_group(0, bg_bind, &[]);
        pass.draw(0..6, 0..1);
        if self.vertex_count > 0 {
            pass.set_pipeline(&self.sprite_pipeline);
            if let Some(buffer) = &self.vertex_buffer {
                pass.set_vertex_buffer(0, buffer.slice(..));
                for draw in &self.sprites {
                    if let Some(texture) = self.textures.get(&draw.bind_index) {
                        pass.set_bind_group(0, &texture.bind, &[]);
                        pass.draw(draw.first..draw.first + draw.count, 0..1);
                    }
                }
            }
        }
    }
}

/** Rasterize the 94 printable ASCII glyphs into the shader atlas at the theme weight. */
fn rasterize_atlas(weight: u16) -> Vec<u8> {
    const CELL_W: usize = 12;
    const CELL_H: usize = 24;
    const WIDTH: usize = 128 * CELL_W;
    let mut out = vec![0u8; WIDTH * CELL_H * 4];
    let weight = Weight(weight.clamp(100, 900));
    let mut fonts = font_system().write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let system = &mut *fonts;
    let mut swash = SwashCache::new();
    for code in 33u8..127u8 {
        let text = (code as char).to_string();
        let metrics = Metrics::new(20.0, 20.0);
        let mut buffer = Buffer::new(system, metrics);
        let attrs = Attrs::new().weight(weight).family(Family::Name("Consolas"));
        let placed = {
            let mut view = buffer.borrow_with(system);
            view.set_size(None, None);
            view.set_text(&text, &attrs, Shaping::Advanced, Some(Align::Left));
            view.shape_until_scroll(true);
            view.layout_runs()
                .flat_map(|run| {
                    let line_y = run.line_y;
                    run.glyphs.iter().map(move |glyph| (glyph.physical((0.0, line_y), 1.0), glyph.w)).collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        let advance: f32 = placed.iter().map(|(_, w)| *w).sum();
        for (physical, _) in placed {
            let Some(image) = swash.get_image(system, physical.cache_key).as_ref() else { continue };
            let place = image.placement;
            let cell_x = code as usize * CELL_W;
            // Browser canvas: centered horizontally, middle baseline at y=12. Consolas's middle
            // line is approximated by the alphabetic baseline at 17px in this 24px cell.
            let x0 = cell_x as f32 + CELL_W as f32 / 2.0 - advance / 2.0 + physical.x as f32 + place.left as f32;
            let y0 = 17.0 - place.top as f32;
            for row in 0..place.height as i32 {
                for column in 0..place.width as i32 {
                    let x = x0 as i32 + column;
                    let y = y0 as i32 + row;
                    let min_x = cell_x as i32;
                    let max_x = cell_x as i32 + CELL_W as i32;
                    if x < min_x || x >= max_x || y < 0 || y >= CELL_H as i32 {
                        continue;
                    }
                    let alpha = image.data[(row * place.width as i32 + column) as usize];
                    let at = (y as usize * WIDTH + x as usize) * 4;
                    out[at] = 255;
                    out[at + 1] = 255;
                    out[at + 2] = 255;
                    out[at + 3] = alpha;
                }
            }
        }
    }
    out
}
