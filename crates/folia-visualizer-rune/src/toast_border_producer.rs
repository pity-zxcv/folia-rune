//! The automix transition progress border on the now-playing toast card —
//! a rune [`VisualProducer`] port of `PulsingBorderProgress` /
//! `NowPlayingToastTransitionBorder.tsx`. The WGSL shader is the verified
//! port in `folia-visualizer/shaders/toast_border.wgsl`; this producer is
//! only the GPU plumbing: uniforms built exactly as upstream's
//! `buildProgressBorderUniforms` + the toast's own TUNING override, rendered
//! straight into the effect slot scissored to the card-plus-glow box.
//!
//! Upstream z-order: the stroke sits centered ON the card edge and the card
//! background covers its inner half — the slot element must be emitted
//! before the card content in painter order (done in now_playing.rs).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_shell_rune::compositor::VisualProducer;
use folia_shell_rune::shared::ShellShared;
use rune::compose::Frame;
use rune::render::EffectSite;
use rune::wgpu;

/// The toast border's effect mark — 4 is free (1 visualizer, 2 cinema/
/// karaoke, 3 backgrounds).
pub const MARK_TOAST_BORDER: u32 = 4;

/// One frame of host input for the border, resolved from the cue and theme.
pub struct ToastBorderInput {
    /// Blend progress 0..1 — the blend clock 1:1, linearly advanced upstream.
    pub progress: f32,
    /// Spot colors: the accent plus its two spread neighbors, rgba linear.
    pub colors: [[f32; 4]; 3],
    /// The base (completed arc) color — the accent itself upstream.
    pub base: [f32; 4],
    /// Track color: white on the dark port host.
    pub track: [f32; 4],
    /// Reduced motion for the transition overlay: speed/pulse/smoke zero.
    pub calm: bool,
    /// The enter/exit envelope alpha, upstream's 0.45s easeOut / 0.5s fade.
    pub opacity: f32,
    /// Wall-clock seconds the shader's own time accumulator starts from —
    /// the upstream rAF clock is continuous across mounts, so the port
    /// keeps one producer-side clock rather than restarting per cue.
    pub now_seconds: f32,
}

/// State the shell exposes to the border producer. `None` unpaints the slot.
pub trait ToastBorderHostState: Send + 'static {
    fn toast_border_input(&mut self) -> Option<ToastBorderInput>;
}

// Upstream DEFAULT_BORDER_TUNING with the toast's TUNING override applied:
// thickness 0.032, intensity 0.3, bloom 0.45, head 0.5, base 0.72, track 0.2;
// the rest are the probe defaults.
const SPEED: f32 = 1.0;
const THICKNESS: f32 = 0.032;
const SOFTNESS: f32 = 0.7;
const INTENSITY: f32 = 0.3;
const BLOOM: f32 = 0.45;
const SPOTS: f32 = 3.0;
const SPOT_SIZE: f32 = 0.35;
const PULSE: f32 = 0.25;
const SMOKE: f32 = 0.55;
const FADE: f32 = 0.02;
const HEAD: f32 = 0.5;
const BASE_OPACITY: f32 = 0.72;
const TRACK_OPACITY: f32 = 0.2;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    resolution_time: [f32; 4],
    color_back: [f32; 4],
    color_track: [f32; 4],
    color_base: [f32; 4],
    colors: [[f32; 4]; 5],
    shape0: [f32; 4],
    shape1: [f32; 4],
    shape2: [f32; 4],
    shape3: [f32; 4],
    // Vertex side: slot rect in physical px + frame size physical px.
    rect_frame: [f32; 4],
    rect_slot: [f32; 4],
}

struct GpuState {
    key: u64,
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    bind: wgpu::BindGroup,
    noise: wgpu::Texture,
    noise_pixels: image::RgbaImage,
    noise_uploaded: bool,
}

pub struct ToastBorderProducer {
    mark: u32,
    gpu: Option<GpuState>,
    /// The continuous shader clock — upstream's rAF time never resets.
    start: Option<std::time::Instant>,
    animating: AtomicBool,
}

impl ToastBorderProducer {
    pub fn new(mark: u32) -> Self {
        Self { mark, gpu: None, start: None, animating: AtomicBool::new(true) }
    }

    pub fn shell() -> Self {
        Self::new(MARK_TOAST_BORDER)
    }

