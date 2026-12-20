// The mesh+depth+lights renderer consuming mesh_ir — machi's GPU foundation. The pipeline:
// tessellated primitive geometry (gpu_mesh) is uploaded once per scene; every frame the live
// IR tree is re-walked into a flat instance buffer (model matrix + inverse-transpose normal
// basis + resolved material colour), so animation transforms and per-frame glow levels cost
// one buffer write and zero geometry rebuilds. Lighting is the hemisphere + directional sky
// rig plus a fixed-capacity point/spot array (gpu_light) consumed by mesh.wgsl's toon-step
// shader with the sheen specular lobe.
//
// Plug-in points for the later milestones: the post chain (tilt-shift DoF, bloom, grade)
// renders this pass into an HDR scene target instead of the surface — mesh.wgsl already
// outputs HDR linear colour for glow materials above 1.0. The directional sun/moon shadow
// map is a separate depth-only pass bound at group(0) binding(1), redrawn only when
// sky_lights' hysteresis or scene invalidation asks for it; sign text composits as additional
// instanced panels after the opaque pass.

use crate::math3d::Mat4;

use super::gpu_camera::CameraFrame;
use super::gpu_light::{LightRig, LightingUniform};
use super::gpu_mesh::{DrawBatch, INSTANCE_STRIDE, MaterialFrame, MeshGeometry, MeshScene, MeshVertex};

pub const MESH_SHADER: &str = include_str!("../../../shaders/machi/mesh.wgsl");
pub const SHADOW_SHADER: &str = include_str!("../../../shaders/machi/shadow.wgsl");
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

struct GpuMesh {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
}

/// Uploaded primitive geometry, index-aligned with `MeshScene::geometries()`. Upload once
/// per scene build; re-upload only if the scene tree itself is rebuilt.
pub struct GeometryStore {
    meshes: Vec<GpuMesh>,
}

impl GeometryStore {
    pub fn new(device: &wgpu::Device, scene: &MeshScene) -> Self {
        GeometryStore::from_geometries(device, scene.geometries())
    }

    pub fn from_geometries(device: &wgpu::Device, geometries: &[MeshGeometry]) -> Self {
        let meshes = geometries
            .iter()
            .enumerate()
            .map(|(index, geometry)| {
                let vertex = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("machi-vertex"),
                    size: (geometry.vertices.len().max(1) * std::mem::size_of::<MeshVertex>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("machi-index"),
                    size: (geometry.indices.len().max(1) * 4) as u64,
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let _ = index;
                GpuMesh { vertex, index: index_buffer, index_count: geometry.indices.len() as u32 }
            })
            .collect();
        GeometryStore { meshes }
    }

    pub fn upload(&self, queue: &wgpu::Queue, geometries: &[MeshGeometry]) {
        for (mesh, geometry) in self.meshes.iter().zip(geometries.iter()) {
            if !geometry.vertices.is_empty() {
                queue.write_buffer(&mesh.vertex, 0, bytemuck::cast_slice(&geometry.vertices));
            }
            if !geometry.indices.is_empty() {
                queue.write_buffer(&mesh.index, 0, bytemuck::cast_slice(&geometry.indices));
            }
        }
    }
}

/// What one frame draws: the batch table into the uploaded instance buffer. Batches are
/// stable within a frame; the render pass draws opaque first, then transparent without
/// depth writes.
pub struct PreparedFrame {
    batches: Vec<DrawBatch>,
    instance_count: u32,
    shadow_redraw: bool,
}

pub struct MeshRenderer {
    opaque: wgpu::RenderPipeline,
    transparent: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    shadow_bind_group: wgpu::BindGroup,
    shadow_sampler: wgpu::Sampler,
    shadow_texture_size: u32,
    shadow_view: wgpu::TextureView,
    shadow_valid: bool,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
}

/// The depth attachment, kept outside the renderer so borrowck never has to reconcile a
/// mutably-borrowed depth view with the immutably-borrowed pipelines in one render call.
pub struct DepthTarget {
    size: (u32, u32),
    view: wgpu::TextureView,
}

impl DepthTarget {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("machi-depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            // TEXTURE_BINDING is additive for the post chain: the tilt-shift lens pass
            // depth-reads this texture through textureLoad (never while attached).
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        DepthTarget { size: (width, height), view: texture.create_view(&wgpu::TextureViewDescriptor::default()) }
    }

    pub fn for_size(device: &wgpu::Device, current: &mut Option<DepthTarget>, width: u32, height: u32) {
        let stale = matches!(current, Some(target) if target.size != (width, height));
        if stale {
            *current = None;
        }
        if current.is_none() {
            *current = Some(DepthTarget::new(device, width, height));
        }
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }
}

const MESH_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
];

const INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 9] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 2 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 3 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 4 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 5 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 6 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 80, shader_location: 7 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 96, shader_location: 8 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 112, shader_location: 9 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 128, shader_location: 10 },
];

fn mesh_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<MeshVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &MESH_VERTEX_ATTRIBUTES,
    }
}

fn instance_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: INSTANCE_STRIDE,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &INSTANCE_ATTRIBUTES,
    }
}

