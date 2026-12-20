//! The cinema as a rune [`VisualProducer`]: the 3D scene renders into a private
//! target inside the frame encoder (`prepare`), then composites into its effect
//! slot in painter order (`draw_effect`) with premultiplied-alpha blending so the
//! screen hole lets the lyric surface underneath show through.
//!
//! The producer owns the scene state machine and the reels; the host supplies
//! per-frame playback/audio/lighting inputs through [`CinemaHostState`]. The
//! cinematic camera rig (seat viewpoints, director shots, drag head-turn) is
//! host-driven: `CinemaInput` carries the eye/target/fov of the frame.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_shell_rune::compositor::VisualProducer;
use folia_shell_rune::shared::ShellShared;
use folia_ui_rune::cinema_render::{self, CinemaFrame, CinemaGpu, Reel};
use folia_ui_rune::cinema_scene::{self, CinemaSceneState, FrameInput};
use folia_ui_rune::scene_camera::{self, Head, Viewpoint};
use rune::compose::Frame;
use rune::render::EffectSite;
use rune::wgpu;

/// Default `El::effect` mark the shell reserves for the cinema scene. It must
/// sit below the lyric visualizer slot in painter order: the lyrics draw over
/// the see-through screen hole.
pub const MARK_CINEMA: u32 = 2;

/// A decoded cover handed to the cinema when the track changes.
pub struct CoverFrame {
    pub width: u32,
    pub height: u32,
    /// RGBA8 row-major.
    pub pixels: Vec<u8>,
    /// Third lights from `cinema_reel::third_colors` on the 24x8 sample.
    pub colors: [[f64; 3]; 3],
}

/// One frame of host input for the cinema.
pub struct CinemaInput {
    /// This frame's head-turn drag in radians (yaw, pitch), as ctx.input.look() resolves
    /// it — zero when the user is not dragging. The camera itself is the seat rig:
    /// it never moves by itself in the cinema.
    pub look_drag: (f64, f64),
    /// The user's chosen seat id (`R<row>-<number>`); None falls back to the preferred.
    pub seat: Option<String>,
    pub running: bool,
    /// Audio power/bass, each 0..1 (calm mode zeroes them upstream).
    pub power: f64,
    pub bass: f64,
    pub lights_up: bool,
    pub still: bool,
    pub curtains_on_pause: bool,
    /// Cove strip colour, linear.
    pub cove: [f64; 3],
    /// A new cover when the track changed; the change-over animation runs over
    /// the next `REEL_SECONDS`.
    pub cover: Option<CoverFrame>,
    /// The quality preset's resolution multiplier — upstream `ctx.quality.get('dpr')`
    /// fed to `renderer.setPixelRatio` (threeStage.ts l51-52). The manifest presets
    /// are always numeric: low 1.0, medium 1.25, high 1.5 (entry.ts), so the
    /// devicePixelRatio fallback never applies to the cinema.
    pub quality_dpr: f64,
}

/// State the shell exposes to the cinema producer.
pub trait CinemaHostState: Send + 'static {
    /// The cinema input for the current frame; `None` leaves the slot unpainted.
    fn cinema_input(&mut self) -> Option<CinemaInput>;

    /// Whether the cinema needs continuous frames.
    fn cinema_animating(&self) -> bool {
        true
    }
}

/// Visual producer rendering the cinema scene into one rune effect slot.
pub struct CinemaProducer {
    mark: u32,
    gpu: Option<GpuState>,
    scene: CinemaSceneState,
    head: Head,
    seats: Vec<Viewpoint>,
    last_frame: Option<std::time::Instant>,
    animating: AtomicBool,
    /// The surface channel the warped lyric/background producers read — the
    /// quad is published here every frame in window device pixels.
    surface: Arc<folia_shell_rune::warp::SurfaceShared>,
}

struct GpuState {
    key: u64,
    format: wgpu::TextureFormat,
    cinema: CinemaGpu,
    reel_a: Reel,
    reel_b: Reel,
    target: Option<Target>,
    layout: Option<Arc<wgpu::BindGroupLayout>>,
    blit: BlitGpu,
}

impl CinemaProducer {
    /// Creates a producer for `mark` (`MARK_CINEMA` in the production shell).
    pub fn new(mark: u32, surface: Arc<folia_shell_rune::warp::SurfaceShared>) -> Self {
        Self {
            mark,
            gpu: None,
            scene: CinemaSceneState::new(),
            head: Head::default(),
            seats: scene_camera::cinema_seats(),
            last_frame: None,
            animating: AtomicBool::new(true),
            surface,
        }
    }

    /// Creates a producer for the shell's default cinema mark.
    pub fn shell(surface: Arc<folia_shell_rune::warp::SurfaceShared>) -> Self {
        Self::new(MARK_CINEMA, surface)
    }

    /// The scene state machine (tests inspect curtain poses and timings here).
    pub fn scene(&self) -> &CinemaSceneState {
        &self.scene
    }