    fn gpu_state(&mut self, device: &wgpu::Device, key: u64, format: wgpu::TextureFormat) -> &mut GpuState {
        if self.gpu.as_ref().is_none_or(|gpu| gpu.key != key) {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-toast-border"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../../folia-visualizer/shaders/toast_border.wgsl").into(),
                ),
            });
            let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("folia-toast-border-uniforms"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            // The exact paper-design noise texture (128x128 palette png).
            let png = include_bytes!("../assets/paper_noise.png");
            let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
                .expect("paper noise png decodes")
                .to_rgba8();
            let noise = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("folia-toast-border-noise"),
                size: wgpu::Extent3d { width: 128, height: 128, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let noise_view = noise.create_view(&wgpu::TextureViewDescriptor::default());
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("folia-toast-border-noise"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("folia-toast-border"),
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
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("folia-toast-border"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&noise_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-toast-border"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-toast-border"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        // Premultiplied-alpha compositing, exactly what the
                        // upstream premultipliedAlpha canvas produces.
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
            });
            let gpu = GpuState { key, pipeline, uniform_buf, bind, noise, noise_pixels: image, noise_uploaded: false };
            self.gpu = Some(gpu);
        }
        self.gpu.as_mut().expect("gpu state initialized")
    }
}

impl<S> VisualProducer<S> for ToastBorderProducer
where
    S: ToastBorderHostState,
{
    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
    }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {
        self.animating.store(false, Ordering::Release);
        let Some((rect, scale, slot_opacity)) =
            frame.rt.effect_slot(self.mark).map(|slot| (slot.rect, slot.scale.max(0.001), slot.opacity.clamp(0.0, 1.0)))
        else {
            return;
        };
        if rect[2] < 1.0 || rect[3] < 1.0 || slot_opacity <= 0.0 {
            return;
        }
        let Some(input) = frame.rt.state.toast_border_input() else { return };
        let opacity = slot_opacity * input.opacity;
        if opacity <= 0.002 {
            return;
        }
        self.animating.store(true, Ordering::Release);

        // The shader clock: continuous across cues, as upstream's rAF time.
        let start = self.start.get_or_insert_with(std::time::Instant::now);
        let now_seconds = start.elapsed().as_secs_f32();

        let width = rect[2];
        let height = rect[3];
        // Upstream pad is 22css px around the card; the slot IS the canvas,
        // so marginX/Y map the pad into canvas fractions in css px.
        let pad_css = 22.0f32;
        let margin_x = pad_css / (width / scale);
        let margin_y = pad_css / (height / scale);
        // The stroke path: roundness = radiusPx / strokeHalfSpan; the card is
        // rounded-full, so radiusPx = span and roundness is 1 upstream
        // (cornerRadius = cardRadius + 0 = full pill radius; span = min/2 - pad).
        let stroke_half_span = ((width.min(height) / scale) / 2.0 - pad_css).max(1.0);
        let card_radius = (height / scale) / 2.0 - pad_css;
        let roundness = (card_radius / stroke_half_span).clamp(0.0, 1.0);

        let (pulse, smoke, speed_time) = if input.calm { (0.0, 0.0, 0.0) } else { (PULSE, SMOKE, now_seconds * SPEED) };
        // calm stops the shader clock upstream (speed 0 freezes u_time); the
        // port passes a frozen time rather than zeroing the uniforms.
        let time = if input.calm { 0.0 } else { speed_time };

        let mut colors = [[0.0f32; 4]; 5];
        colors[..3].copy_from_slice(&input.colors);
        let uniforms = Uniforms {
            resolution_time: [width, height, time, scale],
            color_back: [0.0, 0.0, 0.0, 0.0],
            color_track: [input.track[0], input.track[1], input.track[2], input.track[3] * TRACK_OPACITY],
            color_base: [input.base[0], input.base[1], input.base[2], input.base[3] * BASE_OPACITY],
            colors,
            shape0: [3.0, roundness, THICKNESS, SOFTNESS],
            shape1: [INTENSITY, BLOOM, SPOT_SIZE, SPOTS],
            shape2: [pulse, smoke, 0.0, input.progress],
            shape3: [FADE, HEAD, margin_x, margin_y],
            rect_frame: [frame.size.0 as f32, frame.size.1 as f32, opacity, 0.0],
            rect_slot: rect,
        };
        let key = frame.device_key().as_u64();
        let gpu = self.gpu_state(frame.device, key, frame.format);
        frame.queue.write_buffer(&gpu.uniform_buf, 0, bytemuck::bytes_of(&uniforms));
        if !gpu.noise_uploaded {
            frame.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &gpu.noise,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &gpu.noise_pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(128 * 4),
                    rows_per_image: Some(128),
                },
                wgpu::Extent3d { width: 128, height: 128, depth_or_array_layers: 1 },
            );
            gpu.noise_uploaded = true;
        }
    }

    fn draw_effect(&mut self, pass: &mut wgpu::RenderPass<'_>, site: &EffectSite<'_>, _device: &wgpu::Device) {
        if site.mark != self.mark {
            return;
        }
        let Some(gpu) = &self.gpu else { return };
        pass.set_scissor_rect(site.scissor[0], site.scissor[1], site.scissor[2], site.scissor[3]);
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, &gpu.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn toast_border_wgsl_parses() {
        if let Err(err) = naga::front::wgsl::parse_str(include_str!("../../folia-visualizer/shaders/toast_border.wgsl")) {
            panic!("toast border WGSL: {err:?}");
        }
    }
}
