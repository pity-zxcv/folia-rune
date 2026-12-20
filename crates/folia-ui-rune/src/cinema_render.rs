//! The cinema's GPU renderer: meshes, pipelines and the post chain on wgpu, mirroring
//! what `cinemaScene.ts` + `cinemaPost.ts` do on three.js/WebGL. Structured as a
//! device-keyed unit so a host (a rune `VisualProducer` or a headless test) can drive it
//! with nothing more than a device, queue and encoder.
//!
//! Layout contract with the WGSL (cinema_shaders.rs / cinema_post.rs):
//! - room: vertex = position(0) normal(1) uv(2) mat_shade(3), instance rows at 4..8
//! - dust: seed(0) + corner(1); glow: position(0) color(1) size_kind(2) + corner(3)
//! - uniforms are single struct buffers per pipeline, packed exactly as the WGSL structs

use rune::wgpu;

use crate::cinema_mesh::Geometry;

/// Mesh vertex for the room pipeline: position/normal/uv/mat+shade interleaved.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RoomVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub mat_shade: [f32; 2],
}

impl RoomVertex {
    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 4] = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 32, shader_location: 3 },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<RoomVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRS,
        }
    }

    /// Instance rows: one mat4 as four vec4 columns at locations 4-7.
    pub fn instance_layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 4] = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 4 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 5 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 6 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 7 },
        ];
        wgpu::VertexBufferLayout {
            array_stride: 64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &ATTRS,
        }
    }
}

/// Unpack a [`Geometry`] into interleaved room vertices.
pub fn room_vertices(geometry: &Geometry) -> Vec<RoomVertex> {
    let count = geometry.positions.len() / 3;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(RoomVertex {
            position: [geometry.positions[i * 3], geometry.positions[i * 3 + 1], geometry.positions[i * 3 + 2]],
            normal: [geometry.normals[i * 3], geometry.normals[i * 3 + 1], geometry.normals[i * 3 + 2]],
            uv: [geometry.uvs[i * 2], geometry.uvs[i * 2 + 1]],
            mat_shade: [geometry.mat_shade[i * 2], geometry.mat_shade[i * 2 + 1]],
        });
    }
    out
}

/// Uniform packing: the room frame struct, field-for-field as ROOM_WGSL declares it.
/// vec4-aligned throughout; the matrix goes last.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RoomFrameUniforms {
    pub screen_l: [f32; 4],
    pub screen_c: [f32; 4],
    pub screen_r: [f32; 4],
    pub ambient: [f32; 4],
    pub haze: [f32; 4],
    pub cove: [f32; 4],
    pub eye: [f32; 4],
    /// house, sconce, foot, day.
    pub params0: [f32; 4],
    /// box_lamp, time, exposure, _pad.
    pub params1: [f32; 4],
    pub view_proj: [[f32; 4]; 4],
}

impl RoomFrameUniforms {
    /// Pack the state machine's uniforms (f64, rgb triples) into the shader layout.
    pub fn pack(
        uniforms: &crate::cinema_scene::CinemaUniforms,
        eye: [f64; 3],
        exposure: f64,
        view_proj: &crate::cinema_primitives::Mat4,
    ) -> Self {
        let v3 = |v: [f64; 3]| [v[0] as f32, v[1] as f32, v[2] as f32, 0.0];
        // three.js matrices are column-major; wgpu mat4x4f is column-major too — direct copy.
        let mut m = [[0.0f32; 4]; 4];
        for c in 0..4 {
            for r in 0..4 {
                m[c][r] = view_proj[c * 4 + r] as f32;
            }
        }
        RoomFrameUniforms {
            screen_l: v3(uniforms.screen_l),
            screen_c: v3(uniforms.screen_c),
            screen_r: v3(uniforms.screen_r),
            ambient: v3(uniforms.ambient),
            haze: v3(uniforms.haze),
            cove: v3(uniforms.cove),
            eye: [eye[0] as f32, eye[1] as f32, eye[2] as f32, 0.0],
            params0: [uniforms.house as f32, uniforms.sconce as f32, uniforms.foot as f32, uniforms.day as f32],
            params1: [uniforms.box_lamp as f32, uniforms.time as f32, exposure as f32, 0.0],
            view_proj: m,
        }
    }
}

/// A compiled pipeline pair (render pipeline + bind group layout) built from one WGSL source.
pub struct Pipe {
    pub pipeline: wgpu::RenderPipeline,
    pub layout: wgpu::BindGroupLayout,
}

