// Dynamic nobori cloth rendering. The support poles are ordinary mesh_ir geometry; the cloth
// cannot be, because the original actor waves a 10×4-segment textured plane per vertex. This
// renderer keeps that decomposition explicit: Rust CPU code evaluates the ported wave at the
// 55 grid vertices each frame, uploads the small buffer, and a textured toon pass draws each
// flag with its cached paint_raster texture.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use super::gpu_camera::CameraFrame;
use super::gpu_light::{LightRig, LightingUniform};
use super::nobori::{FLAG_BOTTOM, FLAG_HEIGHT, FLAG_WIDTH, WAVE_SEGMENTS, wave_displacement};

pub const NOBORI_SHADER: &str = include_str!("../../../shaders/machi/nobori.wgsl");
pub const CLOTH_ROWS: usize = 4;
pub const CLOTH_COLS: usize = WAVE_SEGMENTS as usize;
pub const CLOTH_VERTICES: usize = (CLOTH_COLS + 1) * (CLOTH_ROWS + 1);
pub const CLOTH_INDICES: usize = CLOTH_COLS * CLOTH_ROWS * 6;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct NoboriVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

/// One textured flag face plus its world placement. `phase` is the actor's index×1.9 phase.
#[derive(Debug, Clone)]
pub struct NoboriSpec {
    pub key: String,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub position: [f64; 3],
    pub rotation_y: f64,
    pub phase: f64,
}

/// The per-frame cloth inputs. Time is the ambient clock and wind already includes rain.
#[derive(Debug, Clone, Default)]
pub struct NoboriFrame {
    pub flags: Vec<NoboriSpec>,
    pub time: f64,
    pub wind: f64,
}

