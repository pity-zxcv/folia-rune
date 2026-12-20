// Textured panel compositing: sign boards and additive ground light pools drawn into the
// same HDR scene target after the opaque mesh pass, depth-tested against it. Textures are
// CPU-rasterized paint-IR output and update only when the panel spec's generation changes.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::math3d::Mat4;
use crate::styles::machi::gpu_camera::CameraFrame;

pub const PANEL_SHADER: &str = include_str!("../../../shaders/machi/panel_fx.wgsl");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelBlend {
    Normal,
    Additive,
}

#[derive(Debug, Clone)]
pub struct PanelSpec {
    pub key: String,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub model: Mat4,
    pub tint: [f32; 4],
    /// x/y offset and z/w scale in texture uv space.
    pub uv_rect: [f32; 4],
    /// mode plus the first four mode-specific scalars.
    pub params: [f32; 4],
    /// Packed mode-specific shader inputs. LED and lyric modes document their lanes in panel_fx.wgsl.
    pub fx: [[f32; 4]; 6],
    pub blend: PanelBlend,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CornerVertex {
    corner: [f32; 2],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PanelInstance {
    model: [f32; 16],
    tint: [f32; 4],
    uv_rect: [f32; 4],
    params: [f32; 4],
    fx: [[f32; 4]; 6],
}

struct TextureSlot {
    key: String,
    generation: u64,
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
}

/// Horizontal ground-quad matrix: width along local x, depth along local z, y rotation.
pub fn ground_matrix(position: [f64; 3], width: f64, depth: f64, rotation_y: f64) -> Mat4 {
    let (sn, cs) = rotation_y.sin_cos();
    Mat4([
        (cs * width) as f32,
        0.0,
        (-sn * width) as f32,
        0.0,
        (sn * depth) as f32,
        0.0,
        (cs * depth) as f32,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        position[0] as f32,
        position[1] as f32,
        position[2] as f32,
        1.0,
    ])
}

/// Vertical panel matrix: width across, height upward, facing +z rotated about y.
pub fn vertical_matrix(position: [f64; 3], width: f64, height: f64, rotation_y: f64) -> Mat4 {
    let (sn, cs) = rotation_y.sin_cos();
    Mat4([
        (cs * width) as f32,
        0.0,
        (-sn * width) as f32,
        0.0,
        0.0,
        height as f32,
        0.0,
        0.0,
        sn as f32,
        0.0,
        cs as f32,
        0.0,
        position[0] as f32,
        position[1] as f32,
        position[2] as f32,
        1.0,
    ])
}

pub fn grayscale_rgba(gray: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(gray.len() * 4);
    for value in gray {
        out.extend([*value, *value, *value, 255]);
    }
    out
}

pub struct PreparedPanels {
    normal_count: usize,
    additive_count: usize,
}

/// One pass renderer for every textured panel. Normal panels alpha-blend but write depth;
/// additive panels (neon/pools/holograms) never write depth and weight colour by source alpha.
pub struct PanelRenderer {
    normal: wgpu::RenderPipeline,
    additive: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_bind: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    instances: wgpu::Buffer,
    panel_slots: Vec<usize>,
    capacity: usize,
    slots: Vec<TextureSlot>,
}

const VERTICES: [CornerVertex; 4] = [
    CornerVertex { corner: [-0.5, 0.5], uv: [0.0, 0.0] },
    CornerVertex { corner: [-0.5, -0.5], uv: [0.0, 1.0] },
    CornerVertex { corner: [0.5, -0.5], uv: [1.0, 1.0] },
    CornerVertex { corner: [0.5, 0.5], uv: [1.0, 0.0] },
];
const INDICES: [u32; 6] = [0, 1, 2, 0, 2, 3];

fn vertex_layout<T>() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<T>() as u64,
        step_mode: if std::mem::size_of::<T>() == std::mem::size_of::<CornerVertex>() {
            wgpu::VertexStepMode::Vertex
        } else {
            wgpu::VertexStepMode::Instance
        },
        attributes: &[],
    }
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    additive: bool,
) -> wgpu::RenderPipeline {
    let vertex_attrs = [
        wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x2 },
        wgpu::VertexAttribute { offset: 8, shader_location: 1, format: wgpu::VertexFormat::Float32x2 },
    ];
    let instance_attrs = [
        wgpu::VertexAttribute { offset: 0, shader_location: 2, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 16, shader_location: 3, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 32, shader_location: 4, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 48, shader_location: 5, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 64, shader_location: 6, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 80, shader_location: 7, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 96, shader_location: 8, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 112, shader_location: 9, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 128, shader_location: 10, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 144, shader_location: 11, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 160, shader_location: 12, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 176, shader_location: 13, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 192, shader_location: 14, format: wgpu::VertexFormat::Float32x4 },
    ];
    let buffers = [
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<CornerVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attrs,
        }),
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<PanelInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &instance_attrs,
        }),
    ];
    let blend = if additive {
        wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        }
    } else {
        wgpu::BlendState::ALPHA_BLENDING
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if additive { "machi-panels-additive" } else { "machi-panels-normal" }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_panel"),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_panel"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(!additive),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl PanelRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("machi-panel-shader"),
            source: wgpu::ShaderSource::Wgsl(PANEL_SHADER.into()),
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-panel-camera-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-panel-texture-layout"),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("machi-panel-layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let normal = pipeline(device, &pipeline_layout, &shader, format, false);
        let additive = pipeline(device, &pipeline_layout, &shader, format, true);
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-panel-camera"),
            size: 128,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("machi-panel-camera-bind"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera_buffer.as_entire_binding() }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("machi-panel-vertices"),
            contents: bytemuck::cast_slice(&VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("machi-panel-indices"),
            contents: bytemuck::cast_slice(&INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-panel-instances"),
            size: (std::mem::size_of::<PanelInstance>() * 64) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            normal,
            additive,
            camera_buffer,
            camera_bind,
            texture_layout,
            sampler,
            vertices,
            indices,
            instances,
            capacity: 64,
            slots: Vec::new(),
            panel_slots: Vec::new(),
        }
    }

    fn upload_texture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, spec: &PanelSpec) -> usize {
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
                    &spec.rgba,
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
            &spec.rgba,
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
        panels: &[PanelSpec],
    ) -> PreparedPanels {
        let mut camera_data = [0.0f32; 32];
        camera_data[..16].copy_from_slice(&camera.view_proj.0);
        camera_data[16..].copy_from_slice(&camera.view.0);
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&camera_data));
        if panels.len() > self.capacity {
            self.capacity = panels.len().next_power_of_two();
            self.instances = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("machi-panel-instances"),
                size: (std::mem::size_of::<PanelInstance>() * self.capacity) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let mut ordered: Vec<&PanelSpec> = panels.iter().filter(|p| p.blend == PanelBlend::Normal).collect();
        let normal_count = ordered.len();
        ordered.extend(panels.iter().filter(|p| p.blend == PanelBlend::Additive));
        let mut data = Vec::with_capacity(ordered.len());
        self.panel_slots.clear();
        for spec in ordered {
            let slot = self.upload_texture(device, queue, spec);
            self.panel_slots.push(slot);
            data.push(PanelInstance {
                model: spec.model.0,
                tint: spec.tint,
                uv_rect: spec.uv_rect,
                params: spec.params,
                fx: spec.fx,
            });
        }
        if !data.is_empty() {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&data));
        }
        PreparedPanels { normal_count, additive_count: panels.len().saturating_sub(normal_count) }
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        prepared: &PreparedPanels,
    ) {
        let count = prepared.normal_count + prepared.additive_count;
        if count == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("machi-panels-pass"),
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
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(0, &self.camera_bind, &[]);
        let stride = std::mem::size_of::<PanelInstance>() as u64;
        for index in 0..count {
            pass.set_pipeline(if index >= prepared.normal_count { &self.additive } else { &self.normal });
            if let Some(slot) = self.panel_slots.get(index).and_then(|slot| self.slots.get(*slot)) {
                pass.set_bind_group(1, &slot.bind, &[]);
            }
            let start = index as u64 * stride;
            pass.set_vertex_buffer(1, self.instances.slice(start..start + stride));
            pass.draw_indexed(0..6, 0, 0..1);
        }
    }
}