/// Build the room pipeline against a target format. Depth is enabled (the hall is a real
/// 3D scene); blending off — the hall is opaque except where materials write alpha.
pub fn room_pipe(device: &wgpu::Device, format: wgpu::TextureFormat, sample_count: u32) -> Pipe {
    let source = crate::cinema_shaders::room_shader();
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("cinema-room"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("cinema-room-bgl"),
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
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("cinema-room-pl"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("cinema-room"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("room_vs"),
            compilation_options: Default::default(),
            buffers: &[Some(RoomVertex::layout()), Some(RoomVertex::instance_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("room_fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    });
    Pipe { pipeline, layout }
}

/// Uploaded mesh buffers for one geometry.
pub struct MeshBuffers {
    pub vertex: wgpu::Buffer,
    pub index: wgpu::Buffer,
    pub index_count: u32,
}

pub fn upload_mesh(device: &wgpu::Device, geometry: &Geometry) -> MeshBuffers {
    use wgpu::util::DeviceExt;
    let vertices = room_vertices(geometry);
    let vertex = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("cinema-mesh-v"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    // Seat and audience geometry are upstream non-indexed triangle soups. The
    // wgpu draw path is indexed, so upload the implicit identity triangle order.
    let sequential_indices;
    let indices = if geometry.indices.is_empty() {
        sequential_indices = (0..geometry.vertex_count() as u32).collect::<Vec<_>>();
        &sequential_indices
    } else {
        &geometry.indices
    };
    let index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("cinema-mesh-i"),
        contents: bytemuck::cast_slice(indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    MeshBuffers { vertex, index, index_count: indices.len() as u32 }
}

/// A glow vertex: position/color/size_kind interleaved, corner in the instance stream.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlowVertex {
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub size_kind: [f32; 2],
}

/// Unpack the glow points into vertices.
pub fn glow_vertices(points: &[crate::cinema_mesh::GlowPoint]) -> Vec<GlowVertex> {
    points
        .iter()
        .map(|p| GlowVertex {
            position: [p.position[0] as f32, p.position[1] as f32, p.position[2] as f32],
            color: [p.color[0] as f32, p.color[1] as f32, p.color[2] as f32],
            size_kind: [p.size as f32, p.kind as f32],
        })
        .collect()
}

/// Quad corners for the instanced billboards (two triangles, clockwise).
pub const QUAD_CORNERS: [[f32; 2]; 6] = [
    [-1.0, -1.0], [1.0, -1.0], [1.0, 1.0],
    [-1.0, -1.0], [1.0, 1.0], [-1.0, 1.0],
];


// ---------------------------------------------------------------------------
// The remaining pipelines. All are simple variations on room_pipe; a generic builder
// keeps them honest. Blend states matter: beam/dust/glow are additive, the screen
// writes a premultiplied coverage hole.
// ---------------------------------------------------------------------------

fn pipe(
    device: &wgpu::Device,
    label: &str,
    source: String,
    vs: &str,
    fs: &str,
    vertex_buffers: &[wgpu::VertexBufferLayout<'static>],
    instance_buffers: &[wgpu::VertexBufferLayout<'static>],
    textures: &[(u32, wgpu::TextureSampleType, wgpu::TextureViewDimension)],
    sampler_binding: Option<u32>,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    depth: Option<wgpu::DepthStencilState>,
    sample_count: u32,
) -> Pipe {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }];
    for (binding, sample, dimension) in textures {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: *binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: *sample,
                view_dimension: *dimension,
                multisampled: false,
            },
            count: None,
        });
    }
    if let Some(binding) = sampler_binding {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
    }
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let buffers: Vec<Option<wgpu::VertexBufferLayout>> = vertex_buffers
        .iter()
        .chain(instance_buffers.iter())
        .map(|l| Some(l.clone()))
        .collect();
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some(vs),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: depth,
        multisample: wgpu::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    });
    Pipe { pipeline, layout }
}

// ---------------------------------------------------------------------------
// The renderer: device-keyed pipelines, meshes and targets, and one frame of the post
// chain. The host supplies cover/leader textures and the lyric-surface light samples;
// everything GPU-side lives here.
// ---------------------------------------------------------------------------

/// Additive blending for the beam/dust/glow passes (the original uses THREE.AdditiveBlending).
pub const ADDITIVE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    // THREE's custom additive mode leaves the destination alpha untouched:
    // src alpha Zero, dst alpha One.
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Premultiplied-alpha coverage blending for the composite onto the host target.
pub const PREMULTIPLIED: wgpu::BlendState = wgpu::BlendState {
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
};

/// Render-target set sized to the frame, mirroring cinemaPost's target table.
pub struct PostTargets {
    pub main_msaa: wgpu::TextureView,
    pub main_resolve: wgpu::TextureView,
    /// View depth of the hall in the R channel of an Rgba16Float target — the wgpu adaptation
    /// of the unsampleable MSAA depth. R32Float would be exact but is not filterable in wgpu;
    /// the beam and CoC sampling share one filtering sampler, so half-float it is (the post
    /// chain's other targets are half-float already).
    pub depth: wgpu::TextureView,
    pub depth_stencil: wgpu::TextureView,
    /// Single-sample depth attachment for the depth prepass (the MSAA one belongs to the hall pass).
    pub depth_prepass_stencil: wgpu::TextureView,
    pub half: [wgpu::TextureView; 2],
    pub quarter: [wgpu::TextureView; 2],
    pub bloom: [wgpu::TextureView; 2],
    pub air: wgpu::TextureView,
    pub size: [u32; 2],
}

fn target(device: &wgpu::Device, label: &str, size: [u32; 2], format: wgpu::TextureFormat, samples: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    (texture, view)
}

impl PostTargets {
    pub fn create(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let half_size = [(size[0] / 2).max(1), (size[1] / 2).max(1)];
        let quarter_size = [(half_size[0] / 2).max(1), (half_size[1] / 2).max(1)];
        let rgba8 = wgpu::TextureFormat::Rgba8Unorm;
        let f16 = wgpu::TextureFormat::Rgba16Float;
        let (_t, main_msaa) = target(device, "main-msaa", size, rgba8, 4);
        let (_t2, main_resolve) = target(device, "main-resolve", size, rgba8, 1);
        let (_t3, depth) = target(device, "hall-depth", size, f16, 1);
        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth-stencil"),
            size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 4,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_stencil = depth_texture.create_view(&Default::default());
        let prepass_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth-prepass-stencil"),
            size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_prepass_stencil = prepass_texture.create_view(&Default::default());
        let half = [
            target(device, "half-a", half_size, f16, 1).1,
            target(device, "half-b", half_size, f16, 1).1,
        ];
        let quarter = [
            target(device, "quarter-a", quarter_size, f16, 1).1,
            target(device, "quarter-b", quarter_size, f16, 1).1,
        ];
        let bloom = [
            target(device, "bloom-a", quarter_size, f16, 1).1,
            target(device, "bloom-b", quarter_size, f16, 1).1,
        ];
        let (_t4, air) = target(device, "air", half_size, f16, 1);
        PostTargets { main_msaa, main_resolve, depth, depth_stencil, depth_prepass_stencil, half, quarter, bloom, air, size }
    }
}

// ---------------------------------------------------------------------------
// Frame execution: the hall into the MSAA target (plus the depth prepass), the beam
// volume, the down/blur chain and the composite — the POST_FRAME_STEPS order.
// ---------------------------------------------------------------------------

use crate::cinema_mesh;
use crate::cinema_primitives::{Mat4, mat4_invert, mat4_multiply};

/// Everything the renderer draws, uploaded once per device.
pub struct CinemaGpu {
    pub room_pipe: Pipe,
    pub depth_pipe: Pipe,
    pub screen_pipe: Pipe,
    pub beam_pipe: Pipe,
    pub dust_pipe: Pipe,
    pub glow_pipe: Pipe,
    pub down_pipe: Pipe,
    pub blur_pipe: Pipe,
    pub composite_pipe: Pipe,
    pub room_mesh: MeshBuffers,
    pub room_uniform: wgpu::Buffer,
    pub identity_instances: wgpu::Buffer,
    pub seat_mesh: MeshBuffers,
    pub seat_instances: wgpu::Buffer,
    pub seat_instance_count: u32,
    pub audience_mesh: MeshBuffers,
    pub audience_instances: wgpu::Buffer,
    pub audience_instance_count: u32,
    pub sampler: wgpu::Sampler,
    /// Screen quad (plane in the screen's xy at z 0.02, uv covering the margin-extended plane).
    pub screen_quad: wgpu::Buffer,
    /// Beam fullscreen triangle.
    pub beam_triangle: wgpu::Buffer,
    /// Corner quad shared by dust and glow.
    pub corner_quad: wgpu::Buffer,
    pub dust_seeds: wgpu::Buffer,
    pub glow_vertices: wgpu::Buffer,
    pub glow_count: u32,
    pub noise_texture: wgpu::Texture,
    /// Side curtains: CPU geometry re-hung on pose change, positions/shades re-uploaded.
    pub curtains: crate::cinema_mesh::SideCurtains,
    pub curtain_vertex: wgpu::Buffer,
    pub curtain_index: wgpu::Buffer,
    pub curtain_index_count: u32,
    pub targets: Option<PostTargets>,
}

fn corner_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 1] = [
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 1 },
    ];
    wgpu::VertexBufferLayout {
        array_stride: 8,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

impl CinemaGpu {
    /// Build pipelines and upload the static meshes on this device.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        use wgpu::util::DeviceExt;
        let room_pipe = room_pipe(device, wgpu::TextureFormat::Rgba8Unorm, 4);
        let depth_pipe = Self::depth_pipe(device);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cinema-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        // The screen: coverage-hole quad, alpha blend, MSAA with the hall.
        let screen_pipe = pipe(
            device, "cinema-screen", crate::cinema_shaders::screen_shader(), "screen_vs", "screen_fs",
            &[wgpu::VertexBufferLayout {
                array_stride: 20,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 12, shader_location: 1 },
                ],
            }],
            &[],
            &[],
            None,
            wgpu::TextureFormat::Rgba8Unorm,
            Some(PREMULTIPLIED),
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            4,
        );

        // The beam volume: fullscreen additive pass at half size.
        let beam_pipe = pipe(
            device, "cinema-beam", crate::cinema_shaders::beam_shader(), "beam_vs", "beam_fs",
            &[wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 }],
            }],
            &[],
            &[
                (1, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
                (2, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
                (3, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D3),
                (4, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
            ],
            Some(5),
            wgpu::TextureFormat::Rgba16Float,
            Some(ADDITIVE),
            None,
            1,
        );

        // Dust: seeds instanced over the shared corner quad, additive.
        let dust_pipe = pipe(
            device, "cinema-dust", crate::cinema_shaders::dust_shader(), "dust_vs", "dust_fs",
            &[wgpu::VertexBufferLayout {
                array_stride: 16,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 }],
            }],
            &[wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 1 }],
            }],
            &[],
            None,
            wgpu::TextureFormat::Rgba8Unorm,
            Some(ADDITIVE),
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            4,
        );

        // Glow: points instanced over the corner quad, additive.
        let glow_pipe = pipe(
            device, "cinema-glow", crate::cinema_shaders::glow_shader(), "glow_vs", "glow_fs",
            &[wgpu::VertexBufferLayout {
                array_stride: 32,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                ],
            }],
            &[wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 3 }],
            }],
            &[],
            None,
            wgpu::TextureFormat::Rgba8Unorm,
            Some(ADDITIVE),
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            4,
        );

        // Post passes: fullscreen triangle from vertex_index — no vertex buffers at all.
        let post_vertex: &[wgpu::VertexBufferLayout<'static>] = &[];
        let down_pipe = pipe(
            device, "cinema-down", crate::cinema_post::down_shader(), "quad_vs", "down_fs",
            post_vertex, &[],
            &[
                (1, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
                (2, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
            ],
            Some(3),
            wgpu::TextureFormat::Rgba16Float,
            None,
            None,
            1,
        );
        let blur_pipe = pipe(
            device, "cinema-blur", crate::cinema_post::blur_shader(), "quad_vs", "blur_fs",
            post_vertex, &[],
            &[(1, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2)],
            Some(2),
            wgpu::TextureFormat::Rgba16Float,
            None,
            None,
            1,
        );
        let composite_pipe = pipe(
            device, "cinema-composite", crate::cinema_post::composite_shader(), "quad_vs", "composite_fs",
            post_vertex, &[],
            &[
                (1, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
                (2, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
                (3, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
                (4, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
                (5, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
                (6, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2),
            ],
            Some(7),
            format,
            Some(PREMULTIPLIED),
            None,
            1,
        );

        let room_mesh = upload_mesh(device, &cinema_mesh::build_room_geometry());
        let seat_mesh = upload_mesh(device, &cinema_mesh::build_seat_geometry());
        let audience_mesh = upload_mesh(device, &cinema_mesh::build_audience_geometry());
        let seat_mats = cinema_mesh::build_seat_matrices();
        let seat_flat: Vec<f32> = seat_mats.iter().flat_map(|m| m.iter().map(|v| *v as f32)).collect();
        let seat_instances = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("seat-instances"),
            contents: bytemuck::cast_slice(&seat_flat),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let audience_mats = cinema_mesh::build_audience_matrices();
        let audience_flat: Vec<f32> = audience_mats.iter().flat_map(|m| m.iter().map(|v| *v as f32)).collect();
        let audience_instances = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("audience-instances"),
            contents: bytemuck::cast_slice(&audience_flat),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let room_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("room-uniform"),
            size: std::mem::size_of::<RoomFrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Non-instanced draws use one identity instance (the port is always-instanced).
        let identity = crate::cinema_primitives::mat4_identity();
        let instances: Vec<f32> = identity.iter().map(|v| *v as f32).collect();
        let identity_instances = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("identity-instance"),
            contents: bytemuck::cast_slice(&instances),
            usage: wgpu::BufferUsages::VERTEX,
        });
        // The screen quad: the margin-extended plane at z 0.02, uv 0..1 over the whole plane.
        let sw = crate::cinema::SCREEN_WIDTH as f32 + 0.64;
        let sh = crate::cinema::SCREEN_HEIGHT as f32 + 0.64;
        let cy = crate::cinema::SCREEN_CENTER_Y as f32;
        let quad = [
            [-sw / 2.0, cy - sh / 2.0, 0.02, 0.0, 0.0],
            [sw / 2.0, cy - sh / 2.0, 0.02, 1.0, 0.0],
            [sw / 2.0, cy + sh / 2.0, 0.02, 1.0, 1.0],
            [-sw / 2.0, cy - sh / 2.0, 0.02, 0.0, 0.0],
            [sw / 2.0, cy + sh / 2.0, 0.02, 1.0, 1.0],
            [-sw / 2.0, cy + sh / 2.0, 0.02, 0.0, 1.0],
        ];
        let screen_quad = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("screen-quad"),
            contents: bytemuck::cast_slice(&quad),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let beam_triangle = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("beam-triangle"),
            contents: bytemuck::cast_slice(&[[-1.0f32, -1.0], [3.0, -1.0], [-1.0, 3.0]]),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let corner_quad = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("corner-quad"),
            contents: bytemuck::cast_slice(&QUAD_CORNERS),
            usage: wgpu::BufferUsages::VERTEX,
        });
        // Dust seeds: Math.random in the original — deliberately fresh every visit.
        let mut seed_state = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64 ^ 0x9e3779b97f4a7c15)
            .unwrap_or(0x9e3779b97f4a7c15);
        let mut xorshift = move || {
            seed_state ^= seed_state << 13;
            seed_state ^= seed_state >> 7;
            seed_state ^= seed_state << 17;
            (seed_state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut seeds = Vec::with_capacity(crate::cinema_scene::DUST_COUNT * 4);
        for _ in 0..crate::cinema_scene::DUST_COUNT * 4 {
            seeds.push(xorshift() as f32);
        }
        let dust_seeds = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("dust-seeds"),
            contents: bytemuck::cast_slice(&seeds),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let glows = glow_vertices(&cinema_mesh::build_glow_points());
        let glow_count = glows.len() as u32;
        let glow_vertices_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("glow-vertices"),
            contents: bytemuck::cast_slice(&glows),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let curtains = cinema_mesh::build_side_curtains();
        let curtain_vertices = room_vertices(&curtains.geometry);
        let curtain_vertex = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("curtain-v"),
            size: (curtain_vertices.len() * std::mem::size_of::<RoomVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&curtain_vertex, 0, bytemuck::cast_slice(&curtain_vertices));
        let curtain_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("curtain-i"),
            contents: bytemuck::cast_slice(&curtains.geometry.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let curtain_index_count = curtains.geometry.indices.len() as u32;
        let noise_data = crate::cinema_scene::create_smoke_noise(&mut xorshift);
        let noise_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("smoke-noise"),
            size: wgpu::Extent3d { width: 32, height: 32, depth_or_array_layers: 32 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        write_noise(queue, &noise_texture, &noise_data);
        CinemaGpu {
            room_pipe, depth_pipe, screen_pipe, beam_pipe, dust_pipe, glow_pipe,
            down_pipe, blur_pipe, composite_pipe,
            room_mesh, room_uniform, identity_instances,
            seat_mesh, seat_instances, seat_instance_count: seat_mats.len() as u32,
            audience_mesh, audience_instances, audience_instance_count: audience_mats.len() as u32,
            sampler,
            screen_quad, beam_triangle, corner_quad, dust_seeds,
            glow_vertices: glow_vertices_buf, glow_count,
            noise_texture,
            curtains,
            curtain_vertex,
            curtain_index,
            curtain_index_count,
            targets: None,
        }
    }

    /// Re-hang the curtains when the intermission moved them (positions/shades only —
    /// normals are recomputed by the mesh layer's vertex-normal accumulation).
    pub fn rehang_curtains(&mut self, queue: &wgpu::Queue, left: crate::cinema::CurtainPose, right: crate::cinema::CurtainPose) {
        self.curtains.set(left, right);
        let vertices = room_vertices(&self.curtains.geometry);
        queue.write_buffer(&self.curtain_vertex, 0, bytemuck::cast_slice(&vertices));
    }

    pub fn ensure_targets(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        let recreate = match &self.targets {
            Some(t) => t.size != size,
            None => true,
        };
        if recreate {
            self.targets = Some(PostTargets::create(device, size));
        }
    }
}

/// View-projection and its inverse for one frame, plus the inverse projection alone.
pub struct CameraMatrices {
    pub view: Mat4,
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
    pub inv_proj: Mat4,
    pub eye: [f64; 3],
}

pub fn camera_matrices(eye: [f64; 3], target: [f64; 3], fov_deg: f64, aspect: f64, near: f64, far: f64) -> CameraMatrices {
    let proj = crate::cinema_primitives::mat4_perspective(fov_deg, aspect, near, far);
    let view = crate::cinema_primitives::mat4_look_at(eye, target, [0.0, 1.0, 0.0]);
    let view_proj = mat4_multiply(&proj, &view);
    CameraMatrices {
        view,
        view_proj,
        inv_view_proj: mat4_invert(&view_proj),
        inv_proj: mat4_invert(&proj),
        eye,
    }
}

/// The depth prepass shader: same transforms as the room, fragment writes the depth-buffer
/// value (`@builtin(position).z` in the fragment IS the post-projection depth) into R.
/// Runs single-sample into the half-float depth target — the wgpu adaptation for the
/// unsampleable MSAA depth (see PostTargets::depth).
pub const DEPTH_WGSL: &str = "struct DepthFrame {
    view_proj: mat4x4f,
}
@group(0) @binding(0) var<uniform> frame: DepthFrame;

struct DepthIn {
    @location(0) position: vec3f,
    @location(4) inst0: vec4f,
    @location(5) inst1: vec4f,
    @location(6) inst2: vec4f,
    @location(7) inst3: vec4f,
}

struct DepthVary {
    @builtin(position) clip: vec4f,
}

@vertex
fn depth_vs(input: DepthIn) -> DepthVary {
    let m = mat4x4f(input.inst0, input.inst1, input.inst2, input.inst3);
    var out: DepthVary;
    out.clip = frame.view_proj * m * vec4f(input.position, 1.0);
    return out;
}

@fragment
fn depth_fs(in: DepthVary) -> @location(0) vec4f {
    return vec4f(in.clip.z, 0.0, 0.0, 1.0);
}
";

impl CinemaGpu {
    /// The depth-prepass pipeline (single-sample, half-float target, depth test against
    /// its own single-sample depth buffer so occluders order correctly).
    pub fn depth_pipe(device: &wgpu::Device) -> Pipe {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cinema-depth"),
            source: wgpu::ShaderSource::Wgsl(DEPTH_WGSL.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cinema-depth-bgl"),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cinema-depth-pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        const DEPTH_ATTRS: [wgpu::VertexAttribute; 1] = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
        ];
        const INST_ATTRS: [wgpu::VertexAttribute; 4] = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 4 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 5 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 6 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 7 },
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cinema-depth"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("depth_vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<RoomVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &DEPTH_ATTRS,
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &INST_ATTRS,
                    }),
                ],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("depth_fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Pipe { pipeline, layout }
    }
}

/// Upload the 32³ noise volume (rows are tightly packed: 32 bytes each, wgpu needs 256-byte
/// row alignment — stage through a padded buffer).
fn queue_write_texture(_device: &wgpu::Device, texture: &wgpu::Texture, data: &[u8]) {
    // wgpu 27 copy operations go through the queue; the caller passes it implicitly via
    // texture write — this helper is replaced at the call site (see CinemaGpu::new).
    let _ = (texture, data);
}

/// Write the noise volume with correct row alignment.
pub fn write_noise(queue: &wgpu::Queue, texture: &wgpu::Texture, data: &[u8]) {
    const ROW: usize = 32;
    const PAD: usize = 256;
    let mut padded = vec![0u8; PAD * 32 * 32];
    for z in 0..32 {
        for y in 0..32 {
            let src = (z * 32 + y) * ROW;
            let dst = (z * 32 + y) * PAD;
            padded[dst..dst + ROW].copy_from_slice(&data[src..src + ROW]);
        }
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
            bytes_per_row: Some(PAD as u32),
            rows_per_image: Some(32),
        },
        wgpu::Extent3d { width: 32, height: 32, depth_or_array_layers: 32 },
    );
}

