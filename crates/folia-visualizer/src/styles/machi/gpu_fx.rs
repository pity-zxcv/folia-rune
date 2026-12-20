// Weather, snow, steam, light cones, ground wetness — GPU visual systems consuming fx/ logic.
//
// Integration contract: call `MachiFxRenderer::render` immediately after `MeshRenderer::render`,
// into the same color target and depth target, before the post chain. This deliberately uses a
// second render pass with Load/Load rather than editing gpu.rs's mesh pass: gpu.rs is being
// concurrently integrated by other workers, and all fx pipelines depth-test but never depth-write,
// so the separate pass is equivalent to the transparent tail of the mesh pass. The harness at the
// bottom demonstrates the exact ordering. Distance fog/mist is not duplicated here — the original
// implements it in the post chain (fx/post_passes.rs), while mesh.wgsl currently has no fog hook.
// Wet-ground sheen is already wired through `MaterialFrame::wetness` → gloss in gpu_mesh.rs.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::seed_hash::Rng;

use super::fx::light_cones::{LightCone, LightConeMesh, merged_cone_geometry, update_light_cone_uniforms};
use super::fx::steam::{SteamSource, steam_instances, update_steam_uniforms};
use super::fx::weather::{
    MAX_GLINTS, MAX_ROOFS, RAIN_LENGTH, RAIN_OPACITY, RAIN_SPEED, SPLASH_RATE, SharedGround, WeatherColors,
    WeatherCounts, WeatherFrame, WeatherGeometryData, WeatherLayout, WeatherUpdate, generate_weather_geometry,
    glint_radii, pack_glints, pack_shared_ground, update_weather, wind_vector,
};
use super::gpu::DEPTH_FORMAT;
use super::gpu_camera::CameraFrame;

pub const WEATHER_FX_SHADER: &str = include_str!("../../../shaders/machi/weather_fx.wgsl");
pub const STEAM_FX_SHADER: &str = include_str!("../../../shaders/machi/steam_fx.wgsl");
pub const LIGHT_CONES_FX_SHADER: &str = include_str!("../../../shaders/machi/light_cones_fx.wgsl");

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct QuadVertex {
    position: [f32; 2],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct RainVertex {
    seed: [f32; 4],
    end_factor: f32,
    pad: [f32; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct SeedInstance {
    seed: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct DripInstance {
    drip: [f32; 4],
    timing: [f32; 2],
    pad: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct SteamInstance {
    source: [f32; 4],
    seed: [f32; 2],
    pad: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ConeVertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    gain: f32,
}

const QUAD_VERTICES: [QuadVertex; 4] = [
    QuadVertex { position: [-0.5, -0.5], uv: [0.0, 0.0] },
    QuadVertex { position: [0.5, -0.5], uv: [1.0, 0.0] },
    QuadVertex { position: [0.5, 0.5], uv: [1.0, 1.0] },
    QuadVertex { position: [-0.5, 0.5], uv: [0.0, 1.0] },
];
const QUAD_INDICES: [u32; 6] = [0, 1, 2, 0, 2, 3];

const QUAD_ATTRIBUTES: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 4, shader_location: 1 },
];
const RAIN_ATTRIBUTES: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 16, shader_location: 1 },
];
const SEED_INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 1] =
    [wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 2 }];
const DRIP_INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 2 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 16, shader_location: 3 },
];
const STEAM_INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 2 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 16, shader_location: 3 },
];
const CONE_ATTRIBUTES: [wgpu::VertexAttribute; 4] = [
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 32, shader_location: 3 },
];

fn vertex_layout(
    stride: usize,
    step_mode: wgpu::VertexStepMode,
    attributes: &'static [wgpu::VertexAttribute],
) -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout { array_stride: stride as u64, step_mode, attributes }
}

fn quad_layout() -> wgpu::VertexBufferLayout<'static> {
    vertex_layout(std::mem::size_of::<QuadVertex>(), wgpu::VertexStepMode::Vertex, &QUAD_ATTRIBUTES)
}

fn rain_layout() -> wgpu::VertexBufferLayout<'static> {
    vertex_layout(std::mem::size_of::<RainVertex>(), wgpu::VertexStepMode::Vertex, &RAIN_ATTRIBUTES)
}

fn seed_instance_layout() -> wgpu::VertexBufferLayout<'static> {
    vertex_layout(std::mem::size_of::<SeedInstance>(), wgpu::VertexStepMode::Instance, &SEED_INSTANCE_ATTRIBUTES)
}

fn drip_instance_layout() -> wgpu::VertexBufferLayout<'static> {
    vertex_layout(std::mem::size_of::<DripInstance>(), wgpu::VertexStepMode::Instance, &DRIP_INSTANCE_ATTRIBUTES)
}

fn steam_instance_layout() -> wgpu::VertexBufferLayout<'static> {
    vertex_layout(std::mem::size_of::<SteamInstance>(), wgpu::VertexStepMode::Instance, &STEAM_INSTANCE_ATTRIBUTES)
}

fn cone_layout() -> wgpu::VertexBufferLayout<'static> {
    vertex_layout(std::mem::size_of::<ConeVertex>(), wgpu::VertexStepMode::Vertex, &CONE_ATTRIBUTES)
}