fn cloth_indices() -> Vec<u32> {
    let stride = (CLOTH_COLS + 1) as u32;
    let mut indices = Vec::with_capacity(CLOTH_INDICES);
    for row in 0..CLOTH_ROWS as u32 {
        for col in 0..CLOTH_COLS as u32 {
            let a = row * stride + col;
            let b = a + 1;
            let d = a + stride;
            let c = d + 1;
            indices.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
    indices
}

/// Evaluate one flag in world space. The undisplaced cloth grid is x 0..width outward from
/// the pole and y 0..height upward; the mesh then sits at FLAG_BOTTOM inside the rotated flag
/// group exactly as the three.js hierarchy does.
pub fn cloth_vertices(spec: &NoboriSpec, time: f64, wind: f64) -> [NoboriVertex; CLOTH_VERTICES] {
    let mut out = [NoboriVertex { position: [0.0; 3], normal: [0.0; 3], uv: [0.0; 2] }; CLOTH_VERTICES];
    let (sn, cs) = spec.rotation_y.sin_cos();
    let normal = [sn as f32, 0.0, cs as f32];
    let stride = CLOTH_COLS + 1;
    for row in 0..=CLOTH_ROWS {
        for col in 0..=CLOTH_COLS {
            let x0 = FLAG_WIDTH * col as f64 / CLOTH_COLS as f64;
            let y0 = FLAG_HEIGHT * row as f64 / CLOTH_ROWS as f64;
            let [pull, outward] = wave_displacement(x0, y0, time, wind, spec.phase);
            let x = x0 + pull;
            let z = outward;
            let y = FLAG_BOTTOM + y0;
            let index = row * stride + col;
            out[index] = NoboriVertex {
                position: [
                    (spec.position[0] + cs * x + sn * z) as f32,
                    (spec.position[1] + y) as f32,
                    (spec.position[2] - sn * x + cs * z) as f32,
                ],
                normal,
                uv: [(x0 / FLAG_WIDTH) as f32, (1.0 - y0 / FLAG_HEIGHT) as f32],
            };
        }
    }
    out
}

struct TextureSlot {
    key: String,
    generation: u64,
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
}

pub struct PreparedNobori {
    flag_count: usize,
}

pub struct NoboriRenderer {
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    lighting_layout: wgpu::BindGroupLayout,
    lighting_bind: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    capacity: usize,
    slots: Vec<TextureSlot>,
    draw_slots: Vec<usize>,
}

impl NoboriRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("machi-nobori-shader"),
            source: wgpu::ShaderSource::Wgsl(NOBORI_SHADER.into()),
        });
        let lighting_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-nobori-lighting-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<LightingUniform>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-nobori-texture-layout"),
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("machi-nobori-layout"),
            bind_group_layouts: &[Some(&lighting_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let attrs = [
            wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
            wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x3 },
            wgpu::VertexAttribute { offset: 24, shader_location: 2, format: wgpu::VertexFormat::Float32x2 },
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("machi-nobori-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_nobori"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<NoboriVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_nobori"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: super::gpu::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-nobori-lighting"),
            size: std::mem::size_of::<LightingUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let placeholder_shadow = super::gpu::create_shadow_view(device, 1);
        let placeholder_comparison = device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let lighting_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("machi-nobori-lighting-bind"),
            layout: &lighting_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&placeholder_shadow) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&placeholder_comparison) },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let capacity = CLOTH_VERTICES * 6;
        let vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-nobori-vertices"),
            size: (capacity * std::mem::size_of::<NoboriVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let index_data = cloth_indices();
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("machi-nobori-indices"),
            contents: bytemuck::cast_slice(&index_data),
            usage: wgpu::BufferUsages::INDEX,
        });
        Self {
            pipeline,
            uniform_buffer,
            lighting_layout,
            lighting_bind,
            texture_layout,
            sampler,
            vertices,
            indices,
            capacity,
            slots: Vec::new(),
            draw_slots: Vec::new(),
        }
    }

    fn upload_texture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, spec: &NoboriSpec) -> usize {
        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.key == spec.key && slot.width == spec.width && slot.height == spec.height)
        {
            if self.slots[index].generation != spec.generation {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.slots[index].texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    spec.rgba.as_slice(),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(spec.width * 4),
                        rows_per_image: Some(spec.height),
                    },
                    wgpu::Extent3d { width: spec.width, height: spec.height, depth_or_array_layers: 1 },
                );
                self.slots[index].generation = spec.generation;
            }
            return index;
        }
        self.slots.retain(|slot| slot.key != spec.key);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&spec.key),
            size: wgpu::Extent3d { width: spec.width.max(1), height: spec.height.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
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
            spec.rgba.as_slice(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(spec.width * 4),
                rows_per_image: Some(spec.height),
            },
            wgpu::Extent3d { width: spec.width, height: spec.height, depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&spec.key),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.slots.push(TextureSlot {
            key: spec.key.clone(),
            generation: spec.generation,
            width: spec.width,
            height: spec.height,
            texture,
            bind,
        });
        self.slots.len() - 1
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &CameraFrame,
        rig: &LightRig,
        frame: &NoboriFrame,
        shadow_view: &wgpu::TextureView,
        shadow_sampler: &wgpu::Sampler,
    ) -> PreparedNobori {
        let uniform = LightingUniform::new(camera.view_proj.0, camera.position, rig);
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
        // The mesh renderer owns the quality-sized shadow texture and may have recreated it
        // immediately before this prepare call, so rebind the tiny group every frame.
        self.lighting_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("machi-nobori-lighting-bind"),
            layout: &self.lighting_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(shadow_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(shadow_sampler) },
            ],
        });
        let needed = frame.flags.len() * CLOTH_VERTICES;
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            self.vertices = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("machi-nobori-vertices"),
                size: (self.capacity * std::mem::size_of::<NoboriVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let mut vertices = Vec::with_capacity(needed);
        self.draw_slots.clear();
        for spec in &frame.flags {
            let slot = self.upload_texture(device, queue, spec);
            self.draw_slots.push(slot);
            vertices.extend_from_slice(&cloth_vertices(spec, frame.time, frame.wind));
        }
        if !vertices.is_empty() {
            queue.write_buffer(&self.vertices, 0, bytemuck::cast_slice(&vertices));
        }
        PreparedNobori { flag_count: frame.flags.len() }
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        prepared: &PreparedNobori,
    ) {
        if prepared.flag_count == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("machi-nobori-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.lighting_bind, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for flag in 0..prepared.flag_count {
            if let Some(slot) = self.draw_slots.get(flag).and_then(|slot| self.slots.get(*slot)) {
                pass.set_bind_group(1, &slot.bind, &[]);
                pass.draw_indexed(0..CLOTH_INDICES as u32, (flag * CLOTH_VERTICES) as i32, 0..1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> NoboriSpec {
        NoboriSpec {
            key: "test".into(),
            generation: 0,
            width: 128,
            height: 416,
            rgba: Arc::new(vec![0; 128 * 416 * 4]),
            position: [1.0, 0.2, 3.0],
            rotation_y: 0.0,
            phase: 0.0,
        }
    }

    #[test]
    fn cloth_grid_is_the_original_ten_by_four_segments() {
        let vertices = cloth_vertices(&spec(), 0.0, 0.5);
        assert_eq!(vertices.len(), 55);
        assert_eq!(cloth_indices().len(), 240);
        assert_eq!(vertices[0].uv, [0.0, 1.0]);
        assert_eq!(vertices[CLOTH_VERTICES - 1].uv, [1.0, 0.0]);
    }

    #[test]
    fn cloth_streams_outward_from_the_pole() {
        let vertices = cloth_vertices(&spec(), 2.7, 0.9);
        let pole_side: f32 =
            (0..=CLOTH_ROWS).map(|row| (vertices[row * (CLOTH_COLS + 1)].position[2] - 3.0).abs()).sum();
        let free_side: f32 =
            (0..=CLOTH_ROWS).map(|row| (vertices[row * (CLOTH_COLS + 1) + CLOTH_COLS].position[2] - 3.0).abs()).sum();
        assert!(free_side > pole_side, "free edge waves farther: {free_side} vs {pole_side}");
    }

    #[test]
    fn phase_and_wind_change_the_cpu_vertices() {
        let mut other = spec();
        other.phase = 1.9;
        let a = cloth_vertices(&spec(), 2.0, 0.3);
        let b = cloth_vertices(&other, 2.0, 0.3);
        let c = cloth_vertices(&spec(), 2.0, 1.0);
        assert!(a.iter().zip(b.iter()).any(|(a, b)| (a.position[2] - b.position[2]).abs() > 1e-5));
        assert!(a.iter().zip(c.iter()).any(|(a, c)| (a.position[2] - c.position[2]).abs() > 1e-5));
    }
}