// ---------------------------------------------------------------------------
// The frame itself. One `render` executes the whole chain into the host target.
// Bind groups are built per frame: they are cheap, and the reel textures change.
// ---------------------------------------------------------------------------

/// Uniform pack helpers, layout-for-layout as the WGSL structs declare them.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ScreenFrameUniforms {
    pub screen_l: [f32; 4],
    pub screen_c: [f32; 4],
    pub screen_r: [f32; 4],
    /// day, shutter, time, exposure.
    pub params: [f32; 4],
    pub view_proj: [[f32; 4]; 4],
    pub model: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BeamFrameUniforms {
    pub planes: [[f32; 4]; 4],
    /// eye xyz, w = change.
    pub eye: [f32; 4],
    /// beam_gain, smoke_time, aspect_a, aspect_b.
    pub params0: [f32; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub inv_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DustFrameUniforms {
    pub screen_l: [f32; 4],
    pub screen_c: [f32; 4],
    pub screen_r: [f32; 4],
    /// dust_time, proj_scale, dust_gain, _pad.
    pub params: [f32; 4],
    /// resolution xy, _pad.
    pub resolution: [f32; 4],
    pub view_proj: [[f32; 4]; 4],
    pub view: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlowFrameUniforms {
    pub cove: [f32; 4],
    /// proj_scale, time, day, glow_gain.
    pub params: [f32; 4],
    pub resolution: [f32; 4],
    pub view_proj: [[f32; 4]; 4],
    pub model_view: [[f32; 4]; 4],
}

fn pack_mat4(m: &crate::cinema_primitives::Mat4) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = m[c * 4 + r] as f32;
        }
    }
    out
}