    /// The shared surface channel: clone before the producer moves into the
    /// compositor. Equivalent of the runtime's per-frame
    /// `surfaces.place('screen', shutter > 0 ? projectQuad(SCREEN_CORNERS) : null)`.
    pub fn surface_handle(&self) -> Arc<folia_shell_rune::warp::SurfaceShared> {
        self.surface.clone()
    }

    fn gpu_state(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, key: u64, format: wgpu::TextureFormat) -> &mut GpuState {
        if self.gpu.as_ref().is_none_or(|gpu| gpu.key != key || gpu.format != format) {
            // Reels re-seed as the leader on a fresh device.
            let cinema = CinemaGpu::new(device, queue, format);
            let reel_a = cinema_render::leader_reel(device, queue);
            let reel_b = cinema_render::leader_reel(device, queue);
            self.gpu = Some(GpuState {
                key,
                format,
                cinema,
                reel_a,
                reel_b,
                target: None,
                layout: None,
                blit: BlitGpu::default(),
            });
        }
        self.gpu.as_mut().expect("gpu state initialized")
    }
}

impl Default for CinemaProducer {
    fn default() -> Self {
        Self::shell(std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default()))
    }
}

impl<S> VisualProducer<S> for CinemaProducer
where
    S: CinemaHostState,
{
    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
    }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {
        self.animating.store(frame.rt.state.cinema_animating(), Ordering::Release);
        let Some((rect, _scale, opacity)) = frame
            .rt
            .effect_slot(self.mark)
            .map(|slot| (slot.rect, slot.scale.max(0.001), slot.opacity.clamp(0.0, 1.0)))
        else {
            return;
        };
        let Some(input) = frame.rt.state.cinema_input() else {
            // The scene is not selected: nothing places the surface — the same
            // null upstream's host treats as hidden.
            self.surface.active.store(false, Ordering::Release);
            *self.surface.quad.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            return;
        };
        // Content producers read this next frame — they all switch together,
        // one frame after the hall itself, which the activation edge tolerates.
        self.surface.active.store(true, Ordering::Release);
        // The hall renders at the quality preset's resolution — the composite blit
        // samples the texture back onto the logical rect, exactly how the upstream
        // canvas at dpr-scaled resolution is CSS-sized to the window.
        let dpr = input.quality_dpr.max(0.1);
        let width = (rect[2] * dpr as f32).round().max(1.0) as u32;
        let height = (rect[3] * dpr as f32).round().max(1.0) as u32;
        let key = frame.device_key().as_u64();

        // Frame dt from wall time, clamped like the runtime's rAF delta.
        let now = std::time::Instant::now();
        let dt = self
            .last_frame
            .map(|last| (now - last).as_secs_f64().min(0.1))
            .unwrap_or(1.0 / 60.0);
        self.last_frame = Some(now);

        // The runtime's per-frame camera order: turnHead (drag), then the viewpoint rig
        // aims the camera from the seat — this runs before the hall frame computation,
        // exactly as in cinemaRuntime.
        scene_camera::turn_head(&mut self.head, input.look_drag.0, input.look_drag.1);
        let Some(seat) = scene_camera::viewpoint_seat(&self.seats, input.seat.as_deref()) else { return };
        let eye = seat.eye;
        let look_at = seat.look_at;
        let aspect = width as f64 / height as f64;
        let fov = folia_ui_rune::cinema_reel::fit_fov(aspect);

        // Scene state machine: one step per frame, exactly the runtime's order.
        let scene_input = FrameInput {
            dt,
            running: input.running,
            power: input.power,
            bass: input.bass,
            lights_up: input.lights_up,
            still: input.still,
            curtains_on_pause: input.curtains_on_pause,
            cove: input.cove,
            camera_position: eye,
            camera_fov_deg: fov,
            buffer_height: height as f64,
        };
        let uniforms = self.scene.update(&scene_input);
        let curtains_dirty = self.scene.curtains_dirty;
        let left_pose = self.scene.left_pose;
        let right_pose = self.scene.right_pose;

        // A new cover: the light bookkeeping happens on the state machine first,
        // then the GPU change-over (the old A becomes B), exactly setReel's order.
        if let Some(cover) = &input.cover {
            self.scene.set_reel_lights(&cover.colors, true);
        }

        // fitView derived the fov above (seat half-tan 0.7 capped at 0.78); near/far
        // are the stage's 0.1/90.
        let view = scene_camera::aim_view(eye, look_at, &mut self.head);
        let proj = folia_ui_rune::cinema_primitives::mat4_perspective(fov, aspect, 0.1, 90.0);
        let view_proj = folia_ui_rune::cinema_primitives::mat4_multiply(&proj, &view);
        let camera = folia_ui_rune::cinema_render::CameraMatrices {
            view,
            view_proj,
            inv_view_proj: folia_ui_rune::cinema_primitives::mat4_invert(&view_proj),
            inv_proj: folia_ui_rune::cinema_primitives::mat4_invert(&proj),
            eye,
        };

        // surfaces.place: the screen quad in *window* device pixels, or null
        // while the shutter is down (the runtime hides the surface then). The
        // projection's pixel scaling is linear, so passing the frame size here
        // rather than the render-target size yields the window-space quad the
        // warped producers composite at — same NDC, correct units.
        {
            let quad = if uniforms.shutter > 0.0 {
                Some(folia_ui_rune::cinema_reel::project_quad(
                    &folia_ui_rune::cinema_reel::screen_corners(),
                    &view_proj,
                    frame.size.0 as f64,
                    frame.size.1 as f64,
                ))
            } else {
                None
            };
            *self.surface.quad.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = quad;
        }

        let gpu = self.gpu_state(frame.device, frame.queue, key, frame.format);
        gpu.ensure_target(frame.device, frame.format, [width, height]);

        if let Some(cover) = input.cover {
            let previous = std::mem::replace(
                &mut gpu.reel_a,
                cinema_render::upload_reel(frame.device, frame.queue, cover.width, cover.height, &cover.pixels, cover.colors),
            );
            gpu.reel_b = previous;
        }

        if curtains_dirty {
            gpu.cinema.rehang_curtains(frame.queue, left_pose, right_pose);
        }

        let cinema_frame = CinemaFrame {
            uniforms: &uniforms,
            camera: &camera,
            view: &view,
            cove: input.cove,
            exposure: 1.0,
            aspect_a: gpu.reel_a.aspect,
            aspect_b: gpu.reel_b.aspect,
            reel_a: &gpu.reel_a.view,
            reel_b: &gpu.reel_b.view,
            post: cinema_scene::PostFrame::derive(uniforms.time, uniforms.day, uniforms.focus, 0.1),
            size: [width, height],
        };
        let Some(target) = &gpu.target else { return };
        gpu.cinema
            .render(frame.device, frame.queue, frame.encoder, &target.view, &cinema_frame);
        frame.queue.write_buffer(
            &target.uniforms,
            0,
            bytemuck::bytes_of(&[
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                frame.size.0 as f32,
                frame.size.1 as f32,
                opacity,
                0.0,
            ]),
        );
    }

    fn draw_effect(&mut self, pass: &mut wgpu::RenderPass<'_>, site: &EffectSite<'_>, device: &wgpu::Device) {
        if site.mark != self.mark {
            return;
        }
        let Some(gpu) = &mut self.gpu else { return };
        gpu.blit_at(pass, device, site.format, site.scissor);
    }
}