/// Weather uniform layout shared by all four weather systems in weather_fx.wgsl. Every field is
/// a vec4 or a vec4-aligned array; the total is 26 vec4 slots (416 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct WeatherUniforms {
    pub view_proj: [f32; 16],
    pub view: [f32; 16],
    pub time_wind: [f32; 4],
    pub ground_density: [f32; 4],
    pub rain_params: [f32; 4],
    pub splash_params: [f32; 4],
    pub rain_color: [f32; 4],
    pub rain_glint_color: [f32; 4],
    pub splash_color: [f32; 4],
    pub drip_color: [f32; 4],
    pub snow_color: [f32; 4],
    pub snow_glint_color: [f32; 4],
    pub glints: [[f32; 4]; MAX_GLINTS],
    pub roofs: [[f32; 4]; MAX_ROOFS],
    pub roof_y: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SteamUniforms {
    pub view_proj: [f32; 16],
    pub view: [f32; 16],
    pub time_wind: [f32; 4],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct LightConeUniforms {
    pub view_proj: [f32; 16],
    pub view: [f32; 16],
    pub color: [f32; 4],
    pub time_level: [f32; 4],
}

fn color4(color: [f64; 3]) -> [f32; 4] {
    [color[0] as f32, color[1] as f32, color[2] as f32, 0.0]
}

fn layout_glint_positions(layout: &WeatherLayout) -> [[f32; 3]; MAX_GLINTS] {
    let packed = pack_glints(&layout.glints);
    let mut positions = [[0.0, -100.0, 0.0]; MAX_GLINTS];
    for (index, glint) in packed.iter().enumerate() {
        positions[index] = [glint[0] as f32, glint[1] as f32, glint[2] as f32];
    }
    positions
}

/// Pack the per-frame weather uniform exactly from the logic layer's `update_weather` result.
/// The returned `WeatherUpdate` doubles as the visibility bitmask used when recording draws.
pub fn pack_weather_uniform(
    camera: &CameraFrame,
    shared: &SharedGround,
    wind: [f64; 2],
    frame: WeatherFrame,
    colors: WeatherColors,
    glint_positions: [[f32; 3]; MAX_GLINTS],
    base_glint_radii: [f64; MAX_GLINTS],
) -> (WeatherUniforms, WeatherUpdate) {
    let update = update_weather(frame, base_glint_radii);
    let mut glints = [[0.0, -100.0, 0.0, 0.001]; MAX_GLINTS];
    for (index, position) in glint_positions.iter().enumerate() {
        glints[index] = [position[0], position[1], position[2], update.glint_radii[index] as f32];
    }
    let mut roofs = [[0.0; 4]; MAX_ROOFS];
    let mut roof_y = [0.0; 4];
    for index in 0..MAX_ROOFS {
        roofs[index] = shared.roofs[index].map(|v| v as f32);
        roof_y[index] = shared.roof_y[index] as f32;
    }
    (
        WeatherUniforms {
            view_proj: camera.view_proj.0,
            view: camera.view.0,
            time_wind: [frame.time as f32, wind[0] as f32, wind[1] as f32, 0.0],
            ground_density: [
                shared.ground_y as f32,
                shared.half as f32,
                update.rain_density as f32,
                update.splash_density as f32,
            ],
            rain_params: [RAIN_LENGTH as f32, RAIN_SPEED as f32, RAIN_OPACITY as f32, update.snow_density as f32],
            splash_params: [SPLASH_RATE as f32, frame.pixels_per_unit as f32, update.drip_amount as f32, 0.0],
            rain_color: color4(colors.rain),
            rain_glint_color: color4(colors.rain_glint),
            splash_color: color4(colors.splash),
            drip_color: color4(colors.drip),
            snow_color: color4(colors.snow),
            snow_glint_color: color4(colors.snow_glint),
            glints,
            roofs,
            roof_y,
        },
        update,
    )
}

pub fn pack_steam_uniform(camera: &CameraFrame, time: f64, wind: [f64; 2], color: [f64; 3]) -> SteamUniforms {
    let uniforms = update_steam_uniforms(time, wind, color);
    SteamUniforms {
        view_proj: camera.view_proj.0,
        view: camera.view.0,
        time_wind: [uniforms.time as f32, uniforms.wind[0] as f32, uniforms.wind[1] as f32, 0.0],
        color: color4(uniforms.color),
    }
}

pub fn pack_light_cone_uniform(camera: &CameraFrame, time: f64, level: f64, color: [f64; 3]) -> LightConeUniforms {
    let uniforms = update_light_cone_uniforms(time, level, color);
    LightConeUniforms {
        view_proj: camera.view_proj.0,
        view: camera.view.0,
        color: color4(uniforms.color),
        time_level: [uniforms.time as f32, uniforms.level as f32, 0.0, 0.0],
    }
}

fn f32x4(v: [f64; 4]) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32]
}

fn pack_rain_vertices(data: &WeatherGeometryData) -> Vec<RainVertex> {
    data.rain_vertex_seeds
        .iter()
        .zip(data.rain_ends.iter())
        .map(|(seed, end)| RainVertex { seed: f32x4(*seed), end_factor: *end as f32, pad: [0.0; 3] })
        .collect()
}

fn pack_seed_instances(seeds: &[[f64; 4]]) -> Vec<SeedInstance> {
    seeds.iter().map(|seed| SeedInstance { seed: f32x4(*seed) }).collect()
}