fn v3(v: [f64; 3]) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, 0.0]
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DownFrameUniforms {
    /// texel xy, bright, from_depth.
    pub texel_bright: [f32; 4],
    /// focus, aperture, _pad.
    pub focus_aperture: [f32; 4],
    pub inv_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlurFrameUniforms {
    pub step: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CompositeFrameUniforms {
    pub resolution: [f32; 4],
    /// time, grain, vignette, bloom_gain.
    pub params0: [f32; 4],
    /// focus, aperture, _pad.
    pub focus_aperture: [f32; 4],
    pub inv_proj: [[f32; 4]; 4],
}

fn uniform_buffer(device: &wgpu::Device, label: &str, bytes: &[u8]) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    })
}

/// What one frame needs beyond the device state: the state machine's uniforms,
/// the camera, the reel textures and the post parameters.
pub struct CinemaFrame<'a> {
    pub uniforms: &'a crate::cinema_scene::CinemaUniforms,
    pub camera: &'a CameraMatrices,
    pub view: &'a crate::cinema_primitives::Mat4,
    pub cove: [f64; 3],
    pub exposure: f64,
    pub aspect_a: f64,
    pub aspect_b: f64,
    pub reel_a: &'a wgpu::TextureView,
    pub reel_b: &'a wgpu::TextureView,
    pub post: crate::cinema_scene::PostFrame,
    pub size: [u32; 2],
}