pub(crate) fn create_shadow_view(device: &wgpu::Device, size: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("machi-directional-shadow"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

fn lighting_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform_buffer: &wgpu::Buffer,
    shadow_view: &wgpu::TextureView,
    shadow_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("machi-lighting-bind"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(shadow_view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(shadow_sampler) },
        ],
    })
}

impl MeshRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("machi-mesh"),
            source: wgpu::ShaderSource::Wgsl(MESH_SHADER.into()),
        });
        let buffer_binding = |visibility| wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<LightingUniform>() as u64),
            },
            count: None,
        };
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-lighting"),
            entries: &[
                buffer_binding(wgpu::ShaderStages::VERTEX_FRAGMENT),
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
        let shadow_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-shadow-depth-layout"),
            entries: &[buffer_binding(wgpu::ShaderStages::VERTEX)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("machi-mesh-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let make_pipeline = |transparent: bool, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(mesh_vertex_layout()), Some(instance_layout())],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: if transparent {
                            // Fragments write premultiplied colour (rgb × alpha) — a pure
                            // one / one-minus-src-alpha over blend.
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
                        } else {
                            None
                        },
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(!transparent),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let opaque = make_pipeline(false, "machi-mesh-opaque");
        let transparent = make_pipeline(true, "machi-mesh-transparent");

        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("machi-shadow-depth"),
            source: wgpu::ShaderSource::Wgsl(SHADOW_SHADER.into()),
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("machi-shadow-depth-pipeline-layout"),
            bind_group_layouts: &[Some(&shadow_bind_group_layout)],
            immediate_size: 0,
        });
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("machi-shadow-depth"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_shadow"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(mesh_vertex_layout()), Some(instance_layout())],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-lighting-uniform"),
            size: std::mem::size_of::<LightingUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_texture_size = 1;
        let shadow_view = create_shadow_view(device, shadow_texture_size);
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("machi-shadow-comparison"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_group =
            lighting_bind_group(device, &bind_group_layout, &uniform_buffer, &shadow_view, &shadow_sampler);
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("machi-shadow-depth-bind"),
            layout: &shadow_bind_group_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() }],
        });
        let initial_capacity = 4096usize;
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-instances"),
            size: INSTANCE_STRIDE * initial_capacity as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        MeshRenderer {
            opaque,
            transparent,
            shadow,
            uniform_buffer,
            bind_group,
            shadow_bind_group,
            shadow_sampler,
            shadow_texture_size,
            shadow_view,
            shadow_valid: false,
            instance_buffer,
            instance_capacity: initial_capacity,
        }
    }

    pub(crate) fn shadow_map_view(&self) -> &wgpu::TextureView {
        &self.shadow_view
    }

    pub(crate) fn shadow_sampler(&self) -> &wgpu::Sampler {
        &self.shadow_sampler
    }

    /// Resize the directional shadow texture when quality scaling changes it. A one-pixel
    /// placeholder stays bound while shadows are off so the lit pipeline never needs a
    /// second bind-group/pipeline variant.
    fn ensure_shadow_resources(&mut self, device: &wgpu::Device, requested_size: u32) -> bool {
        let size = requested_size.max(1);
        if self.shadow_texture_size == size {
            return false;
        }
        self.shadow_view = create_shadow_view(device, size);
        self.shadow_texture_size = size;
        let lit_layout = self.opaque.get_bind_group_layout(0);
        self.bind_group =
            lighting_bind_group(device, &lit_layout, &self.uniform_buffer, &self.shadow_view, &self.shadow_sampler);
        self.shadow_valid = false;
        true
    }

    /// Collect the frame: walk the live IR tree, resolve materials against this frame's
    /// palette/glow state, upload the lighting uniform and the instance buffer.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &MeshScene,
        camera: &CameraFrame,
        rig: &LightRig,
        materials: &MaterialFrame<'_>,
    ) -> PreparedFrame {
        let collected = scene.collect(materials);
        if collected.instances.len() > self.instance_capacity {
            self.instance_capacity = collected.instances.len().next_power_of_two();
            self.instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("machi-instances"),
                size: INSTANCE_STRIDE * self.instance_capacity as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !collected.instances.is_empty() {
            queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(&collected.instances));
        }
        let uniform = LightingUniform::new(camera.view_proj.0, camera.position, rig);
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
        let resized = self.ensure_shadow_resources(device, rig.shadow_map_size);
        let shadow_redraw = rig.shadow_map_size > 0 && (rig.shadow_redraw || resized || !self.shadow_valid);
        if shadow_redraw {
            // prepare() and render() are paired by every integration path; marking validity here
            // mirrors three.js, where shadowMap.needsUpdate is consumed by rendering that frame.
            self.shadow_valid = true;
        }
        PreparedFrame { batches: collected.batches, instance_count: collected.instances.len() as u32, shadow_redraw }
    }

    /// Redraw the sun/moon depth map on demand. This is intentionally a separate render pass:
    /// the original uses shadowMap.autoUpdate = false, so the texture persists unchanged while
    /// the time-of-day direction hysteresis says it is still close enough.
    fn render_shadow(&self, encoder: &mut wgpu::CommandEncoder, geometry: &GeometryStore, frame: &PreparedFrame) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("machi-shadow-pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shadow_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.shadow);
        pass.set_bind_group(0, &self.shadow_bind_group, &[]);
        for batch in frame.batches.iter().filter(|batch| batch.cast_shadow) {
            let Some(mesh) = geometry.meshes.get(batch.mesh) else { continue };
            if mesh.index_count == 0 || batch.count == 0 {
                continue;
            }
            let start = batch.start as u64 * INSTANCE_STRIDE;
            let end = start + batch.count as u64 * INSTANCE_STRIDE;
            pass.set_vertex_buffer(0, mesh.vertex.slice(..));
            pass.set_vertex_buffer(1, self.instance_buffer.slice(start..end));
            pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..batch.count);
        }
    }

    /// Record the frame into `encoder`. Opaque batches write depth first; transparent
    /// (glass, shadow decals) blend over them without depth writes. Within-batch ordering
    /// is the scene order — the original relies on depth for opaque sorting too.
    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        geometry: &GeometryStore,
        frame: &PreparedFrame,
        clear: [f64; 4],
    ) {
        if frame.shadow_redraw {
            self.render_shadow(encoder, geometry, frame);
        }
        if frame.instance_count == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("machi-mesh-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: clear[0], g: clear[1], b: clear[2], a: clear[3] }),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_bind_group(0, &self.bind_group, &[]);
        for transparent_pass in [false, true] {
            if transparent_pass {
                pass.set_pipeline(&self.transparent);
            } else {
                pass.set_pipeline(&self.opaque);
            }
            for batch in frame.batches.iter().filter(|batch| batch.transparent == transparent_pass) {
                let Some(mesh) = geometry.meshes.get(batch.mesh) else { continue };
                if mesh.index_count == 0 || batch.count == 0 {
                    continue;
                }
                let start = batch.start as u64 * INSTANCE_STRIDE;
                let end = start + batch.count as u64 * INSTANCE_STRIDE;
                pass.set_vertex_buffer(0, mesh.vertex.slice(..));
                pass.set_vertex_buffer(1, self.instance_buffer.slice(start..end));
                pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..batch.count);
            }
        }
    }
}