fn pack_drip_instances(data: &WeatherGeometryData) -> Vec<DripInstance> {
    data.drip_instances
        .iter()
        .zip(data.drip_timings.iter())
        .map(|(drip, timing)| DripInstance {
            drip: f32x4(*drip),
            timing: [timing[0] as f32, timing[1] as f32],
            pad: [0.0; 2],
        })
        .collect()
}

fn pack_steam_instances(sources: &[SteamSource]) -> Vec<SteamInstance> {
    steam_instances(sources)
        .into_iter()
        .map(|puff| SteamInstance {
            source: f32x4(puff.source),
            seed: [puff.seed[0] as f32, puff.seed[1] as f32],
            pad: [0.0; 2],
        })
        .collect()
}

fn pack_cone_vertices(mesh: &LightConeMesh) -> Vec<ConeVertex> {
    (0..mesh.positions.len())
        .map(|index| ConeVertex {
            position: mesh.positions[index].map(|v| v as f32),
            normal: mesh.normals[index].map(|v| v as f32),
            uv: mesh.uvs[index].map(|v| v as f32),
            gain: mesh.gains[index] as f32,
        })
        .collect()
}

fn buffer_from<T: Pod + Zeroable>(
    device: &wgpu::Device,
    label: &str,
    data: &[T],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    if data.is_empty() {
        let zero = T::zeroed();
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::bytes_of(&zero),
            usage,
        })
    } else {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(data),
            usage,
        })
    }
}

/// GPU-resident immutable fx geometry for one scene build. Regenerate this when the scene's
/// weather layout, steam emitters or light cones change; per-frame weather intensity never does.
pub struct MachiFxGeometry {
    rain: wgpu::Buffer,
    rain_vertices: u32,
    splash: wgpu::Buffer,
    splash_count: u32,
    drips: wgpu::Buffer,
    drip_count: u32,
    snow: wgpu::Buffer,
    snow_count: u32,
    steam: wgpu::Buffer,
    steam_count: u32,
    cone_vertices: wgpu::Buffer,
    cone_indices: wgpu::Buffer,
    cone_index_count: u32,
    shared: SharedGround,
    wind: [f64; 2],
    glint_positions: [[f32; 3]; MAX_GLINTS],
    base_glint_radii: [f64; MAX_GLINTS],
}

impl MachiFxGeometry {
    pub fn new(
        device: &wgpu::Device,
        layout: &WeatherLayout,
        counts: WeatherCounts,
        rng: &mut Rng,
        steam_sources: &[SteamSource],
        light_cones: &[LightCone],
    ) -> Self {
        let weather = generate_weather_geometry(layout, counts, rng);
        let rain_vertices = pack_rain_vertices(&weather);
        let splash_seeds = pack_seed_instances(&weather.splash_seeds);
        let drip_instances = pack_drip_instances(&weather);
        let snow_seeds = pack_seed_instances(&weather.snow_seeds);
        let steam = pack_steam_instances(steam_sources);
        let cone_mesh = merged_cone_geometry(light_cones);
        let cone_vertices = pack_cone_vertices(&cone_mesh);

        MachiFxGeometry {
            rain_vertices: rain_vertices.len() as u32,
            rain: buffer_from(device, "machi-fx-rain", &rain_vertices, wgpu::BufferUsages::VERTEX),
            splash_count: splash_seeds.len() as u32,
            splash: buffer_from(device, "machi-fx-splashes", &splash_seeds, wgpu::BufferUsages::VERTEX),
            drip_count: drip_instances.len() as u32,
            drips: buffer_from(device, "machi-fx-drips", &drip_instances, wgpu::BufferUsages::VERTEX),
            snow_count: snow_seeds.len() as u32,
            snow: buffer_from(device, "machi-fx-snow", &snow_seeds, wgpu::BufferUsages::VERTEX),
            steam_count: steam.len() as u32,
            steam: buffer_from(device, "machi-fx-steam", &steam, wgpu::BufferUsages::VERTEX),
            cone_index_count: cone_mesh.indices.len() as u32,
            cone_vertices: buffer_from(device, "machi-fx-cone-vertices", &cone_vertices, wgpu::BufferUsages::VERTEX),
            cone_indices: buffer_from(device, "machi-fx-cone-indices", &cone_mesh.indices, wgpu::BufferUsages::INDEX),
            shared: pack_shared_ground(layout),
            wind: wind_vector(layout.wind_yaw, layout.wind_slant),
            glint_positions: layout_glint_positions(layout),
            base_glint_radii: glint_radii(&layout.glints),
        }
    }
}

/// Per-frame scalar inputs not already owned by the weather logic frame. Steam wind is the
/// atmosphere wind (wind yaw × 0.06), not precipitation slant; light-cone level comes from the
/// scene's lamp driver before the original's internal 0.55 base multiplier.
#[derive(Debug, Clone, Copy)]
pub struct FxFrameInput {
    pub weather: WeatherFrame,
    pub colors: WeatherColors,
    pub steam_wind: [f64; 2],
    pub steam_color: [f64; 3],
    pub cone_color: [f64; 3],
    pub cone_level: f64,
}

pub struct PreparedFxFrame {
    pub weather: WeatherUpdate,
    pub steam_visible: bool,
    pub light_cones_visible: bool,
}