impl CinemaGpu {
    /// Execute one frame into `host_target` (the effect slot's texture), following
    /// POST_FRAME_STEPS. `encoder` is the host frame's.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        host_target: &wgpu::TextureView,
        frame: &CinemaFrame<'_>,
    ) {
        self.ensure_targets(device, frame.size);
        let targets = self.targets.as_ref().unwrap();
        let u = frame.uniforms;

        // ---- Uniform buffers (written fresh each frame). ----
        let room_uniforms = RoomFrameUniforms::pack(u, frame.camera.eye, frame.exposure, &frame.camera.view_proj);
        queue.write_buffer(&self.room_uniform, 0, bytemuck::bytes_of(&room_uniforms));

        let identity = crate::cinema_primitives::mat4_identity();
        let screen_uniforms = ScreenFrameUniforms {
            screen_l: v3(u.screen_l),
            screen_c: v3(u.screen_c),
            screen_r: v3(u.screen_r),
            params: [u.day as f32, u.shutter as f32, u.time as f32, frame.exposure as f32],
            view_proj: pack_mat4(&frame.camera.view_proj),
            model: pack_mat4(&identity),
        };
        let screen_ub = uniform_buffer(device, "screen-ub", bytemuck::bytes_of(&screen_uniforms));

        let mut beam_planes = [[0.0f32; 4]; 4];
        for (i, p) in crate::cinema_scene::beam_planes().iter().enumerate() {
            beam_planes[i] = [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32];
        }
        let beam_uniforms = BeamFrameUniforms {
            planes: beam_planes,
            eye: [frame.camera.eye[0] as f32, frame.camera.eye[1] as f32, frame.camera.eye[2] as f32, u.change as f32],
            params0: [u.beam_gain as f32, u.smoke_time as f32, frame.aspect_a as f32, frame.aspect_b as f32],
            inv_view_proj: pack_mat4(&frame.camera.inv_view_proj),
            inv_proj: pack_mat4(&frame.camera.inv_proj),
        };
        let beam_ub = uniform_buffer(device, "beam-ub", bytemuck::bytes_of(&beam_uniforms));

        let resolution = [frame.size[0] as f32, frame.size[1] as f32, 0.0, 0.0];
        let dust_uniforms = DustFrameUniforms {
            screen_l: v3(u.screen_l),
            screen_c: v3(u.screen_c),
            screen_r: v3(u.screen_r),
            params: [u.dust_time as f32, u.proj_scale as f32, u.dust_gain as f32, 0.0],
            resolution,
            view_proj: pack_mat4(&frame.camera.view_proj),
            view: pack_mat4(frame.view),
        };
        let dust_ub = uniform_buffer(device, "dust-ub", bytemuck::bytes_of(&dust_uniforms));

        let glow_uniforms = GlowFrameUniforms {
            cove: v3(frame.cove),
            params: [u.proj_scale as f32, u.time as f32, u.day as f32, 1.0],
            resolution,
            view_proj: pack_mat4(&frame.camera.view_proj),
            model_view: pack_mat4(frame.view),
        };
        let glow_ub = uniform_buffer(device, "glow-ub", bytemuck::bytes_of(&glow_uniforms));

        let noise_view = self.noise_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D3),
            ..Default::default()
        });

        // ---- Bind groups. ----
        let bind = |pipe: &Pipe, ub: &wgpu::Buffer, extra: &[wgpu::BindingResource]| {
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: ub.as_entire_binding(),
            }];
            let mut binding_index = 1u32;
            for resource in extra {
                entries.push(wgpu::BindGroupEntry {
                    binding: binding_index,
                    resource: resource.clone(),
                });
                binding_index += 1;
            }
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipe.layout,
                entries: &entries,
            })
        };

        let room_bg = bind(&self.room_pipe, &self.room_uniform, &[]);
        let depth_bg = bind(&self.depth_pipe, &self.room_uniform, &[]);
        let screen_bg = bind(&self.screen_pipe, &screen_ub, &[]);
        let beam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("beam-bg"),
            layout: &self.beam_pipe.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: beam_ub.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(frame.reel_a) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(frame.reel_b) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&noise_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&targets.depth) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        let dust_bg = bind(&self.dust_pipe, &dust_ub, &[]);
        let glow_bg = bind(&self.glow_pipe, &glow_ub, &[]);

        // ---- 1. Depth prepass: the hall's geometry into the half-float depth target. ----
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("depth-prepass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.depth,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_prepass_stencil,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.depth_pipe.pipeline);
            pass.set_bind_group(0, &depth_bg, &[]);
            pass.set_vertex_buffer(0, self.room_mesh.vertex.slice(..));
            pass.set_vertex_buffer(1, self.identity_instances.slice(..));
            pass.set_index_buffer(self.room_mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.room_mesh.index_count, 0, 0..1);
            pass.set_vertex_buffer(0, self.seat_mesh.vertex.slice(..));
            pass.set_vertex_buffer(1, self.seat_instances.slice(..));
            pass.set_index_buffer(self.seat_mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.seat_mesh.index_count, 0, 0..self.seat_instance_count);
            pass.set_vertex_buffer(0, self.audience_mesh.vertex.slice(..));
            pass.set_vertex_buffer(1, self.audience_instances.slice(..));
            pass.set_index_buffer(self.audience_mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.audience_mesh.index_count, 0, 0..self.audience_instance_count);
            pass.set_vertex_buffer(0, self.curtain_vertex.slice(..));
            pass.set_vertex_buffer(1, self.identity_instances.slice(..));
            pass.set_index_buffer(self.curtain_index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.curtain_index_count, 0, 0..1);
        }

        // ---- 2. The hall into the MSAA target: room, seats, audience, screen, glow, dust. ----
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hall"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.main_msaa,
                    resolve_target: Some(&targets.main_resolve),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_stencil,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            // Room + seats + audience with the room pipeline.
            pass.set_pipeline(&self.room_pipe.pipeline);
            pass.set_bind_group(0, &room_bg, &[]);
            pass.set_vertex_buffer(0, self.room_mesh.vertex.slice(..));
            pass.set_vertex_buffer(1, self.identity_instances.slice(..));
            pass.set_index_buffer(self.room_mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.room_mesh.index_count, 0, 0..1);
            pass.set_vertex_buffer(0, self.seat_mesh.vertex.slice(..));
            pass.set_vertex_buffer(1, self.seat_instances.slice(..));
            pass.set_index_buffer(self.seat_mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.seat_mesh.index_count, 0, 0..self.seat_instance_count);
            pass.set_vertex_buffer(0, self.audience_mesh.vertex.slice(..));
            pass.set_vertex_buffer(1, self.audience_instances.slice(..));
            pass.set_index_buffer(self.audience_mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.audience_mesh.index_count, 0, 0..self.audience_instance_count);
            pass.set_vertex_buffer(0, self.curtain_vertex.slice(..));
            pass.set_vertex_buffer(1, self.identity_instances.slice(..));
            pass.set_index_buffer(self.curtain_index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.curtain_index_count, 0, 0..1);
            // The screen.
            pass.set_pipeline(&self.screen_pipe.pipeline);
            pass.set_bind_group(0, &screen_bg, &[]);
            pass.set_vertex_buffer(0, self.screen_quad.slice(..));
            pass.draw(0..6, 0..1);
            // Glow points and dust, additive.
            pass.set_pipeline(&self.glow_pipe.pipeline);
            pass.set_bind_group(0, &glow_bg, &[]);
            pass.set_vertex_buffer(0, self.glow_vertices.slice(..));
            pass.set_vertex_buffer(1, self.corner_quad.slice(..));
            pass.draw(0..6, 0..self.glow_count);
            pass.set_pipeline(&self.dust_pipe.pipeline);
            pass.set_bind_group(0, &dust_bg, &[]);
            pass.set_vertex_buffer(0, self.dust_seeds.slice(..));
            pass.set_vertex_buffer(1, self.corner_quad.slice(..));
            pass.draw(0..6, 0..crate::cinema_scene::DUST_COUNT as u32);
        }

        // ---- 3. The beam volume into `air` at half size. ----
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("beam"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.air,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(&self.beam_pipe.pipeline);
            pass.set_bind_group(0, &beam_bg, &[]);
            pass.set_vertex_buffer(0, self.beam_triangle.slice(..));
            pass.draw(0..3, 0..1);
        }

        // ---- 4-9. The down/blur chain (POST_FRAME_STEPS order). ----
        let post_pass = |encoder: &mut wgpu::CommandEncoder,
                         pipeline: &wgpu::RenderPipeline,
                         bg: &wgpu::BindGroup,
                         target: &wgpu::TextureView,
                         label: &str| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
        };

        let down_bg = |device: &wgpu::Device,
                       source: &wgpu::TextureView,
                       texel: [f32; 2],
                       bright: f32,
                       from_depth: f32,
                       focus: f32,
                       aperture: f32,
                       inv_proj: &crate::cinema_primitives::Mat4,
                       depth: &wgpu::TextureView,
                       sampler: &wgpu::Sampler| {
            let uniforms = DownFrameUniforms {
                texel_bright: [texel[0], texel[1], bright, from_depth],
                focus_aperture: [focus, aperture, 0.0, 0.0],
                inv_proj: pack_mat4(inv_proj),
            };
            let ub = uniform_buffer(device, "down-ub", bytemuck::bytes_of(&uniforms));
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("down-bg"),
                layout: &self.down_pipe.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(source) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(depth) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler) },
                ],
            })
        };

        let blur_bg = |device: &wgpu::Device,
                       source: &wgpu::TextureView,
                       step: [f32; 2],
                       sampler: &wgpu::Sampler| {
            let uniforms = BlurFrameUniforms { step: [step[0], step[1], 0.0, 0.0] };
            let ub = uniform_buffer(device, "blur-ub", bytemuck::bytes_of(&uniforms));
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blur-bg"),
                layout: &self.blur_pipe.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(source) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                ],
            })
        };

        let focus = frame.post.focus as f32;
        let aperture = frame.post.aperture as f32;
        let size = frame.size;
        let half_size = [(size[0] / 2).max(1), (size[1] / 2).max(1)];
        let quarter_size = [(half_size[0] / 2).max(1), (half_size[1] / 2).max(1)];

        // down(main → half-a), alpha = CoC.
        let bg = down_bg(device, &targets.main_resolve, [1.0 / size[0] as f32, 1.0 / size[1] as f32], 0.0, 1.0, focus, aperture, &frame.camera.inv_proj, &targets.depth, &self.sampler);
        post_pass(encoder, &self.down_pipe.pipeline, &bg, &targets.half[0], "down-main");
        // down(half-a → bloom-a), bright pass.
        let bg = down_bg(device, &targets.half[0], [1.0 / half_size[0] as f32, 1.0 / half_size[1] as f32], 1.0, 0.0, focus, aperture, &frame.camera.inv_proj, &targets.depth, &self.sampler);
        post_pass(encoder, &self.down_pipe.pipeline, &bg, &targets.bloom[0], "down-bloom");

        // blurPair(half, 1.4) / (quarter, 1.6) / (bloom, 1.5) / (bloom, 3.2).
        let blur_pair = |encoder: &mut wgpu::CommandEncoder, pair: &[wgpu::TextureView; 2], spread: f32, w: u32, h: u32, tag: &str| {
            let bg = blur_bg(device, &pair[0], [spread / w as f32, 0.0], &self.sampler);
            post_pass(encoder, &self.blur_pipe.pipeline, &bg, &pair[1], tag);
            let bg = blur_bg(device, &pair[1], [0.0, spread / h as f32], &self.sampler);
            post_pass(encoder, &self.blur_pipe.pipeline, &bg, &pair[0], tag);
        };
        blur_pair(encoder, &targets.half, 1.4, half_size[0], half_size[1], "blur-half");
        // down(half-a → quarter-a).
        let bg = down_bg(device, &targets.half[0], [1.0 / half_size[0] as f32, 1.0 / half_size[1] as f32], 0.0, 0.0, focus, aperture, &frame.camera.inv_proj, &targets.depth, &self.sampler);
        post_pass(encoder, &self.down_pipe.pipeline, &bg, &targets.quarter[0], "down-quarter");
        blur_pair(encoder, &targets.quarter, 1.6, quarter_size[0], quarter_size[1], "blur-quarter");
        blur_pair(encoder, &targets.bloom, 1.5, quarter_size[0], quarter_size[1], "blur-bloom-tight");
        blur_pair(encoder, &targets.bloom, 3.2, quarter_size[0], quarter_size[1], "blur-bloom-wide");

        // ---- 10. Composite onto the host target. ----
        let composite_uniforms = CompositeFrameUniforms {
            resolution: [size[0] as f32, size[1] as f32, 0.0, 0.0],
            params0: [frame.post.time as f32, frame.post.grain as f32, frame.post.vignette as f32, frame.post.bloom as f32],
            focus_aperture: [focus, aperture, 0.0, 0.0],
            inv_proj: pack_mat4(&frame.camera.inv_proj),
        };
        let composite_ub = uniform_buffer(device, "composite-ub", bytemuck::bytes_of(&composite_uniforms));
        let composite_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("composite-bg"),
            layout: &self.composite_pipe.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: composite_ub.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&targets.main_resolve) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&targets.half[0]) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&targets.quarter[0]) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&targets.bloom[0]) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&targets.air) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&targets.depth) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        // The composite preserves the host surface: load, don't clear.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: host_target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(&self.composite_pipe.pipeline);
            pass.set_bind_group(0, &composite_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

// ---------------------------------------------------------------------------
// Reels: the cover textures the projector carries. A/B change-over as in the original:
// the old A becomes B, the new cover becomes A.
// ---------------------------------------------------------------------------

/// One reel on the GPU: the cover texture and its light colors (CPU-side, for the state machine).
pub struct Reel {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub aspect: f64,
    pub colors: [[f64; 3]; 3],
}

/// Upload cover pixels as a reel texture (rgba8, mipmapped for the beam's LOD taps).
/// `pixels` is RGBA8 row-major; `colors` comes from `cinema_reel::third_colors` on the 24x8 sample.
pub fn upload_reel(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32, pixels: &[u8], colors: [[f64; 3]; 3]) -> Reel {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("reel"),
        size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
        mip_level_count: mip_count(width, height),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    upload_mip_chain(queue, &texture, width, height, pixels);
    let view = texture.create_view(&Default::default());
    return Reel {
        texture,
        view,
        aspect: if height > 0 { width as f64 / height as f64 } else { 1.0 },
        colors,
    };
}

fn mip_count(width: u32, height: u32) -> u32 {
    let max_dim = width.max(height).max(1);
    32 - max_dim.leading_zeros()
}

/// Box-filter mip chain generation on the CPU (generateMipmap's filtering is
/// implementation-defined in GL too; the beam's blur taps need the small mips to exist).
fn upload_mip_chain(queue: &wgpu::Queue, texture: &wgpu::Texture, width: u32, height: u32, pixels: &[u8]) {
    let mut level_width = width;
    let mut level_height = height;
    let mut current: Vec<u8> = pixels.to_vec();
    let mut level = 0u32;
    loop {
        write_level(queue, texture, level, level_width, level_height, &current);
        if level_width == 1 && level_height == 1 {
            break;
        }
        let next_width = (level_width / 2).max(1);
        let next_height = (level_height / 2).max(1);
        let mut next = vec![0u8; next_width as usize * next_height as usize * 4];
        for y in 0..next_height {
            for x in 0..next_width {
                let mut sum = [0u32; 4];
                let mut count = 0u32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = x * 2 + dx;
                        let sy = y * 2 + dy;
                        if sx < level_width && sy < level_height {
                            let i = (sy * level_width + sx) as usize * 4;
                            for c in 0..4 {
                                sum[c] += current[i + c] as u32;
                            }
                            count += 1;
                        }
                    }
                }
                let o = (y * next_width + x) as usize * 4;
                for c in 0..4 {
                    next[o + c] = (sum[c] / count) as u8;
                }
            }
        }
        current = next;
        level_width = next_width;
        level_height = next_height;
        level += 1;
    }
}

fn write_level(queue: &wgpu::Queue, texture: &wgpu::Texture, level: u32, width: u32, height: u32, pixels: &[u8]) {
    let row = width as usize * 4;
    let padded_row = (row + 255) / 256 * 256;
    if padded_row == row {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: None },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
    } else {
        let mut padded = vec![0u8; padded_row * height as usize];
        for y in 0..height as usize {
            padded[y * padded_row..y * padded_row + row].copy_from_slice(&pixels[y * row..(y + 1) * row]);
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &padded,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded_row as u32), rows_per_image: None },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
    }
}

/// The leader reel: 64x64 radial gradient, grey light.
pub fn leader_reel(device: &wgpu::Device, queue: &wgpu::Queue) -> Reel {
    let pixels = crate::cinema_reel::leader_pixels();
    upload_reel(device, queue, 64, 64, &pixels, crate::cinema_reel::grey_colors())
}
