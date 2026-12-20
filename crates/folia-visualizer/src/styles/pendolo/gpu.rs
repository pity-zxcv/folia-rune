// Pendolo's wgpu renderer: the clockwork mesh pass, the centre dark gradient and the beat-FX
// overlay, ported from pendoloClockworkWebGL.ts. One draw for the whole gear scene — vertices
// carry a part id and the per-part origin/rotation/height tables arrive as storage buffers.
// v1: the flat path only — projection uniforms are written but the depth/occluder passes and the
// cover quad are still ahead (see porting/pendolo-breakdown.md).
use std::sync::atomic::AtomicBool;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::primitive::CorePrimitive as ShaderPrimitive;

use super::meshes::{MAX_PARTS, MESH_STRIDE, MotionSample, fill_transform_tables};

/// One frame's mesh input: the tessellated scene (cached by the caller) plus the motion sample.
pub struct MeshFrame {
    pub data: std::sync::Arc<Vec<f32>>,
    pub parts: std::sync::Arc<Vec<super::meshes::Part>>,
    pub vertex_count: u32,
    pub motion: MotionSample,
    pub resolution: [f32; 2],
    pub dpr: f32,
    /// Wheel centre in CSS px.
    pub hub: [f32; 2],
    /// The drumhead's whole-face transform: shake/tilt translation (CSS px) and the kick
    /// breath's scale about the hub — 0/1 when the effect rests.
    pub shift: [f32; 2],
    pub breath: f32,
    /// Flat identity when no projection is on; see the breakdown for the projected path.
    pub proj: [f32; 9],
    pub proj_on: f32,
    pub lift: [f32; 3],
    pub inv_focal: f32,
    pub heights_scale: f32,
    /// The occluder pass input: each gear's top face fan plus its holes, in the mesh's own
    /// vertex format. Empty unless the projection is on (upstream draws them only then).
    pub face_data: std::sync::Arc<Vec<f32>>,
    pub faces: std::sync::Arc<Vec<super::meshes::OccluderFace>>,
    /// The beat wave: crest radius, band, push, light — all zero without one.
    pub wave_center: [f32; 2],
    pub wave: [f32; 4],
    pub wave_color: [f32; 3],
    pub wave_tint: f32,
}

pub struct GradientFrame {
    pub center: [f32; 2],
    pub radius: f32,
    pub resolution: [f32; 2],
    pub proj_on: f32,
    pub proj_inv: [f32; 9],
    pub bg: [f32; 3],
    pub alpha: f32,
}

/// The album cover on the watch face (upstream drawCover): a textured quad on the dial
/// plane, circular-cropped in the fragment shader. The texture is keyed on the image
/// handle's id and uploaded once per cover.
pub struct CoverFrame {
    pub center: [f32; 2],
    pub radius: f32,
    pub opacity: f32,
    pub flip_u: bool,
    pub resolution: [f32; 2],
    pub proj_on: f32,
    pub hub: [f32; 2],
    pub lift: [f32; 3],
    pub inv_focal: f32,
    pub proj: [f32; 9],
    pub image_key: usize,
    pub width: u32,
    pub height: u32,
    pub pixels: vcore::core::Bytes,
}

/// One frame of lyric quads: triangles in screen CSS px, 11 floats per vertex
/// (pos 2, uv 2, color 4, fill 3), sampling the shared alpha atlas.
pub struct LyricFrame {
    pub vertices: Vec<f32>,
    pub vertex_count: u32,
    /// The atlas pixels, re-uploaded when its revision changes.
    pub atlas: std::sync::Arc<super::lyrics::Atlas>,
    pub resolution: [f32; 2],
    /// The projection block: flat identity when off, exactly as the mesh frame carries it.
    pub proj_on: f32,
    pub layer_height: f32,
    pub hub: [f32; 2],
    pub shift: [f32; 2],
    pub breath: f32,
    pub inv_focal: f32,
    pub lift: [f32; 3],
    pub proj: [f32; 9],
}

pub struct Frame {
    pub gradient: Option<GradientFrame>,
    /// The drumhead's additive glow, between the background gradient and the clockwork.
    pub cover: Option<CoverFrame>,
    pub halo: Option<HaloFrame>,
    pub mesh: Option<MeshFrame>,
    /// The additive overlay: lit ticks, dial rings, jewel flares, spark trails — built
    /// per frame on the CPU; empty/None skips the pass. Drawn over the mesh, under the lyrics.
    pub overlay: Option<OverlayFrame>,
    pub lyrics: Option<LyricFrame>,
}