impl PreparedFxFrame {
    fn any_visible(&self, geometry: &MachiFxGeometry) -> bool {
        (self.weather.rain_visible && geometry.rain_vertices > 0)
            || (self.weather.splash_visible && geometry.splash_count > 0)
            || (self.weather.drips_visible && geometry.drip_count > 0)
            || (self.weather.snow_visible && geometry.snow_count > 0)
            || (self.steam_visible && geometry.steam_count > 0)
            || (self.light_cones_visible && geometry.cone_index_count > 0)
    }
}

struct WeatherPipelines {
    rain: wgpu::RenderPipeline,
    splash: wgpu::RenderPipeline,
    drips: wgpu::RenderPipeline,
    snow: wgpu::RenderPipeline,
}

/// All transparent fx pipelines. They share one depth target with the mesh pass, test against it,
/// and never write depth — the same ordering contract as the original renderOrder 4/5/6 objects.
pub struct MachiFxRenderer {
    weather: WeatherPipelines,
    steam: wgpu::RenderPipeline,
    light_cones: wgpu::RenderPipeline,
    weather_uniform: wgpu::Buffer,
    weather_bind: wgpu::BindGroup,
    steam_uniform: wgpu::Buffer,
    steam_bind: wgpu::BindGroup,
    cone_uniform: wgpu::Buffer,
    cone_bind: wgpu::BindGroup,
    quad_vertices: wgpu::Buffer,
    quad_indices: wgpu::Buffer,
}

fn additive_blend() -> wgpu::BlendState {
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

fn snow_alpha_blend() -> wgpu::BlendState {
    wgpu::BlendState {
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
    }
}

fn effect_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    label: &str,
    vertex_entry: &str,
    fragment_entry: &str,
    format: wgpu::TextureFormat,
    buffers: &[wgpu::VertexBufferLayout<'static>],
    topology: wgpu::PrimitiveTopology,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    let buffers: Vec<Option<wgpu::VertexBufferLayout<'static>>> = buffers.iter().cloned().map(Some).collect();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex_entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment_entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState {
            topology,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn uniform_buffer_and_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    size: usize,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
    });
    (buffer, bind)
}