/// Convenience bundling for integrators: camera matrices plus rig in one place.
pub fn view_proj(camera: &CameraFrame) -> Mat4 {
    camera.view_proj
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::camera::{DEG, MachiView, Vec3};
    use crate::styles::machi::gpu_camera::camera_frame;
    use crate::styles::machi::gpu_light::LocalLight;
    use crate::styles::machi::gpu_mesh::TransformUpdate;
    use crate::styles::machi::materials::{ColorBlend, GlowLevels, GlowSpec};
    use crate::styles::machi::mesh_ir::{MaterialRef, Node, Primitive, box_at, cylinder_at};
    use crate::styles::machi::palette::{PaletteTheme, resolve_palette};

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake, Waker};
        struct Noop;
        impl Wake for Noop {
            fn wake(self: Arc<Self>) {}
        }
        let waker = Waker::from(Arc::new(Noop));
        let mut context = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn theme() -> PaletteTheme {
        PaletteTheme {
            background: "#09090b".into(),
            primary: "#f4f4f5".into(),
            accent: "#ff6600".into(),
            secondary: "#71717a".into(),
            word_colors: vec![],
        }
    }

    fn test_camera() -> crate::styles::machi::gpu_camera::CameraFrame {
        let points = vec![
            Vec3 { x: -5.0, y: 0.0, z: -4.0 },
            Vec3 { x: 5.0, y: 0.0, z: 4.0 },
            Vec3 { x: -4.0, y: 4.5, z: 0.0 },
            Vec3 { x: 4.0, y: 4.5, z: 0.0 },
        ];
        let home = MachiView { azimuth: 38.0 * DEG, elevation: 30.0 * DEG, zoom: 1.35 };
        camera_frame(&points, home, home, 1.0, 0.0, 0.0)
    }

    fn test_rig() -> LightRig {
        let mut rig = LightRig::default();
        rig.lights.push(LocalLight::point([1.5, 2.5, 2.0], [1.0, 0.45, 0.2], 5.0, 7.0));
        rig.lights.push(LocalLight::point([-2.5, 3.0, -1.0], [0.3, 0.6, 1.0], 3.5, 6.0));
        rig.lights.push(LocalLight::spot([3.0, 4.5, 2.5], [3.0, 0.0, 2.5], [0.8, 0.9, 1.0], 14.0, 9.0, 0.7, 0.5));
        rig
    }

    /// A scene touching every primitive plus instancing, glass, glow and a named dynamic
    /// node — the visual baseline for the PNG eyeballing pass.
    fn showcase_scene() -> Node {
        let toon = |key: &str| MaterialRef::Toon(key.to_string());
        let glow = |role: &str| MaterialRef::Glow(role.to_string());
        let mut children = vec![
            Node::mesh(Primitive::Plane { width: 9.0, depth: 7.0 }, toon("asphalt"), "Ground").at(0.0, 0.0, 0.0),
            box_at(toon("concrete"), [1.4, 2.2, 1.2], [-2.6, 0.0, -1.2], 0.04, "BuildingA"),
            box_at(toon("plinthMid"), [1.1, 1.5, 1.0], [-0.8, 0.0, -1.6], 0.04, "BuildingB"),
            cylinder_at(toon("metal"), 0.45, 1.6, [1.2, 0.0, -1.4], 16, "Tank"),
            Node::mesh(Primitive::Sphere { radius: 0.5, segments: 16 }, toon("caution"), "Ball").at(2.6, 0.5, -0.8),
            Node::mesh(
                Primitive::SphereCap {
                    radius: 0.5,
                    segments: 14,
                    theta_start: std::f64::consts::PI * 0.55,
                    theta_length: std::f64::consts::PI * 0.45,
                },
                toon("darkMetal"),
                "Wok",
            )
            .at(2.6, 0.8, 0.8),
            Node::mesh(
                Primitive::Torus { radius: 0.42, tube: 0.1, radial_segments: 8, tubular_segments: 20 },
                toon("rubber"),
                "Tire",
            )
            .at(0.6, 0.55, 1.6)
            .rotated_euler(0.0, 0.6, 0.0),
            Node::mesh(
                Primitive::Cone { radius: 0.5, height: 0.9, segments: 12, open: false },
                toon("stopRed"),
                "Cone",
            )
            .at(-1.6, 0.45, 1.4),
            Node::mesh(Primitive::Panel { width: 1.6, height: 0.9 }, glow("neonRim"), "GlowPanel").at(-2.6, 1.6, -0.55),
            Node::mesh(Primitive::Panel { width: 1.2, height: 1.4 }, MaterialRef::Glass, "GlassPane")
                .at(1.2, 1.2, -0.7)
                .rotated_y(0.5),
            Node::mesh(
                Primitive::Prism { shape: vec![[-0.7, -0.5], [0.7, -0.5], [0.0, 0.7]], depth: 0.12 },
                toon("metal"),
                "Lid",
            )
            .at(-3.6, 2.6, 1.6),
            Node::mesh(
                Primitive::Extrude {
                    shape: vec![
                        [-0.6, -0.25],
                        [0.2, -0.25],
                        [0.2, -0.5],
                        [0.7, 0.0],
                        [0.2, 0.5],
                        [0.2, 0.25],
                        [-0.6, 0.25],
                    ],
                    depth: 0.14,
                },
                glow("lampHead"),
                "Arrow",
            )
            .at(3.4, 2.2, -1.6)
            .rotated_y(-0.5),
            Node::mesh(Primitive::Disc { radius: 0.4, segments: 20 }, toon("mirrorPole"), "Mirror")
                .at(-3.8, 1.5, 0.4)
                .rotated_y(0.9),
            Node::mesh(
                Primitive::CylinderArc {
                    radius: 0.5,
                    height: 0.8,
                    segments: 16,
                    theta_start: -std::f64::consts::FRAC_PI_2,
                    theta_length: std::f64::consts::PI,
                },
                glow("jukebox"),
                "Arch",
            )
            .at(-0.4, 0.4, 2.6),
            Node::mesh(
                Primitive::Tube {
                    path: vec![[-3.5, 2.6, -2.0], [-1.5, 2.1, -2.2], [0.5, 2.5, -2.0]],
                    radius: 0.03,
                    radial_segments: 6,
                },
                toon("wire"),
                "Wire",
            ),
            box_at(glow("pendant"), [0.5, 0.5, 0.5], [0.0, 1.2, 0.3], 0.02, "Animated/Spinner").dynamic(),
        ];
        // An instanced batch: lit windows with per-instance colours on the big building.
        let instances = (0..4)
            .map(|i| crate::styles::machi::mesh_ir::Instance {
                placement: crate::styles::machi::mesh_ir::Placement {
                    position: [-2.95 + i as f64 * 0.35, 1.4, -0.58],
                    rotation_y: 0.0,
                    quaternion: None,
                },
                scale: [0.2, 0.3, 1.0],
                color: Some([1.8, 1.1, 0.35]),
                product_color: None,
            })
            .collect();
        children.push(Node::Instanced {
            primitive: Primitive::Panel { width: 1.0, height: 1.0 },
            material: glow("barWindow"),
            instances,
            name: "Windows".to_string(),
            cast_shadow: false,
            receive_shadow: false,
        });
        Node::group("showcase", children)
    }

    struct RenderedImage {
        data: Vec<u8>,
        width: u32,
        height: u32,
    }

    impl RenderedImage {
        fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
            let offset = ((y * self.width + x) * 4) as usize;
            [self.data[offset], self.data[offset + 1], self.data[offset + 2]]
        }

        fn count_lit(&self, threshold: u8) -> usize {
            self.data.chunks_exact(4).filter(|px| px[0].max(px[1]).max(px[2]) > threshold).count()
        }
    }

    fn render_offscreen(
        scene: &MeshScene,
        materials: &MaterialFrame<'_>,
        width: u32,
        height: u32,
    ) -> Option<RenderedImage> {
        let rig = test_rig();
        render_offscreen_with_rig(scene, materials, width, height, &rig)
    }

    fn render_offscreen_with_rig(
        scene: &MeshScene,
        materials: &MaterialFrame<'_>,
        width: u32,
        height: u32,
        rig: &LightRig,
    ) -> Option<RenderedImage> {
        let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
            eprintln!("no GPU available; skipping");
            return None;
        };
        let (device, queue) = (&device, &queue);
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = MeshRenderer::new(device, format);
        let geometry = GeometryStore::new(device, scene);
        geometry.upload(queue, scene.geometries());
        let camera = test_camera();
        let frame = renderer.prepare(device, queue, scene, &camera, rig, materials);

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("machi-test-target"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_target = DepthTarget::new(device, width, height);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.render(&mut encoder, &target, depth_target.view(), &geometry, &frame, [0.012, 0.015, 0.03, 1.0]);

        let bytes_per_row = width * 4;
        let padded = (bytes_per_row + 255) / 256 * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-readback"),
            size: (padded * height) as u64,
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
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let mapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = mapped.clone();
        slice.map_async(wgpu::MapMode::Read, move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        for _ in 0..20_000 {
            let _ = device.poll(wgpu::PollType::Poll);
            if mapped.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            std::thread::yield_now();
        }
        if !mapped.load(std::sync::atomic::Ordering::SeqCst) {
            eprintln!("readback never mapped; skipping");
            return None;
        }
        let data = slice.get_mapped_range().expect("mapped buffer");
        let mut tight = vec![0u8; (width * height * 4) as usize];
        for row in 0..height {
            let src = (row * padded) as usize;
            let dst = (row * width * 4) as usize;
            tight[dst..dst + (width * 4) as usize].copy_from_slice(&data[src..src + (width * 4) as usize]);
        }
        drop(data);
        readback.unmap();
        Some(RenderedImage { data: tight, width, height })
    }

    fn save_png(image: &RenderedImage, name: &str) {
        let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/machi-visual");
        if std::fs::create_dir_all(&out_dir).is_ok() {
            let png = out_dir.join(name);
            if image::save_buffer(&png, &image.data, image.width, image.height, image::ColorType::Rgba8).is_ok() {
                eprintln!("saved {}", png.display());
            }
        }
    }

    fn material_frame<'a>(
        blend: &'a ColorBlend,
        glows: Option<&'a GlowLevels>,
        overrides: &'a [(String, [f32; 3])],
    ) -> MaterialFrame<'a> {
        MaterialFrame { blend, glows, overrides, wetness: 0.35 }
    }

    fn setup_glows() -> GlowLevels {
        let mut glows = GlowLevels::new();
        glows.define("neonRim", "neon", GlowSpec::at(2.2));
        glows.define("pendant", "interiorLight", GlowSpec::at(2.0));
        glows.define("jukebox", "neon", GlowSpec::at(1.6));
        glows.define("lampHead", "streetLight", GlowSpec::at(2.4));
        glows.define("barWindow", "interiorLight", GlowSpec::at(1.8));
        glows
    }

    #[test]
    fn every_primitive_renders_lit_and_saves_png() {
        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let glows = setup_glows();
        let materials = material_frame(&blend, Some(&glows), &[]);
        let scene = MeshScene::new(showcase_scene());
        let Some(image) = render_offscreen(&scene, &materials, 640, 640) else { return };
        save_png(&image, "showcase.png");
        // Threshold 60 sits above the clear colour's brightest channel (~48) so only
        // genuinely lit geometry counts — not the navy background.
        let lit = image.count_lit(60);
        assert!(lit > 30_000, "the miniature fills real screen area: {lit} px lit of {}", image.width * image.height);
        // The scene has warm (lamp/orange glow) and cold (cyan spot/moon) sources: both
        // red-dominant and blue-dominant pixels must exist in meaningful numbers.
        let mut warm = 0usize;
        let mut cold = 0usize;
        for px in image.data.chunks_exact(4) {
            if px[0] as i32 > px[2] as i32 + 30 && px[0] > 60 {
                warm += 1;
            }
            if px[2] as i32 > px[0] as i32 + 25 && px[2] > 60 {
                cold += 1;
            }
        }
        assert!(warm > 400, "warm lights land: {warm} px");
        assert!(cold > 400, "cold lights land: {cold} px");
    }

    #[test]
    fn nearer_box_occludes_farther_box() {
        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        // Both boxes pure emissive so the test reads exact albedo, not shading. They overlap
        // heavily along the view direction; the near one is smaller and closer to the camera.
        let far = box_at(MaterialRef::Glow("farBox".into()), [2.6, 2.6, 0.4], [0.0, 0.0, -1.4], 0.0, "Far");
        let near = box_at(MaterialRef::Glow("nearBox".into()), [1.2, 1.2, 0.4], [0.1, 0.5, 1.2], 0.0, "Near");
        let scene = MeshScene::new(Node::group("depth", vec![far, near]));
        let overrides = vec![("farBox".to_string(), [0.0, 2.0, 0.0]), ("nearBox".to_string(), [2.0, 0.0, 0.0])];
        let materials = material_frame(&blend, None, &overrides);
        let Some(image) = render_offscreen(&scene, &materials, 320, 320) else { return };
        save_png(&image, "depth-occlusion.png");

        // Deterministic sampling: project world points through the same camera matrix and
        // read the pixels they land on. NDC x/y ∈ [-1, 1], y up — image rows go down.
        let camera = test_camera();
        let sample_at = |world: [f64; 3]| {
            let clip = camera.view_proj.transform_point(world);
            let x = ((clip[0] * 0.5 + 0.5) * image.width as f64) as u32;
            let y = ((0.5 - clip[1] * 0.5) * image.height as f64) as u32;
            image.pixel(x.min(image.width - 1), y.min(image.height - 1))
        };
        // The near box's front-face centre must be red where it overlaps the far box.
        let near_px = sample_at([0.1, 1.1, 1.2]);
        assert!(
            near_px[0] > 90 && near_px[0] as u16 > near_px[1] as u16 + 60,
            "near box wins the overlap: {near_px:?}"
        );
        // The far box top-left corner region, outside the near silhouette, stays green.
        let far_px = sample_at([-0.9, 2.2, -1.4]);
        assert!(far_px[1] > 70 && far_px[1] as u16 > far_px[0] as u16 + 30, "far box visible around it: {far_px:?}");
        // Depth inversion would paint green over the whole overlap: scan a small patch
        // around the near centre and require every lit pixel to be red-dominant.
        let clip = camera.view_proj.transform_point([0.1, 1.1, 1.2]);
        let cx = ((clip[0] * 0.5 + 0.5) * image.width as f64) as i32;
        let cy = ((0.5 - clip[1] * 0.5) * image.height as f64) as i32;
        for dy in -4..=4 {
            for dx in -4..=4 {
                let px = image.pixel(
                    (cx + dx).clamp(0, image.width as i32 - 1) as u32,
                    (cy + dy).clamp(0, image.height as i32 - 1) as u32,
                );
                if px[0].max(px[1]).max(px[2]) > 40 {
                    assert!(
                        px[0] as u16 > px[1] as u16 + 20,
                        "no green inside the near silhouette: {px:?} at ({cx}+{dx}, {cy}+{dy})"
                    );
                }
            }
        }
    }

    #[test]
    fn shadow_depth_pass_is_on_demand_and_quality_resize_redraws() {
        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let materials = material_frame(&blend, None, &[]);
        let scene = MeshScene::new(Node::mesh(
            Primitive::Plane { width: 2.0, depth: 2.0 },
            MaterialRef::Toon("asphalt".into()),
            "Ground",
        ));
        let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
            eprintln!("no GPU available; skipping");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = MeshRenderer::new(&device, format);
        let camera = test_camera();
        let mut rig = LightRig::default();
        rig.shadow_map_size = 1024;
        rig.shadow_redraw = true;
        let first = renderer.prepare(&device, &queue, &scene, &camera, &rig, &materials);
        assert!(first.shadow_redraw, "explicit invalidation redraws");
        rig.shadow_redraw = false;
        let steady = renderer.prepare(&device, &queue, &scene, &camera, &rig, &materials);
        assert!(!steady.shadow_redraw, "the static map is reused until hysteresis fires");
        rig.shadow_map_size = 2048;
        let resized = renderer.prepare(&device, &queue, &scene, &camera, &rig, &materials);
        assert!(resized.shadow_redraw, "quality resize reallocates and repopulates the map");
        rig.shadow_map_size = 0;
        rig.shadow_redraw = true;
        let disabled = renderer.prepare(&device, &queue, &scene, &camera, &rig, &materials);
        assert!(!disabled.shadow_redraw, "quality-off never runs the depth pass");
    }

    #[test]
    fn directional_shadow_map_darkens_geometry_and_cast_flag_controls_occlusion() {
        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let materials = material_frame(&blend, None, &[]);
        let scene_for = |cast_shadows: bool| {
            let ground =
                Node::mesh(Primitive::Plane { width: 8.0, depth: 7.0 }, MaterialRef::Toon("asphalt".into()), "Ground")
                    .at(0.0, 0.0, 0.0)
                    .no_cast_shadow();
            let mut caster =
                box_at(MaterialRef::Toon("concrete".into()), [1.1, 2.4, 1.0], [-1.2, 0.0, -0.8], 0.02, "Caster");
            if !cast_shadows {
                caster = caster.no_cast_shadow();
            }
            MeshScene::new(Node::group("shadowtest", vec![ground, caster]))
        };
        let mut rig = LightRig::default();
        rig.lights.clear();
        rig.hemi_intensity = 0.0;
        rig.sun_intensity = 2.0;
        rig.shadow_redraw = true;

        let scene = scene_for(true);
        let Some(shadowed) = render_offscreen_with_rig(&scene, &materials, 400, 400, &rig) else { return };
        let mut unshadowed_rig = rig.clone();
        unshadowed_rig.shadow_map_size = 0;
        let Some(unshadowed) = render_offscreen_with_rig(&scene, &materials, 400, 400, &unshadowed_rig) else { return };
        save_png(&shadowed, "shadow-map-on.png");
        save_png(&unshadowed, "shadow-map-off.png");
        let mut darker = 0usize;
        for (on, off) in shadowed.data.chunks_exact(4).zip(unshadowed.data.chunks_exact(4)) {
            let on_max = on[0].max(on[1]).max(on[2]);
            let off_max = off[0].max(off[1]).max(off[2]);
            if off_max > 55 && off_max as i16 > on_max as i16 + 18 {
                darker += 1;
            }
        }
        assert!(darker > 250, "the caster leaves a substantial directional shadow: {darker} darker px");

        let casterless = scene_for(false);
        let Some(no_caster_on) = render_offscreen_with_rig(&casterless, &materials, 400, 400, &rig) else { return };
        let Some(no_caster_off) = render_offscreen_with_rig(&casterless, &materials, 400, 400, &unshadowed_rig) else {
            return;
        };
        let different = no_caster_on
            .data
            .chunks_exact(4)
            .zip(no_caster_off.data.chunks_exact(4))
            .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(x, y)| (*x as i16 - *y as i16).abs() > 2))
            .count();
        assert!(different < 20, "no_cast_shadow removes occluders from the depth pass: {different} differing px");
    }

    #[test]
    fn glow_levels_modulate_brightness_without_geometry_rebuild() {
        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let mut glows = GlowLevels::new();
        glows.define("neonRim", "neon", GlowSpec::at(2.0));
        let scene = MeshScene::new(Node::group(
            "glowtest",
            vec![
                Node::mesh(Primitive::Panel { width: 3.5, height: 2.5 }, MaterialRef::Glow("neonRim".into()), "Panel")
                    .at(0.0, 1.5, 0.0),
            ],
        ));
        let dim = {
            let mut g = GlowLevels::new();
            g.define("neonRim", "neon", GlowSpec::at(2.0));
            g.set_level("neonRim", 0.15);
            g
        };
        let materials_dim = material_frame(&blend, Some(&dim), &[]);
        let Some(dim_image) = render_offscreen(&scene, &materials_dim, 320, 320) else { return };
        let _ = &glows;
        let materials_bright = material_frame(&blend, Some(&glows), &[]);
        let Some(bright_image) = render_offscreen(&scene, &materials_bright, 320, 320) else { return };
        save_png(&bright_image, "glow-bright.png");
        let sample = |image: &RenderedImage| {
            let mut best = 0u32;
            for y in 0..image.height {
                for x in 0..image.width {
                    let px = image.pixel(x, y);
                    best = best.max(px[0] as u32 + px[1] as u32 + px[2] as u32);
                }
            }
            best
        };
        let dim_peak = sample(&dim_image);
        let bright_peak = sample(&bright_image);
        assert!(bright_peak > dim_peak + 60, "level 1.0 outshines 0.15: dim {dim_peak}, bright {bright_peak}");
    }

    #[test]
    fn transform_update_moves_geometry_per_frame() {
        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let mut scene = MeshScene::new(Node::group(
            "anim",
            vec![box_at(MaterialRef::Glow("mover".into()), [0.9, 0.9, 0.9], [-2.2, 0.6, 0.0], 0.0, "Mover").dynamic()],
        ));
        let overrides = vec![("mover".to_string(), [2.0, 1.0, 0.2])];
        let materials = material_frame(&blend, None, &overrides);
        let Some(before) = render_offscreen(&scene, &materials, 320, 320) else { return };
        let mover = scene.node_id("Mover").expect("mover node");
        let applied = scene.apply_transforms(&[TransformUpdate::position(mover, [2.2, 1.05, 0.0])]);
        assert_eq!(applied, 1, "the mover node is found");
        let Some(after) = render_offscreen(&scene, &materials, 320, 320) else { return };
        save_png(&before, "anim-before.png");
        save_png(&after, "anim-after.png");
        // The orange centroid must move rightward on screen (camera looks from +x-ish
        // azimuth, so world +x projects screen-right).
        let centroid_x = |image: &RenderedImage| {
            let mut sum = 0f64;
            let mut count = 0f64;
            for y in 0..image.height {
                for x in 0..image.width {
                    let px = image.pixel(x, y);
                    if px[0] > 100 && px[0] as u16 > px[2] as u16 + 40 {
                        sum += x as f64;
                        count += 1.0;
                    }
                }
            }
            if count > 0.0 { sum / count } else { -1.0 }
        };
        let (b, a) = (centroid_x(&before), centroid_x(&after));
        assert!(b > 0.0 && a > 0.0, "orange pixels in both frames");
        assert!(a - b > 40.0, "the box moved right across the frame: {b} → {a}");
    }

    /// Integration evidence: the real konbini corner — every primitive in scene-authored
    /// combinations, instanced product batches, the scene's own light descriptions — renders
    /// through the pipeline with correct occlusion and warm/cool light separation.
    #[test]
    fn konbini_scene_renders_through_the_real_pipeline() {
        use crate::styles::machi::konbini::layout::{VIEW_AZIMUTH, VIEW_ELEVATION, VIEW_ZOOM};
        use crate::styles::machi::konbini::scene::{build_konbini, framing_points};

        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let mut glows = GlowLevels::new();
        for (role, key, level) in [
            ("ceilingLight", "interiorLight", 2.2f32),
            ("fridgeGlow", "vendingLight", 1.8),
            ("lampHead", "streetLight", 2.6),
            ("neonRim", "neon", 2.4),
            ("redLamp", "stopRed", 2.0),
            ("screen", "signText", 1.8),
            ("snackCase", "interiorLight", 1.6),
            ("vendingGlow", "vendingLight", 2.2),
            ("warmWindow", "interiorLight", 1.8),
        ] {
            glows.define(role, key, GlowSpec::at(level));
        }
        let lines: Vec<folia_core::Line> = (0..4)
            .map(|i| folia_core::Line {
                text: format!("line{i}"),
                start: i as f64 * 4.0,
                end: i as f64 * 4.0 + 3.0,
                ..Default::default()
            })
            .collect();
        let assembly = build_konbini(&lines, "42");
        let scene = MeshScene::new(assembly.world);

        let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
            eprintln!("no GPU available; skipping");
            return;
        };
        let (device, queue) = (&device, &queue);
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = MeshRenderer::new(device, format);
        let geometry = GeometryStore::new(device, &scene);
        geometry.upload(queue, scene.geometries());
        let (width, height) = (800u32, 600u32);
        let points: Vec<Vec3> = framing_points().iter().map(|p| Vec3 { x: p[0], y: p[1], z: p[2] }).collect();
        let home = MachiView { azimuth: VIEW_AZIMUTH, elevation: VIEW_ELEVATION, zoom: VIEW_ZOOM };
        let camera = camera_frame(&points, home, home, width as f64 / height as f64, 0.0, 0.0);
        let mut rig = test_rig();
        rig.lights.clear();
        for desc in &assembly.lights {
            let color = blend.get(desc.color_key);
            let position = [desc.position[0] as f32, desc.position[1] as f32, desc.position[2] as f32];
            rig.lights.push(if let Some(target) = desc.target {
                crate::styles::machi::gpu_light::LocalLight::spot(
                    position,
                    [target[0] as f32, target[1] as f32, target[2] as f32],
                    color,
                    desc.intensity as f32,
                    desc.distance as f32,
                    desc.angle as f32,
                    desc.penumbra as f32,
                )
            } else {
                crate::styles::machi::gpu_light::LocalLight::point(
                    position,
                    color,
                    desc.intensity as f32,
                    desc.distance as f32,
                )
            });
        }
        let materials = material_frame(&blend, Some(&glows), &[]);
        let frame = renderer.prepare(device, queue, &scene, &camera, &rig, &materials);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("machi-konbini-target"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_target = DepthTarget::new(device, width, height);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.render(&mut encoder, &target, depth_target.view(), &geometry, &frame, [0.012, 0.015, 0.03, 1.0]);
        let bytes_per_row = width * 4;
        let padded = (bytes_per_row + 255) / 256 * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-readback"),
            size: (padded * height) as u64,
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
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let mapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = mapped.clone();
        slice.map_async(wgpu::MapMode::Read, move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        for _ in 0..20_000 {
            let _ = device.poll(wgpu::PollType::Poll);
            if mapped.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(mapped.load(std::sync::atomic::Ordering::SeqCst), "readback mapped");
        let data = slice.get_mapped_range().expect("mapped buffer");
        let mut tight = vec![0u8; (width * height * 4) as usize];
        for row in 0..height {
            let src = (row * padded) as usize;
            let dst = (row * width * 4) as usize;
            tight[dst..dst + (width * 4) as usize].copy_from_slice(&data[src..src + (width * 4) as usize]);
        }
        drop(data);
        readback.unmap();
        let image = RenderedImage { data: tight, width, height };
        save_png(&image, "konbini-scene.png");
        let lit = image.count_lit(60);
        assert!(lit > 100_000, "the corner fills the frame: {lit} lit px");
        // The shopfront glows warm; the night and neon cyan read cold.
        let mut warm = 0usize;
        let mut cold = 0usize;
        for px in image.data.chunks_exact(4) {
            if px[0] as i32 > px[2] as i32 + 25 && px[0] > 80 {
                warm += 1;
            }
            if px[2] as i32 > px[0] as i32 + 20 && px[2] > 80 {
                cold += 1;
            }
        }
        assert!(warm > 2500, "interior/vending warmth reads: {warm} px");
        assert!(cold > 2500, "night and neon read cold: {cold} px");
    }

    #[test]
    fn lighting_shapes_faces_directionally() {
        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        // One lit box: faces toward/away from the moon must differ measurably.
        let scene = MeshScene::new(Node::group(
            "litbox",
            vec![box_at(MaterialRef::Toon("concrete".into()), [1.8, 1.8, 1.8], [0.0, 0.0, 0.0], 0.0, "LitBox")],
        ));
        let materials = material_frame(&blend, None, &[]);
        let Some(image) = render_offscreen(&scene, &materials, 320, 320) else { return };
        save_png(&image, "lit-box.png");
        // Collect brightness samples across the box's pixels: flat shading means visible
        // variance as faces angle differently toward the directional light.
        let mut levels = Vec::new();
        for px in image.data.chunks_exact(4) {
            let v = px[0] as u32 + px[1] as u32 + px[2] as u32;
            if v > 60 {
                levels.push(v);
            }
        }
        assert!(levels.len() > 500, "the box covers pixels: {}", levels.len());
        let max = *levels.iter().max().unwrap_or(&0);
        let min = *levels.iter().min().unwrap_or(&0);
        assert!(max > min + 40, "faces shade differently: min {min}, max {max}");
    }
}