/// One frame of the overlay: flat triangles in screen CSS px, 9 floats per vertex
/// (pos 2, color 4 premultiplied, uv 2, height 1).
pub struct OverlayFrame {
    pub vertices: Vec<f32>,
    pub vertex_count: u32,
    pub resolution: [f32; 2],
    pub dpr: f32,
    pub hub: [f32; 2],
    pub shift: [f32; 2],
    pub breath: f32,
    pub proj: [f32; 9],
    pub proj_on: f32,
    pub lift: [f32; 3],
    pub inv_focal: f32,
    pub fx_height: f32,
}

/// One frame of the drumhead halo: an additive radial glow band out of the hub.
pub struct HaloFrame {
    pub center: [f32; 2],
    pub radius: f32,
    pub opacity: f32,
    pub resolution: [f32; 2],
    pub color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MeshUniform {
    resolution: [f32; 2],
    dpr: f32,
    depth_bias: f32,
    wave_center: [f32; 2],
    // WGSL aligns vec4 to 16 bytes: explicit padding keeps the byte layout exact.
    // The drumhead shift/breath ride in what would be padding.
    shift: [f32; 2],
    wave: [f32; 4],
    proj_on: f32,
    breath: f32,
    hub: [f32; 2],
    lift: [f32; 3],
    inv_focal: f32,
    wave_color: [f32; 3],
    wave_tint: f32,
    proj: [[f32; 4]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FxUniform {
    resolution: [f32; 2],
    dpr: f32,
    fx_height: f32,
    proj_on: f32,
    breath: f32,
    hub: [f32; 2],
    shift: [f32; 2],
    // WGSL aligns vec3 to 16 bytes: lift starts at offset 48, not 40.
    _pad0: [f32; 2],
    lift: [f32; 3],
    inv_focal: f32,
    proj: [[f32; 4]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HaloUniform {
    center: [f32; 2],
    radius: f32,
    opacity: f32,
    resolution: [f32; 2],
    // WGSL aligns vec3 to 16 bytes: color starts at offset 32, not 24.
    _pad_color: [f32; 2],
    color: [f32; 3],
    _pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GradUniform {
    center: [f32; 2],
    radius: f32,
    gdpr: f32,
    resolution: [f32; 2],
    proj_on: f32,
    _pad: f32,
    bg: [f32; 3],
    alpha: f32,
    proj_inv: [[f32; 4]; 3],
}

/// Row-major [f32; 9] to the shader's three padded vec4 columns.
fn pack_mat3(m: &[f32; 9]) -> [[f32; 4]; 3] {
    // WGSL mat/vec4 array indexed [column][row]; the source matrix is row-major.
    [[m[0], m[3], m[6], 0.0], [m[1], m[4], m[7], 0.0], [m[2], m[5], m[8], 0.0]]
}

pub struct PendoloGpu {
    slots: Vec<SceneSlot>,
    format: wgpu::TextureFormat,
}

struct SceneSlot {
    key: usize,
    owner: std::sync::Weak<AtomicBool>,
    renderer: folia_render::Prepared<Renderer>,
}

impl PendoloGpu {
    fn slot(
        &mut self,
        key: usize,
        owner: std::sync::Weak<AtomicBool>,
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

impl vcore::CorePipeline for PendoloGpu {
    fn new(_device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self { slots: Vec::new(), format }
    }

    fn trim(&mut self) {
        self.slots.retain(|slot| slot.owner.strong_count() > 0);
    }
}

/// The shader primitive handed to iced's widget: one clockwork scene at one moment.
pub struct Primitive {
    pub frame: Frame,
    pub owner: std::sync::Weak<AtomicBool>,
}

impl std::fmt::Debug for Primitive {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Primitive").finish_non_exhaustive()
    }
}

impl ShaderPrimitive for Primitive {
    type Pipeline = PendoloGpu;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &vcore::primitive::Viewport,
    ) {
        let scale = viewport.scale_factor();
        let physical = [bounds.x * scale, bounds.y * scale, bounds.width * scale, bounds.height * scale];
        let key = self.owner.as_ptr() as usize;
        let Some(renderer) = pipeline.slot(key, self.owner.clone(), device, queue) else { return };
        renderer.prepare(device, queue, &self.frame, physical, scale);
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

pub struct Renderer {
    mesh_pipeline: wgpu::RenderPipeline,
    /// Depth-tested variant for the projected path: lines and fills test (LEQUAL) but do not
    /// write, so same-height geometry passes and what a gear top covers is culled.
    mesh_depth_pipeline: wgpu::RenderPipeline,
    /// Occluder variants sharing the mesh shader: holes write the stencil only, the fan then
    /// writes depth outside them. Both write colour — the faces draw nowhere else.
    hole_pipeline: wgpu::RenderPipeline,
    face_pipeline: wgpu::RenderPipeline,
    mesh_occluder_bind: Option<wgpu::BindGroup>,
    mesh_occluder_uniform: wgpu::Buffer,
    face_vertices: Option<wgpu::Buffer>,
    face_capacity: usize,
    uploaded_faces: Option<usize>,
    cover_pipeline: wgpu::RenderPipeline,
    cover_layout: wgpu::BindGroupLayout,
    cover_uniform: wgpu::Buffer,
    cover_bind: Option<wgpu::BindGroup>,
    cover_texture: Option<(usize, wgpu::Texture, wgpu::TextureView)>,
    cover_vertices: Option<wgpu::Buffer>,
    cover_on: bool,
    depth_texture: Option<(wgpu::Texture, wgpu::TextureView, u32, u32)>,
    occluding: bool,
    face_list: Option<std::sync::Arc<Vec<super::meshes::OccluderFace>>>,
    grad_pipeline: wgpu::RenderPipeline,
    mesh_layout: wgpu::BindGroupLayout,
    grad_layout: wgpu::BindGroupLayout,
    mesh_uniform: wgpu::Buffer,
    grad_uniform: wgpu::Buffer,
    origins: wgpu::Buffer,
    rotations: wgpu::Buffer,
    heights: wgpu::Buffer,
    mesh_bind: Option<wgpu::BindGroup>,
    grad_bind: wgpu::BindGroup,
    halo_pipeline: wgpu::RenderPipeline,
    halo_uniform: wgpu::Buffer,
    halo_bind: wgpu::BindGroup,
    halo_on: bool,
    fx_pipeline: wgpu::RenderPipeline,
    fx_uniform: wgpu::Buffer,
    fx_bind: wgpu::BindGroup,
    fx_vertices: Option<wgpu::Buffer>,
    fx_capacity: usize,
    fx_count: u32,
    mesh_vertices: Option<wgpu::Buffer>,
    mesh_capacity: usize,
    mesh_count: u32,
    bounds: [f32; 4],
    uploaded_mesh: Option<usize>,
    lyric_pipeline: wgpu::RenderPipeline,
    lyric_bind: Option<wgpu::BindGroup>,
    lyric_layout: wgpu::BindGroupLayout,
    lyric_uniform: wgpu::Buffer,
    lyric_vertices: Option<wgpu::Buffer>,
    lyric_capacity: usize,
    lyric_count: u32,
    atlas_texture: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    atlas_revision: u64,
    sampler: wgpu::Sampler,
}

impl Renderer {
    pub fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let mesh_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-pendolo-mesh"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/pendolo/mesh.wgsl").into()),
        });
        let grad_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-pendolo-grad"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/pendolo/grad.wgsl").into()),
        });