// ---------------------------------------------------------------------------
// Private target + premultiplied blit, mirroring the visualizer producer's.
// ---------------------------------------------------------------------------

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    size: [u32; 2],
    format: wgpu::TextureFormat,
}

impl Target {
    fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-cinema-target"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })
    }

    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: [u32; 2], layout: &wgpu::BindGroupLayout) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("folia-cinema-target"),
            size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-cinema-target-uniforms"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-cinema-target-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-cinema-target-bind"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: uniforms.as_entire_binding() },
            ],
        });
        Self { texture, view, uniforms, bind, size, format }
    }
}

/// The composite blit: textured quad, premultiplied-alpha over. The cinema
/// composite already outputs premultiplied coverage alpha — the hole has alpha 0
/// there, so this blit is exactly the "see-through screen" composite.
#[derive(Default)]
struct BlitGpu {
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

const BLIT_WGSL: &str = r#"
struct Uniforms {
    rect: vec4<f32>,
    frame: vec4<f32>,
};
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> u: Uniforms;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[index];
    var out: VertexOutput;
    let px = u.rect.x + c.x * u.rect.z;
    let py = u.rect.y + c.y * u.rect.w;
    out.position = vec4<f32>(px / u.frame.x * 2.0 - 1.0, 1.0 - py / u.frame.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, in.uv);
    return vec4<f32>(c.rgb * u.frame.z, c.a * u.frame.z);
}
"#;

impl BlitGpu {
    fn blit(&mut self, pass: &mut wgpu::RenderPass<'_>, device: &wgpu::Device, format: wgpu::TextureFormat, scissor: [u32; 4], bind: &wgpu::BindGroup, bind_layout: &wgpu::BindGroupLayout) {
        let pipeline = self.pipelines.entry(format).or_insert_with(|| {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-cinema-blit"),
                source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-cinema-blit"),
                bind_group_layouts: &[Some(bind_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-cinema-blit"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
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
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        });
        pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..6, 0..1);
    }
}

impl GpuState {
    fn ensure_target(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat, size: [u32; 2]) {
        let size = [size[0].max(1), size[1].max(1)];
        if self.target.as_ref().is_some_and(|target| target.size == size && target.format == format) {
            return;
        }
        let layout = self.layout.get_or_insert_with(|| Arc::new(Target::layout(device))).clone();
        self.target = Some(Target::new(device, format, size, &layout));
    }

    fn blit_at(&mut self, pass: &mut wgpu::RenderPass<'_>, device: &wgpu::Device, format: wgpu::TextureFormat, scissor: [u32; 4]) {
        let Some(target) = &self.target else { return };
        let Some(layout) = &self.layout else { return };
        self.blit.blit(pass, device, format, scissor, &target.bind, layout);
    }
}