impl MachiFxRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let weather_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("machi-weather-fx"),
            source: wgpu::ShaderSource::Wgsl(WEATHER_FX_SHADER.into()),
        });
        let steam_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("machi-steam-fx"),
            source: wgpu::ShaderSource::Wgsl(STEAM_FX_SHADER.into()),
        });
        let cone_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("machi-light-cones-fx"),
            source: wgpu::ShaderSource::Wgsl(LIGHT_CONES_FX_SHADER.into()),
        });
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-fx-uniforms"),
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
            label: Some("machi-fx-layout"),
            bind_group_layouts: &[Some(&uniform_layout)],
            immediate_size: 0,
        });

        let weather = WeatherPipelines {
            rain: effect_pipeline(
                device,
                &pipeline_layout,
                &weather_shader,
                "machi-fx-rain",
                "vs_rain",
                "fs_rain",
                format,
                &[rain_layout()],
                wgpu::PrimitiveTopology::LineList,
                additive_blend(),
            ),
            splash: effect_pipeline(
                device,
                &pipeline_layout,
                &weather_shader,
                "machi-fx-splash",
                "vs_splash",
                "fs_splash",
                format,
                &[quad_layout(), seed_instance_layout()],
                wgpu::PrimitiveTopology::TriangleList,
                additive_blend(),
            ),
            drips: effect_pipeline(
                device,
                &pipeline_layout,
                &weather_shader,
                "machi-fx-drips",
                "vs_drip",
                "fs_drip",
                format,
                &[quad_layout(), drip_instance_layout()],
                wgpu::PrimitiveTopology::TriangleList,
                additive_blend(),
            ),
            snow: effect_pipeline(
                device,
                &pipeline_layout,
                &weather_shader,
                "machi-fx-snow",
                "vs_snow",
                "fs_snow",
                format,
                &[quad_layout(), seed_instance_layout()],
                wgpu::PrimitiveTopology::TriangleList,
                snow_alpha_blend(),
            ),
        };
        let steam = effect_pipeline(
            device,
            &pipeline_layout,
            &steam_shader,
            "machi-fx-steam",
            "vs_steam",
            "fs_steam",
            format,
            &[quad_layout(), steam_instance_layout()],
            wgpu::PrimitiveTopology::TriangleList,
            additive_blend(),
        );
        let light_cones = effect_pipeline(
            device,
            &pipeline_layout,
            &cone_shader,
            "machi-fx-light-cones",
            "vs_light_cone",
            "fs_light_cone",
            format,
            &[cone_layout()],
            wgpu::PrimitiveTopology::TriangleList,
            additive_blend(),
        );

        let (weather_uniform, weather_bind) = uniform_buffer_and_bind(
            device,
            &uniform_layout,
            "machi-fx-weather-uniform",
            std::mem::size_of::<WeatherUniforms>(),
        );
        let (steam_uniform, steam_bind) = uniform_buffer_and_bind(
            device,
            &uniform_layout,
            "machi-fx-steam-uniform",
            std::mem::size_of::<SteamUniforms>(),
        );
        let (cone_uniform, cone_bind) = uniform_buffer_and_bind(
            device,
            &uniform_layout,
            "machi-fx-cone-uniform",
            std::mem::size_of::<LightConeUniforms>(),
        );
        let quad_vertices = buffer_from(device, "machi-fx-quad-vertices", &QUAD_VERTICES, wgpu::BufferUsages::VERTEX);
        let quad_indices = buffer_from(device, "machi-fx-quad-indices", &QUAD_INDICES, wgpu::BufferUsages::INDEX);

        MachiFxRenderer {
            weather,
            steam,
            light_cones,
            weather_uniform,
            weather_bind,
            steam_uniform,
            steam_bind,
            cone_uniform,
            cone_bind,
            quad_vertices,
            quad_indices,
        }
    }

    /// Upload this frame's uniforms and compute visibility. Geometry is immutable; intensity only
    /// changes uniform density/amount fields, as in the original `MachiWeather.update`.
    pub fn prepare(
        &self,
        queue: &wgpu::Queue,
        geometry: &MachiFxGeometry,
        camera: &CameraFrame,
        input: FxFrameInput,
    ) -> PreparedFxFrame {
        let (weather_uniform, weather_update) = pack_weather_uniform(
            camera,
            &geometry.shared,
            geometry.wind,
            input.weather,
            input.colors,
            geometry.glint_positions,
            geometry.base_glint_radii,
        );
        queue.write_buffer(&self.weather_uniform, 0, bytemuck::bytes_of(&weather_uniform));
        let steam_uniform = pack_steam_uniform(camera, input.weather.time, input.steam_wind, input.steam_color);
        queue.write_buffer(&self.steam_uniform, 0, bytemuck::bytes_of(&steam_uniform));
        let cone_uniform = pack_light_cone_uniform(camera, input.weather.time, input.cone_level, input.cone_color);
        queue.write_buffer(&self.cone_uniform, 0, bytemuck::bytes_of(&cone_uniform));
        PreparedFxFrame {
            weather: weather_update,
            steam_visible: geometry.steam_count > 0,
            light_cones_visible: input.cone_level > 0.001 && geometry.cone_index_count > 0,
        }
    }

    /// Record all visible effects after the mesh pass. Color and depth are Load/Load; rain,
    /// splashes and drips are additive, snow uses normal alpha, steam/cones are additive.
    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        geometry: &MachiFxGeometry,
        frame: &PreparedFxFrame,
    ) {
        if !frame.any_visible(geometry) {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("machi-fx-pass"),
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

        if frame.weather.splash_visible && geometry.splash_count > 0 {
            pass.set_pipeline(&self.weather.splash);
            pass.set_bind_group(0, &self.weather_bind, &[]);
            pass.set_vertex_buffer(0, self.quad_vertices.slice(..));
            pass.set_vertex_buffer(1, geometry.splash.slice(..));
            pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..QUAD_INDICES.len() as u32, 0, 0..geometry.splash_count);
        }
        if frame.weather.rain_visible && geometry.rain_vertices > 0 {
            pass.set_pipeline(&self.weather.rain);
            pass.set_bind_group(0, &self.weather_bind, &[]);
            pass.set_vertex_buffer(0, geometry.rain.slice(..));
            pass.draw(0..geometry.rain_vertices, 0..1);
        }
        if frame.weather.drips_visible && geometry.drip_count > 0 {
            pass.set_pipeline(&self.weather.drips);
            pass.set_bind_group(0, &self.weather_bind, &[]);
            pass.set_vertex_buffer(0, self.quad_vertices.slice(..));
            pass.set_vertex_buffer(1, geometry.drips.slice(..));
            pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..QUAD_INDICES.len() as u32, 0, 0..geometry.drip_count);
        }
        if frame.weather.snow_visible && geometry.snow_count > 0 {
            pass.set_pipeline(&self.weather.snow);
            pass.set_bind_group(0, &self.weather_bind, &[]);
            pass.set_vertex_buffer(0, self.quad_vertices.slice(..));
            pass.set_vertex_buffer(1, geometry.snow.slice(..));
            pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..QUAD_INDICES.len() as u32, 0, 0..geometry.snow_count);
        }
        drop(pass);

        // Cones and steam use 160-byte uniforms rather than the 416-byte weather block. Keep
        // them in a follow-up Load/Load pass so no weather draw can ever observe the smaller
        // binding during wgpu's late uniform-size validation; the visual ordering is unchanged.
        if frame.light_cones_visible || (frame.steam_visible && geometry.steam_count > 0) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("machi-fx-atmosphere-pass"),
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
            if frame.light_cones_visible {
                pass.set_pipeline(&self.light_cones);
                pass.set_bind_group(0, &self.cone_bind, &[]);
                pass.set_vertex_buffer(0, geometry.cone_vertices.slice(..));
                pass.set_index_buffer(geometry.cone_indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.cone_index_count, 0, 0..1);
            }
            if frame.steam_visible && geometry.steam_count > 0 {
                pass.set_pipeline(&self.steam);
                pass.set_bind_group(0, &self.steam_bind, &[]);
                pass.set_vertex_buffer(0, self.quad_vertices.slice(..));
                pass.set_vertex_buffer(1, geometry.steam.slice(..));
                pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..QUAD_INDICES.len() as u32, 0, 0..geometry.steam_count);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::camera::{DEG, MachiView, Vec3};
    use crate::styles::machi::fx::light_cones::cone_geometry;
    use crate::styles::machi::fx::steam::steam_color;
    use crate::styles::machi::fx::weather::{Drip, Glint, Roof, WeatherPalette, sync_weather_colors};
    use crate::styles::machi::gpu::{DepthTarget, GeometryStore, MeshRenderer};
    use crate::styles::machi::gpu_camera::camera_frame;
    use crate::styles::machi::gpu_light::LocalLight;
    use crate::styles::machi::gpu_mesh::{MaterialFrame, MeshScene};
    use crate::styles::machi::materials::{ColorBlend, GlowLevels};
    use crate::styles::machi::mesh_ir::{MaterialRef, Node, Primitive, box_at, cylinder_at};
    use crate::styles::machi::palette::{PaletteTheme, resolve_palette};
    use crate::styles::machi::sheen::{GLOSS_GROUND, gloss_at, gloss_for};

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }

    fn test_layout() -> WeatherLayout {
        WeatherLayout {
            half: 4.0,
            ground_y: 0.02,
            roofs: vec![
                Roof { x0: -2.55, z0: -1.8, x1: -1.05, z1: -0.6, y: 2.4 },
                Roof { x0: 0.0, z0: -1.9, x1: 1.2, z1: -0.9, y: 1.5 },
            ],
            drips: vec![
                Drip { x: -1.02, z: -1.2, from: 2.35, to: 0.02, period: 1.1, phase: 0.1 },
                Drip { x: -1.8, z: -0.57, from: 2.35, to: 0.02, period: 1.7, phase: 0.55 },
            ],
            glints: vec![Glint { position: [2.4, 3.0, 0.7], radius: 1.5 }],
            wind_yaw: 0.55,
            wind_slant: 0.24,
        }
    }

    fn test_camera() -> CameraFrame {
        let points = vec![
            Vec3 { x: -4.2, y: 0.0, z: -3.0 },
            Vec3 { x: 4.2, y: 0.0, z: 3.0 },
            Vec3 { x: -3.5, y: 4.0, z: 0.0 },
            Vec3 { x: 3.5, y: 4.0, z: 0.0 },
        ];
        let home = MachiView { azimuth: 38.0 * DEG, elevation: 30.0 * DEG, zoom: 1.35 };
        camera_frame(&points, home, home, 4.0 / 3.0, 0.0, 0.0)
    }

    #[test]
    fn uniform_and_vertex_layouts_are_vec4_aligned() {
        assert_eq!(std::mem::size_of::<WeatherUniforms>(), 26 * 16);
        assert_eq!(std::mem::size_of::<WeatherUniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<SteamUniforms>(), 10 * 16);
        assert_eq!(std::mem::size_of::<LightConeUniforms>(), 10 * 16);
        assert_eq!(std::mem::size_of::<QuadVertex>(), 16);
        assert_eq!(std::mem::size_of::<RainVertex>(), 32);
        assert_eq!(std::mem::size_of::<SeedInstance>(), 16);
        assert_eq!(std::mem::size_of::<DripInstance>(), 32);
        assert_eq!(std::mem::size_of::<SteamInstance>(), 32);
        assert_eq!(std::mem::size_of::<ConeVertex>(), 36);
    }

    #[test]
    fn weather_geometry_packs_exact_vertex_and_instance_data() {
        let layout = test_layout();
        let counts = WeatherCounts { rain: 4, splash: 3, snow: 5 };
        let mut rng = Rng::from_str("pack-weather");
        let data = generate_weather_geometry(&layout, counts, &mut rng);
        let rain = pack_rain_vertices(&data);
        assert_eq!(rain.len(), 8);
        assert_eq!(rain.iter().map(|v| v.end_factor).collect::<Vec<_>>(), vec![0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0]);
        assert_eq!(rain[0].seed, rain[1].seed, "both line endpoints carry the same seed");
        assert_eq!(pack_seed_instances(&data.splash_seeds).len(), 3);
        assert_eq!(pack_seed_instances(&data.snow_seeds).len(), 5);
        let drips = pack_drip_instances(&data);
        assert_eq!(drips.len(), 2);
        assert_eq!(drips[0].drip, [-1.02, -1.2, 2.35, 0.02]);
        assert_eq!(drips[0].timing, [1.1, 0.1]);

        let steam =
            pack_steam_instances(&[SteamSource { position: [1.0, 2.0, 3.0], puffs: 4, period: 2.5, size: 0.5 }]);
        assert_eq!(steam.len(), 4);
        assert_eq!(steam[0].source, [1.0, 2.0, 3.0, 2.5]);
        assert_eq!(steam[1].seed[0], 0.25);

        let cone = cone_geometry(LightCone { apex: [0.0, 3.0, 0.0], target: [0.0, 0.0, 0.0], radius: 1.0, gain: 0.8 });
        let vertices = pack_cone_vertices(&cone);
        assert_eq!(vertices.len(), cone.positions.len());
        assert_eq!(vertices[0].gain, 0.8);
        assert_eq!(vertices[0].uv[1], 1.0);
    }

    #[test]
    fn weather_uniform_packing_matches_update_logic_and_roof_layout() {
        let layout = test_layout();
        let shared = pack_shared_ground(&layout);
        let wind = wind_vector(layout.wind_yaw, layout.wind_slant);
        let frame = WeatherFrame { time: 12.0, rain: 0.5, snow: 0.5, wetness: 0.5, glint: 0.4, pixels_per_unit: 91.0 };
        let colors = sync_weather_colors(WeatherPalette {
            sky_bottom: [0.2, 0.3, 0.4],
            street_light: [1.0, 0.8, 0.5],
            interior_light: [1.0, 0.5, 0.2],
            hemi_sky: [0.1, 0.2, 0.5],
        });
        let positions = layout_glint_positions(&layout);
        let radii = glint_radii(&layout.glints);
        let (uniform, update) = pack_weather_uniform(&test_camera(), &shared, wind, frame, colors, positions, radii);
        close(update.rain_density as f64, 0.675);
        close(update.splash_density as f64, 0.65);
        close(update.drip_amount as f64, 0.6);
        close(update.snow_density as f64, 0.425);
        assert!(update.rain_visible && update.splash_visible && update.drips_visible && update.snow_visible);
        assert_eq!(uniform.time_wind[0], 12.0);
        assert_eq!(uniform.time_wind[1], wind[0] as f32);
        assert_eq!(uniform.ground_density, [0.02, 4.0, 0.675, 0.65]);
        assert_eq!(uniform.rain_params, [0.42, 11.0, 0.3, 0.425]);
        assert_eq!(uniform.splash_params[0], 1.6);
        assert_eq!(uniform.splash_params[1], 91.0);
        assert_eq!(uniform.splash_params[2], 0.6);
        assert_eq!(uniform.roofs[0], [-2.55, -1.8, -1.05, -0.6]);
        assert_eq!(uniform.roof_y[0], 2.4);
        assert_eq!(uniform.roof_y[2], -100.0);
        assert_eq!(uniform.glints[0][0..3], [2.4, 3.0, 0.7]);
        close(uniform.glints[0][3] as f64, 0.6);
        assert_eq!(uniform.glints[1][3], 0.001);
        assert_eq!(uniform.rain_color[0], colors.rain[0] as f32);
    }

    #[test]
    fn steam_and_light_cone_uniforms_preserve_logic_scaling() {
        let camera = test_camera();
        let steam = pack_steam_uniform(&camera, 4.0, [0.1, -0.2], [0.3, 0.4, 0.5]);
        assert_eq!(steam.time_wind, [4.0, 0.1, -0.2, 0.0]);
        assert_eq!(steam.color[2], 0.5);
        let cones = pack_light_cone_uniform(&camera, 2.0, 0.8, [1.0, 0.5, 0.25]);
        assert_eq!(cones.time_level[0], 2.0);
        close(cones.time_level[1] as f64, 0.44);
        assert_eq!(cones.color[0], 1.0);
    }

    #[test]
    fn mesh_renderer_already_wires_wetness_into_material_gloss() {
        let theme = PaletteTheme {
            background: "#09090b".into(),
            primary: "#f4f4f5".into(),
            accent: "#ff6600".into(),
            secondary: "#71717a".into(),
            word_colors: vec![],
        };
        let palette = resolve_palette(&theme, "1");
        let blend = ColorBlend::new(&palette, &[]);
        let scene = MeshScene::new(Node::mesh(
            Primitive::Plane { width: 2.0, depth: 2.0 },
            MaterialRef::Toon("asphalt".to_string()),
            "ground",
        ));
        let dry = MaterialFrame { blend: &blend, glows: None, overrides: &[], wetness: 0.0 };
        let wet = MaterialFrame { blend: &blend, glows: None, overrides: &[], wetness: 1.0 };
        let dry_gloss = scene.collect(&dry).instances[0].params[1];
        let wet_gloss = scene.collect(&wet).instances[0].params[1];
        assert_eq!(gloss_for("asphalt"), GLOSS_GROUND);
        close(dry_gloss as f64, gloss_at(GLOSS_GROUND, 0.0));
        close(wet_gloss as f64, gloss_at(GLOSS_GROUND, 1.0));
        assert!(wet_gloss > dry_gloss + 0.5, "wet asphalt receives the strong gloss lobe");
    }

    // ——— Visual harness: mesh pass followed by this fx pass into one depth target ——————————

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

    struct RenderedImage {
        data: Vec<u8>,
        width: u32,
        height: u32,
    }

    impl RenderedImage {
        fn count_lit(&self, threshold: u8) -> usize {
            self.data.chunks_exact(4).filter(|px| px[0].max(px[1]).max(px[2]) > threshold).count()
        }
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

    fn visual_scene() -> Node {
        let toon = |key: &str| MaterialRef::Toon(key.to_string());
        let glow = |role: &str| MaterialRef::Glow(role.to_string());
        Node::group(
            "weather-visual",
            vec![
                Node::mesh(Primitive::Plane { width: 8.4, depth: 6.2 }, toon("asphalt"), "Ground").at(0.0, 0.0, 0.0),
                box_at(toon("concrete"), [1.5, 2.4, 1.2], [-1.8, 0.0, -1.2], 0.04, "NorthShop"),
                box_at(toon("plinthMid"), [1.2, 1.5, 1.0], [0.6, 0.0, -1.4], 0.04, "SmallShop"),
                box_at(toon("metal"), [0.55, 0.22, 0.45], [-0.6, 0.0, 1.45], 0.02, "SteamVent"),
                cylinder_at(toon("pole"), 0.04, 3.0, [2.4, 0.0, 0.7], 10, "LampPole"),
                Node::mesh(Primitive::Sphere { radius: 0.16, segments: 12 }, glow("streetLight"), "LampHead")
                    .at(2.4, 3.05, 0.7),
                Node::mesh(Primitive::Panel { width: 1.25, height: 0.55 }, glow("neon"), "ShopSign")
                    .at(-1.8, 1.55, -0.56),
            ],
        )
    }

    fn visual_light_rig() -> super::super::gpu_light::LightRig {
        let mut rig = super::super::gpu_light::LightRig::default();
        rig.wetness = 1.0;
        rig.lights.push(LocalLight::point([2.4, 2.85, 0.7], [1.0, 0.48, 0.2], 8.0, 7.5));
        rig.lights.push(LocalLight::point([-1.8, 1.5, -0.3], [0.3, 0.7, 1.0], 3.0, 5.0));
        rig
    }

    fn color64(color: [f32; 3]) -> [f64; 3] {
        [color[0] as f64, color[1] as f64, color[2] as f64]
    }

    fn visual_frame_input(blend: &ColorBlend) -> FxFrameInput {
        let sky_bottom = color64(blend.get("skyBottom"));
        let palette = WeatherPalette {
            sky_bottom,
            street_light: color64(blend.get("streetLight")),
            interior_light: color64(blend.get("interiorLight")),
            hemi_sky: color64(blend.get("hemiSky")),
        };
        FxFrameInput {
            weather: WeatherFrame {
                time: 3.35,
                rain: 0.85,
                snow: 0.65,
                wetness: 1.0,
                glint: 1.0,
                pixels_per_unit: 82.0,
            },
            colors: sync_weather_colors(palette),
            steam_wind: [0.025, -0.018],
            steam_color: steam_color(sky_bottom),
            cone_color: color64(blend.get("streetLight")),
            cone_level: 1.0,
        }
    }

    fn visual_steam_sources() -> Vec<SteamSource> {
        vec![
            SteamSource { position: [-0.6, 0.22, 1.45], puffs: 6, period: 3.2, size: 0.48 },
            SteamSource { position: [0.6, 1.52, -1.4], puffs: 4, period: 2.7, size: 0.36 },
        ]
    }

    fn visual_light_cones() -> Vec<LightCone> {
        vec![LightCone { apex: [2.4, 2.95, 0.7], target: [2.25, 0.02, 0.75], radius: 1.15, gain: 1.2 }]
    }

    fn render_visual(
        scene: &MeshScene,
        materials: &MaterialFrame<'_>,
        width: u32,
        height: u32,
        include_fx: bool,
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
        let rig = visual_light_rig();
        let frame = renderer.prepare(device, queue, scene, &camera, &rig, materials);

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("machi-fx-test-target"),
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

        if include_fx {
            let layout = test_layout();
            let mut rng = Rng::from_str("machi-fx-visual");
            let fx_geometry = MachiFxGeometry::new(
                device,
                &layout,
                WeatherCounts { rain: 1100, splash: 260, snow: 850 },
                &mut rng,
                &visual_steam_sources(),
                &visual_light_cones(),
            );
            let fx_renderer = MachiFxRenderer::new(device, format);
            let fx_frame = fx_renderer.prepare(queue, &fx_geometry, &camera, visual_frame_input(materials.blend));
            fx_renderer.render(&mut encoder, &target, depth_target.view(), &fx_geometry, &fx_frame);
        }

        let bytes_per_row = width * 4;
        let padded = (bytes_per_row + 255) / 256 * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-fx-readback"),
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

    fn changed_pixels(base: &RenderedImage, fx: &RenderedImage, threshold: u8) -> usize {
        base.data
            .chunks_exact(4)
            .zip(fx.data.chunks_exact(4))
            .filter(|(a, b)| (0..3).any(|channel| (a[channel] as i32 - b[channel] as i32).abs() > threshold as i32))
            .count()
    }

    fn brighter_pixels(base: &RenderedImage, fx: &RenderedImage, threshold: u8) -> usize {
        base.data
            .chunks_exact(4)
            .zip(fx.data.chunks_exact(4))
            .filter(|(a, b)| (0..3).any(|channel| b[channel] as i32 > a[channel] as i32 + threshold as i32))
            .count()
    }

    #[test]
    fn weather_fx_render_over_the_mesh_depth_pass_and_save_png() {
        let _gpu_serial = crate::gpu_test_lock();
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let glows = GlowLevels::new();
        let materials = MaterialFrame { blend: &blend, glows: Some(&glows), overrides: &[], wetness: 1.0 };
        let scene = MeshScene::new(visual_scene());
        let Some(base) = render_visual(&scene, &materials, 640, 480, false) else { return };
        let Some(fx) = render_visual(&scene, &materials, 640, 480, true) else { return };
        save_png(&base, "weather-base.png");
        save_png(&fx, "weather-rain-snow-steam-cones.png");
        assert!(base.count_lit(45) > 25_000, "the mesh miniature itself is visible");
        let changed = changed_pixels(&base, &fx, 5);
        let brighter = brighter_pixels(&base, &fx, 8);
        assert!(changed > 1_200, "weather changes substantial screen area: {changed} px");
        assert!(brighter > 700, "additive rain/steam/cones brighten the scene: {brighter} px");
    }
}