        let mesh_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-pendolo-mesh-layout"),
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
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let grad_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-pendolo-grad-layout"),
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

        let passthrough_depth = || wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let pipeline_for = |label: &str,
                            module: &wgpu::ShaderModule,
                            layout: &wgpu::BindGroupLayout,
                            buffers: &[wgpu::VertexBufferLayout],
                            depth: Option<wgpu::DepthStencilState>| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            let buffer_refs: Vec<_> = buffers.iter().cloned().map(Some).collect();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &buffer_refs,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: depth.or_else(|| Some(passthrough_depth())),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: premultiplied_alpha(),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let mesh_buffers = [wgpu::VertexBufferLayout {
            array_stride: (MESH_STRIDE * 4) as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 8, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 24, shader_location: 2 },
            ],
        }];
        let mesh_pipeline = pipeline_for("folia-pendolo-mesh-pipe", &mesh_module, &mesh_layout, &mesh_buffers, None);
        // The projected path: geometry tests the occluder depth but never writes it.
        let mesh_depth_pipeline = pipeline_for(
            "folia-pendolo-mesh-depth-pipe",
            &mesh_module,
            &mesh_layout,
            &mesh_buffers,
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
        );
        // Occluder holes: stencil REPLACE marks the hole, no depth test nor write, colour is
        // transparent by construction (upstream: the hole colour is transparent).
        let hole_stencil = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Always,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Replace,
        };
        let hole_pipeline = pipeline_for(
            "folia-pendolo-hole-pipe",
            &mesh_module,
            &mesh_layout,
            &mesh_buffers,
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState { front: hole_stencil, back: hole_stencil, read_mask: 0xff, write_mask: 0xff },
                bias: wgpu::DepthBiasState::default(),
            }),
        );
        // Occluder fans: write depth where the stencil is not this face's own hole mark.
        let fan_stencil = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::NotEqual,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Keep,
        };
        let face_pipeline = pipeline_for(
            "folia-pendolo-face-pipe",
            &mesh_module,
            &mesh_layout,
            &mesh_buffers,
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState { front: fan_stencil, back: fan_stencil, read_mask: 0xff, write_mask: 0xff },
                bias: wgpu::DepthBiasState::default(),
            }),
        );
        let grad_pipeline = pipeline_for("folia-pendolo-grad-pipe", &grad_module, &grad_layout, &[], None);

        let cover_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-pendolo-cover"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/pendolo/cover.wgsl").into()),
        });
        let cover_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-pendolo-cover-layout"),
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
            ],
        });
        let cover_pipeline = {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-pendolo-cover-pipe-layout"),
                bind_group_layouts: &[Some(&cover_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-pendolo-cover-pipe"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &cover_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 8, shader_location: 1 },
                        ],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &cover_module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: premultiplied_alpha(),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let cover_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-pendolo-cover-uniform"),
            size: 96,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let halo_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-pendolo-halo"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/pendolo/halo.wgsl").into()),
        });
        let halo_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-pendolo-halo-layout"),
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
        let halo_pipeline = pipeline_for("folia-pendolo-halo-pipe", &halo_module, &halo_layout, &[], None);
        let halo_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-pendolo-halo-uniform"),
            size: std::mem::size_of::<HaloUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let halo_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-pendolo-halo-bind"),
            layout: &halo_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: halo_uniform.as_entire_binding() }],
        });

        let fx_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-pendolo-fx"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/pendolo/fx.wgsl").into()),
        });
        let fx_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-pendolo-fx-layout"),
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
        let fx_buffers = [wgpu::VertexBufferLayout {
            array_stride: 36,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 8, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 32, shader_location: 3 },
            ],
        }];
        // The overlay is pure additive (upstream gl.ONE/gl.ONE): the glow sums onto the scene.
        let fx_pipeline = {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-pendolo-fx-pipe"),
                bind_group_layouts: &[Some(&fx_layout)],
                immediate_size: 0,
            });
            let buffer_refs: Vec<_> = fx_buffers.iter().cloned().map(Some).collect();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-pendolo-fx-pipe"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &fx_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &buffer_refs,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &fx_module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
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
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let fx_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-pendolo-fx-uniform"),
            size: std::mem::size_of::<FxUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fx_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-pendolo-fx-bind"),
            layout: &fx_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: fx_uniform.as_entire_binding() }],
        });

        let mesh_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-pendolo-mesh-uniform"),
            size: std::mem::size_of::<MeshUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let grad_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-pendolo-grad-uniform"),
            size: std::mem::size_of::<GradUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let storage = |label: &str, size: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let origins = storage("folia-pendolo-origins", (MAX_PARTS * 8) as u64);
        let rotations = storage("folia-pendolo-rotations", (MAX_PARTS * 4) as u64);
        let heights = storage("folia-pendolo-heights", (MAX_PARTS * 4) as u64);

        let grad_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-pendolo-grad-bind"),
            layout: &grad_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: grad_uniform.as_entire_binding() }],
        });

        let lyric_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-pendolo-lyric"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/pendolo/lyric.wgsl").into()),
        });
        let lyric_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-pendolo-lyric-layout"),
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
        let lyric_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-pendolo-lyric-uniform"),
            size: 112,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-pendolo-atlas"),
            size: wgpu::Extent3d {
                width: super::lyrics::ATLAS_SIZE,
                height: super::lyrics::ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-pendolo-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let lyric_pipeline = {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-pendolo-lyric-pipe-layout"),
                bind_group_layouts: &[Some(&lyric_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-pendolo-lyric-pipe"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &lyric_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 48,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 0,
                                shader_location: 0,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 8,
                                shader_location: 1,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 16,
                                shader_location: 2,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 32,
                                shader_location: 3,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32,
                                offset: 44,
                                shader_location: 4,
                            },
                        ],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &lyric_module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: premultiplied_alpha(),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let mesh_occluder_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-pendolo-mesh-occluder-uniform"),
            size: std::mem::size_of::<MeshUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Renderer {
            mesh_pipeline,
            cover_pipeline,
            cover_layout,
            cover_uniform,
            cover_bind: None,
            cover_texture: None,
            cover_vertices: None,
            cover_on: false,
            mesh_depth_pipeline,
            hole_pipeline,
            face_pipeline,
            mesh_occluder_bind: None,
            mesh_occluder_uniform,
            face_vertices: None,
            face_capacity: 0,
            uploaded_faces: None,
            depth_texture: None,
            occluding: false,
            face_list: None,
            grad_pipeline,
            mesh_layout,
            grad_layout,
            mesh_uniform,
            grad_uniform,
            origins,
            rotations,
            heights,
            mesh_bind: None,
            grad_bind,
            halo_pipeline,
            halo_uniform,
            halo_bind,
            halo_on: false,
            fx_pipeline,
            fx_uniform,
            fx_bind,
            fx_vertices: None,
            fx_capacity: 0,
            fx_count: 0,
            mesh_vertices: None,
            mesh_capacity: 0,
            mesh_count: 0,
            bounds: [0.0; 4],
            uploaded_mesh: None,
            lyric_pipeline,
            lyric_bind: None,
            lyric_layout,
            lyric_uniform,
            lyric_vertices: None,
            lyric_capacity: 0,
            lyric_count: 0,
            atlas_texture,
            atlas_view,
            atlas_revision: 0,
            sampler,
        }
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
        physical: [f32; 4],
        scale: f32,
    ) {
        self.bounds = physical;
        // The depth-stencil buffer covers everything this pass can touch: the scissor's far
        // corner. wgpu intersects attachment extents into the render area, so undersizing it
        // would clip colour too — allocate to the bottom-right of the widget's physical bounds.
        let depth_w = (physical[0] + physical[2]).ceil().max(1.0) as u32;
        let depth_h = (physical[1] + physical[3]).ceil().max(1.0) as u32;
        let remake = match &self.depth_texture {
            Some((_, _, w, h)) => *w != depth_w || *h != depth_h,
            None => true,
        };
        if remake {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("folia-pendolo-depth"),
                size: wgpu::Extent3d { width: depth_w, height: depth_h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            self.depth_texture = Some((texture, view, depth_w, depth_h));
        }
        if let Some(gradient) = &frame.gradient {
            let uniform = GradUniform {
                center: gradient.center,
                radius: gradient.radius,
                gdpr: scale,
                resolution: gradient.resolution,
                proj_on: gradient.proj_on,
                _pad: 0.0,
                bg: gradient.bg,
                alpha: gradient.alpha,
                proj_inv: pack_mat3(&gradient.proj_inv),
            };
            queue.write_buffer(&self.grad_uniform, 0, bytemuck::bytes_of(&uniform));
        }
        if let Some(halo) = &frame.halo {
            let uniform = HaloUniform {
                center: halo.center,
                radius: halo.radius,
                opacity: halo.opacity,
                resolution: halo.resolution,
                _pad_color: [0.0; 2],
                color: halo.color,
                _pad: 0.0,
            };
            queue.write_buffer(&self.halo_uniform, 0, bytemuck::bytes_of(&uniform));
            self.halo_on = halo.opacity > 0.0 && halo.radius > 0.0;
        } else {
            self.halo_on = false;
        }
        if let Some(overlay) = &frame.overlay {
            if overlay.vertex_count > 0 {
                let uniform = FxUniform {
                    resolution: overlay.resolution,
                    dpr: overlay.dpr,
                    fx_height: overlay.fx_height,
                    proj_on: overlay.proj_on,
                    breath: overlay.breath,
                    hub: overlay.hub,
                    shift: overlay.shift,
                    _pad0: [0.0; 2],
                    lift: overlay.lift,
                    inv_focal: overlay.inv_focal,
                    proj: pack_mat3(&overlay.proj),
                };
                queue.write_buffer(&self.fx_uniform, 0, bytemuck::bytes_of(&uniform));
                let needed = overlay.vertices.len() * 4;
                if self.fx_capacity < needed {
                    self.fx_vertices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("folia-pendolo-fx-vertices"),
                        size: needed as u64,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }));
                    self.fx_capacity = needed;
                }
                if let Some(buffer) = &self.fx_vertices {
                    queue.write_buffer(buffer, 0, bytemuck::cast_slice(&overlay.vertices));
                }
                self.fx_count = overlay.vertex_count;
            } else {
                self.fx_count = 0;
            }
        } else {
            self.fx_count = 0;
        }
        // The cover quad: texture keyed on the image id (upstream keys on the image), the
        // quad re-uploaded when the layout key changes — centre/radius/flip are its key.
        if let Some(cover) = &frame.cover {
            let retain = match &self.cover_texture {
                Some((key, _, _)) => *key != cover.image_key,
                None => true,
            };
            if retain {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("folia-pendolo-cover-tex"),
                    size: wgpu::Extent3d { width: cover.width, height: cover.height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                queue.write_texture(
                    texture.as_image_copy(),
                    &cover.pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(cover.width * 4),
                        rows_per_image: Some(cover.height),
                    },
                    wgpu::Extent3d { width: cover.width, height: cover.height, depth_or_array_layers: 1 },
                );
                let view = texture.create_view(&Default::default());
                self.cover_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("folia-pendolo-cover-bind"),
                    layout: &self.cover_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: self.cover_uniform.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                }));
                self.cover_texture = Some((cover.image_key, texture, view));
            }
            let (u0, u1) = if cover.flip_u { (1.0f32, 0.0f32) } else { (0.0, 1.0) };
            let [cx, cy] = cover.center;
            let r = cover.radius;
            #[rustfmt::skip]
            let quad: [f32; 16] = [
                cx - r, cy - r, u0, 0.0,
                cx + r, cy - r, u1, 0.0,
                cx - r, cy + r, u0, 1.0,
                cx + r, cy + r, u1, 1.0,
            ];
            if self.cover_vertices.is_none() {
                self.cover_vertices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("folia-pendolo-cover-vertices"),
                    size: 64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            if let Some(buffer) = &self.cover_vertices {
                queue.write_buffer(buffer, 0, bytemuck::cast_slice(&quad));
            }
            let packed = pack_mat3(&cover.proj);
            #[rustfmt::skip]
            let uniform_data: Vec<f32> = vec![
                cover.resolution[0], cover.resolution[1],
                1.0, cover.proj_on,
                cover.opacity, 0.0,
                cover.hub[0], cover.hub[1],
                cover.lift[0], cover.lift[1], cover.lift[2], cover.inv_focal,
                packed[0][0], packed[0][1], packed[0][2], packed[0][3],
                packed[1][0], packed[1][1], packed[1][2], packed[1][3],
                packed[2][0], packed[2][1], packed[2][2], packed[2][3],
            ];
            queue.write_buffer(&self.cover_uniform, 0, bytemuck::cast_slice(&uniform_data));
            self.cover_on = true;
        } else {
            self.cover_on = false;
        }
        let Some(mesh) = &frame.mesh else { return };
        if mesh.vertex_count == 0 || mesh.parts.len() > MAX_PARTS {
            self.mesh_count = 0;
            return;
        }

        // The tessellated scene is static per layout+palette: upload it once per Arc identity.
        let key = std::sync::Arc::as_ptr(&mesh.data) as usize;
        if self.uploaded_mesh != Some(key) {
            let needed = mesh.data.len() * 4;
            if self.mesh_capacity < needed {
                self.mesh_vertices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("folia-pendolo-mesh-vertices"),
                    size: needed as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
                self.mesh_capacity = needed;
            }
            if let Some(buffer) = &self.mesh_vertices {
                queue.write_buffer(buffer, 0, bytemuck::cast_slice(&mesh.data));
            }
            self.uploaded_mesh = Some(key);
        }

        // Per-frame transform tables from the motion sample.
        let mut origins = vec![0.0f32; mesh.parts.len() * 2];
        let mut rotations = vec![0.0f32; mesh.parts.len()];
        fill_transform_tables(&mesh.parts, &mesh.motion, &mut origins, &mut rotations);
        let heights: Vec<f32> = mesh.parts.iter().map(|part| part.height * mesh.heights_scale).collect();
        // vec2 arrays in storage buffers stride 8 bytes, matching the flat f32 pairs here.
        queue.write_buffer(&self.origins, 0, bytemuck::cast_slice(&origins));
        queue.write_buffer(&self.rotations, 0, bytemuck::cast_slice(&rotations));
        queue.write_buffer(&self.heights, 0, bytemuck::cast_slice(&heights));

        let uniform = MeshUniform {
            resolution: mesh.resolution,
            dpr: mesh.dpr,
            depth_bias: 0.0,
            wave_center: mesh.wave_center,
            shift: mesh.shift,
            wave: mesh.wave,
            proj_on: mesh.proj_on,
            breath: mesh.breath,
            hub: mesh.hub,
            lift: mesh.lift,
            inv_focal: mesh.inv_focal,
            wave_color: mesh.wave_color,
            wave_tint: mesh.wave_tint,
            proj: pack_mat3(&mesh.proj),
        };
        queue.write_buffer(&self.mesh_uniform, 0, bytemuck::bytes_of(&uniform));

        self.mesh_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-pendolo-mesh-bind"),
            layout: &self.mesh_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.mesh_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: self.origins.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: self.rotations.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: self.heights.as_entire_binding() },
            ],
        }));
        self.mesh_count = mesh.vertex_count;

        // The occluder pass, upstream drawOccluders: only when projecting with layered heights
        // and the tessellation carries faces. The depth bias pushes each face a shade deeper
        // than its layer so coplanar lines still pass: max(0.02, 0.0025 * heightScale).
        self.occluding = mesh.proj_on > 0.5 && mesh.heights_scale > 0.0 && !mesh.faces.is_empty() && !mesh.face_data.is_empty();
        if self.occluding {
            let key = std::sync::Arc::as_ptr(&mesh.face_data) as usize;
            if self.uploaded_faces != Some(key) {
                let needed = mesh.face_data.len() * 4;
                if self.face_capacity < needed {
                    self.face_vertices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("folia-pendolo-face-vertices"),
                        size: needed as u64,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }));
                    self.face_capacity = needed;
                }
                if let Some(buffer) = &self.face_vertices {
                    queue.write_buffer(buffer, 0, bytemuck::cast_slice(&mesh.face_data));
                }
                self.uploaded_faces = Some(key);
            }
            let occluder_uniform = MeshUniform {
                resolution: mesh.resolution,
                dpr: mesh.dpr,
                depth_bias: (0.0025 * mesh.heights_scale).max(0.02),
                wave_center: mesh.wave_center,
                shift: mesh.shift,
                wave: mesh.wave,
                proj_on: mesh.proj_on,
                breath: mesh.breath,
                hub: mesh.hub,
                lift: mesh.lift,
                inv_focal: mesh.inv_focal,
                wave_color: mesh.wave_color,
                wave_tint: mesh.wave_tint,
                proj: pack_mat3(&mesh.proj),
            };
            queue.write_buffer(&self.mesh_occluder_uniform, 0, bytemuck::bytes_of(&occluder_uniform));
            self.mesh_occluder_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("folia-pendolo-mesh-occluder-bind"),
                layout: &self.mesh_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.mesh_occluder_uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: self.origins.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: self.rotations.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: self.heights.as_entire_binding() },
                ],
            }));
            self.face_list = Some(std::sync::Arc::clone(&mesh.faces));
        } else {
            self.face_list = None;
        }
        self.prepare_lyrics(device, queue, frame);
    }

    fn prepare_lyrics(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame) {
        let Some(lyrics) = &frame.lyrics else {
            self.lyric_count = 0;
            return;
        };
        if lyrics.vertex_count == 0 {
            self.lyric_count = 0;
            return;
        }
        if lyrics.atlas.revision != self.atlas_revision {
            queue.write_texture(
                self.atlas_texture.as_image_copy(),
                &lyrics.atlas.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(super::lyrics::ATLAS_SIZE),
                    rows_per_image: Some(super::lyrics::ATLAS_SIZE),
                },
                wgpu::Extent3d {
                    width: super::lyrics::ATLAS_SIZE,
                    height: super::lyrics::ATLAS_SIZE,
                    depth_or_array_layers: 1,
                },
            );
            self.atlas_revision = lyrics.atlas.revision;
        }
        let needed = lyrics.vertices.len() * 4;
        if self.lyric_capacity < needed {
            self.lyric_vertices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("folia-pendolo-lyric-vertices"),
                size: needed as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.lyric_capacity = needed;
        }
        if let Some(buffer) = &self.lyric_vertices {
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&lyrics.vertices));
        }
        // The WGSL Frame layout: vec2/vec3 alignments honoured explicitly (112 bytes total).
        let packed = pack_mat3(&lyrics.proj);
        let uniform_data: Vec<f32> = vec![
            lyrics.resolution[0],
            lyrics.resolution[1],
            lyrics.proj_on,
            lyrics.layer_height,
            0.0,
            lyrics.hub[0],
            lyrics.hub[1],
            lyrics.shift[0],
            lyrics.shift[1],
            lyrics.breath,
            lyrics.inv_focal,
            lyrics.lift[0],
            lyrics.lift[1],
            lyrics.lift[2],
            0.0,
            packed[0][0], packed[0][1], packed[0][2], packed[0][3],
            packed[1][0], packed[1][1], packed[1][2], packed[1][3],
            packed[2][0], packed[2][1], packed[2][2], packed[2][3],
        ];
        queue.write_buffer(&self.lyric_uniform, 0, bytemuck::cast_slice(&uniform_data));
        if self.lyric_bind.is_none() {
            self.lyric_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("folia-pendolo-lyric-bind"),
                layout: &self.lyric_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.lyric_uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.atlas_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            }));
        }
        self.lyric_count = lyrics.vertex_count;
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, clip: [u32; 4]) {
        let depth_attachment = self.depth_texture.as_ref().map(|(_, view, _, _)| {
            wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
            }
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("folia-pendolo-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            depth_stencil_attachment: depth_attachment,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
        pass.set_viewport(self.bounds[0], self.bounds[1], self.bounds[2].max(1.0), self.bounds[3].max(1.0), 0.0, 1.0);
        pass.set_pipeline(&self.grad_pipeline);
        pass.set_bind_group(0, &self.grad_bind, &[]);
        pass.draw(0..4, 0..1);
        if self.halo_on {
            pass.set_pipeline(&self.halo_pipeline);
            pass.set_bind_group(0, &self.halo_bind, &[]);
            pass.draw(0..4, 0..1);
        }
        if self.cover_on {
            if let (Some(vertices), Some(bind)) = (&self.cover_vertices, &self.cover_bind) {
                pass.set_pipeline(&self.cover_pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw(0..4, 0..1);
            }
        }
        if self.mesh_count > 0 {
            if let (Some(vertices), Some(bind)) = (&self.mesh_vertices, &self.mesh_bind) {
                // Upstream drawOccluders: each gear's top face writes depth (holes punched
                // through the stencil first) so the lines under a nearer gear are culled.
                // The faces themselves draw their colour here — they are in no other buffer.
                let occluded = self.occluding
                    && self.face_vertices.is_some()
                    && self.mesh_occluder_bind.is_some()
                    && self.face_list.is_some();
                if occluded {
                    let face_vertices = self.face_vertices.as_ref().expect("checked");
                    let occluder_bind = self.mesh_occluder_bind.as_ref().expect("checked");
                    let faces = self.face_list.as_ref().expect("checked");
                    pass.set_vertex_buffer(0, face_vertices.slice(..));
                    pass.set_bind_group(0, occluder_bind, &[]);
                    for (index, face) in faces.iter().enumerate() {
                        // Upstream's ref cycles 1..=255 across the face list.
                        let reference = ((index % 255) + 1) as u32;
                        pass.set_stencil_reference(reference);
                        if face.hole_count > 0 {
                            pass.set_pipeline(&self.hole_pipeline);
                            pass.draw(face.hole_start as u32..(face.hole_start + face.hole_count) as u32, 0..1);
                        }
                        pass.set_pipeline(&self.face_pipeline);
                        pass.draw(face.fan_start as u32..(face.fan_start + face.fan_count) as u32, 0..1);
                    }
                }
                pass.set_pipeline(if occluded { &self.mesh_depth_pipeline } else { &self.mesh_pipeline });
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw(0..self.mesh_count, 0..1);
            }
        }
        if self.fx_count > 0 {
            if let Some(vertices) = &self.fx_vertices {
                pass.set_pipeline(&self.fx_pipeline);
                pass.set_bind_group(0, &self.fx_bind, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw(0..self.fx_count, 0..1);
            }
        }
        if self.lyric_count > 0 {
            if let (Some(vertices), Some(bind)) = (&self.lyric_vertices, &self.lyric_bind) {
                pass.set_pipeline(&self.lyric_pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw(0..self.lyric_count, 0..1);
            }
        }
    }
}


#[cfg(test)]
mod shader_tests {
    #[test]
    fn pendolo_shaders_validate() {
        for (name, source) in [
            ("mesh", include_str!("../../../shaders/pendolo/mesh.wgsl")),
            ("grad", include_str!("../../../shaders/pendolo/grad.wgsl")),
            ("halo", include_str!("../../../shaders/pendolo/halo.wgsl")),
            ("fx", include_str!("../../../shaders/pendolo/fx.wgsl")),
        ] {
            let module = naga::front::wgsl::parse_str(source);
            assert!(module.is_ok(), "{name} parse: {:?}", module.err());
            let module = module.unwrap();
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            );
            let info = validator.validate(&module);
            assert!(info.is_ok(), "{name} validate: {:?}", info.err());
        }
    }
}
