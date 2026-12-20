// The wgpu post-processing chain for machi: the mesh pass renders into this chain's HDR
// (Rgba16Float) scene target with its depth attachment; then bloom (customized quarter-scale
// UnrealBloom), horizontal streaks and the tilt-shift lens pass run as fullscreen-triangle
// passes. The lens pass outputs display-ready sRGB-encoded colour into an Rgba8Unorm display
// texture (never the sRGB variant — the encode happens in-shader, so hardware must not encode
// again); an optional FXAA pass (three.js r185 exact port) or a straight copy then writes the
// output view. SMAA is deferred — it falls back to the copy path and is documented in the
// porting ledger. Bloom/streaks are never composited fullscreen: the lens pass adds them while
// sampling, with a black 1×1 substitution when a pass is off, exactly like the original.

#[path = "gpu_post_bloom.rs"]
mod bloom;
#[path = "gpu_post_lens.rs"]
mod lens;
#[path = "gpu_post_output.rs"]
mod output;
#[path = "gpu_post_streak.rs"]
mod streak;

use super::fx::lens_pass::{MachiLensSettings, configure_lens};
use super::fx::post::resolve_glow_passes;
use super::fx::post_passes::STREAK_TINT;
use super::quality::PostAA;

/// The mesh pass renders here; all post intermediates share the format (signed alpha in the
/// bokeh chain carries the CoC, so it must be floating point).
pub const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The lens output: display-encoded sRGB bytes in a non-sRGB texture (no double encoding).
pub const DISPLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Bloom constants from `new MachiBloomPass(scene, BLOOM_SCALE, 0.5, 0.62, 0.86)`; strength is per-frame.
pub const BLOOM_RADIUS: f64 = 0.62;
pub const BLOOM_THRESHOLD: f64 = 0.86;

/// Everything the chain needs for one frame. `lens.focus` must already have camera.near
/// subtracted (use [`PostFrameSettings::from_runtime`] for the runtime wiring).
#[derive(Debug, Clone, Copy)]
pub struct PostFrameSettings {
    pub lens: MachiLensSettings,
    pub depth_range: f64,
    pub time: f64,
    pub bloom_strength: f64,
    pub streak_strength: f64,
    pub bloom_allowed: bool,
    pub streaks_allowed: bool,
    pub dof_enabled: bool,
    pub post_aa: PostAA,
}

impl PostFrameSettings {
    /// Runtime wiring: `focus` becomes distance past the near plane, stars/fade inject into the
    /// lens settings exactly like `MachiPost.render` does. `time` is the atmosphere clock.
    pub fn from_runtime(post: &super::runtime::PostFrame, stars: f64, time: f64) -> Self {
        PostFrameSettings {
            lens: MachiLensSettings {
                focus: post.focus - super::gpu_camera::CAMERA_NEAR,
                focus_band: post.lens.focus_band,
                focus_falloff: post.lens.focus_falloff,
                coc: post.lens.coc,
                tilt: post.lens.tilt,
                aberration: post.aberration,
                vignette: post.vignette,
                grain: post.grain,
                stars: Some(stars),
                fade: Some(post.fade),
            },
            depth_range: super::gpu_camera::CAMERA_FAR - super::gpu_camera::CAMERA_NEAR,
            time,
            bloom_strength: post.bloom_strength,
            streak_strength: post.streak_strength,
            bloom_allowed: true,
            streaks_allowed: true,
            dof_enabled: post.dof_enabled,
            post_aa: post.post_aa,
        }
    }
}

/// An owned render-target-sized texture plus its view.
pub(super) struct TargetTexture {
    pub(super) _texture: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) size: (u32, u32),
}

pub(super) fn create_target(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> TargetTexture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    TargetTexture { _texture: texture, view, size: (width.max(1), height.max(1)) }
}

pub(super) fn uniform_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(super) fn write_uniforms<T: bytemuck::Pod>(queue: &wgpu::Queue, buffer: &wgpu::Buffer, data: &T) {
    queue.write_buffer(buffer, 0, bytemuck::bytes_of(data));
}

pub(super) fn float_texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(super) fn depth_texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(super) fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

pub(super) fn uniform_entry(binding: u32, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(size),
        },
        count: None,
    }
}

/// A fullscreen-triangle pipeline: `vs_main` comes from the concatenated post_common source,
/// no vertex buffers, no depth, no blending, no culling.
pub(super) fn fullscreen_pipeline(
    device: &wgpu::Device,
    label: &str,
    shader_source: &str,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn linear_sampler(device: &wgpu::Device, label: &str) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    })
}

/// Draw the fullscreen triangle into `target`. LoadOp::Clear matches the original's explicit
/// clear of low-resolution targets; coverage is total either way.
pub(super) fn draw_fullscreen(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
    target: &wgpu::TextureView,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            depth_slice: None,
        })],
        depth_stencil_attachment: None,
        multiview_mask: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}

pub(super) fn bind_group(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    entries: &[wgpu::BindGroupEntry<'_>],
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries })
}

pub(super) fn texture_resource(view: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::TextureView(view)
}

/// The whole post chain for one output format (normally the surface format). Construct once,
/// `resize` with the drawing-buffer size, render the mesh into `scene_color_view`/`depth_view`,
/// then `encode` into the output view.
pub struct MachiPostChain {
    output_format: wgpu::TextureFormat,
    size: (u32, u32),
    scene: Option<TargetTexture>,
    depth: Option<super::gpu::DepthTarget>,
    display: Option<TargetTexture>,
    black: TargetTexture,
    bloom: bloom::BloomChain,
    streaks: streak::StreakChain,
    lens: lens::LensChain,
    output: output::OutputChain,
}

impl MachiPostChain {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, output_format: wgpu::TextureFormat) -> Self {
        let black = create_target(
            device,
            "machi-post-black",
            1,
            1,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        queue.write_texture(
            black._texture.as_image_copy(),
            &[0u8; 4],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        MachiPostChain {
            output_format,
            size: (0, 0),
            scene: None,
            depth: None,
            display: None,
            black,
            bloom: bloom::BloomChain::new(device),
            streaks: streak::StreakChain::new(device),
            lens: lens::LensChain::new(device),
            output: output::OutputChain::new(device, output_format),
        }
    }

    pub fn scene_format(&self) -> wgpu::TextureFormat {
        SCENE_FORMAT
    }

    /// (Re)allocate every target for the drawing-buffer size; no-op when unchanged.
    pub fn resize(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.size == (width, height) {
            return;
        }
        self.size = (width, height);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC;
        let scene = create_target(device, "machi-scene-hdr", width, height, SCENE_FORMAT, usage);
        let display = create_target(device, "machi-post-display", width, height, DISPLAY_FORMAT, usage);
        let mut depth = self.depth.take();
        super::gpu::DepthTarget::for_size(device, &mut depth, width, height);
        let depth = depth.expect("for_size always fills");
        self.bloom.rebuild(device, queue, &scene.view, width, height);
        self.streaks.rebuild(
            device,
            queue,
            &scene.view,
            self.bloom.result_view().unwrap_or(&self.black.view),
            &self.black.view,
            width,
            height,
        );
        self.lens.rebuild(
            device,
            queue,
            &scene.view,
            self.bloom.result_view().unwrap_or(&self.black.view),
            self.streaks.result_view().unwrap_or(&self.black.view),
            &self.black.view,
            depth.view(),
            width,
            height,
        );
        self.output.rebuild(device, queue, &display.view, width, height, self.output_format.is_srgb());
        self.scene = Some(scene);
        self.display = Some(display);
        self.depth = Some(depth);
    }

    /// The HDR target the mesh pass must render into (valid after resize).
    pub fn scene_color_view(&self) -> &wgpu::TextureView {
        &self.scene.as_ref().expect("resize before use").view
    }

    pub fn depth_view(&self) -> &wgpu::TextureView {
        self.depth.as_ref().expect("resize before use").view()
    }

    /// The display-encoded output before antialiasing — mostly a test hook.
    pub fn display_view(&self) -> &wgpu::TextureView {
        &self.display.as_ref().expect("resize before use").view
    }

    /// Encode bloom → streaks → lens → FXAA/copy. Queue writes must be visible to the encoder,
    /// so this writes uniforms through `queue` before recording passes.
    pub fn encode(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output_view: &wgpu::TextureView,
        settings: &PostFrameSettings,
    ) {
        let (width, height) = self.size;
        if width == 0 || self.scene.is_none() {
            return;
        }
        let glow = resolve_glow_passes(
            settings.bloom_allowed,
            settings.streaks_allowed,
            settings.bloom_strength,
            settings.streak_strength,
        );
        if glow.bloom_enabled {
            self.bloom.encode(queue, encoder, settings.bloom_strength as f32);
        }
        if glow.streaks_enabled {
            self.streaks.encode(encoder, glow.bloom_enabled);
        }
        let config =
            configure_lens(settings.lens, height as f64, settings.depth_range, settings.time, settings.dof_enabled);
        self.lens.encode(
            queue,
            encoder,
            &self.display.as_ref().expect("resize before encode").view,
            &config,
            glow.bloom_enabled,
            glow.streaks_enabled,
            settings.streak_strength as f32,
            STREAK_TINT,
        );
        self.output.encode(queue, encoder, output_view, settings.post_aa);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::camera::{DEG, MachiView, Vec3};
    use crate::styles::machi::gpu::{GeometryStore, MeshRenderer};
    use crate::styles::machi::gpu_camera::camera_frame;
    use crate::styles::machi::gpu_light::{LightRig, LocalLight};
    use crate::styles::machi::gpu_mesh::{MaterialFrame, MeshScene};
    use crate::styles::machi::materials::ColorBlend;
    use crate::styles::machi::mesh_ir::{MaterialRef, Node, Primitive, box_at};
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

    /// A depth-varying street: the ground plane recedes under the oblique camera, and a grid of
    /// small intense glow spheres on poles plus a few dim boxes spans several metres of view depth.
    /// Bright tiny emitters are what bokeh discs and bloom halos are made of.
    fn dof_street_scene() -> Node {
        let toon = |key: &str| MaterialRef::Toon(key.to_string());
        let glow = |role: &str| MaterialRef::Glow(role.to_string());
        let mut children =
            vec![Node::mesh(Primitive::Plane { width: 11.0, depth: 9.0 }, toon("asphalt"), "Ground").at(0.0, 0.0, 0.0)];
        // 4×3 grid of lamp poles receding across the frame; the oblique view spreads them over depth.
        for ix in 0..4 {
            for iz in 0..3 {
                let x = -3.0 + ix as f64 * 2.0;
                let z = -3.0 + iz as f64 * 2.4;
                children.push(
                    Node::mesh(
                        Primitive::Cylinder { radius_top: 0.03, radius_bottom: 0.04, height: 1.4, segments: 8 },
                        toon("pole"),
                        "Pole",
                    )
                    .at(x, 0.7, z),
                );
                let role = match (ix + iz) % 3 {
                    0 => "lampWarm",
                    1 => "lampCool",
                    _ => "lampPink",
                };
                children.push(
                    Node::mesh(Primitive::Sphere { radius: 0.13, segments: 12 }, glow(role), "Lamp").at(x, 1.45, z),
                );
            }
        }
        // Mid-frame buildings for sharp-edge contrast.
        children.push(box_at(toon("concrete"), [1.6, 2.4, 1.2], [-1.2, 0.0, 0.4], 0.04, "BuildingA"));
        children.push(box_at(toon("plinthMid"), [1.2, 1.7, 1.0], [1.6, 0.0, -0.6], 0.04, "BuildingB"));
        Node::group("dof-street", children)
    }

    fn test_camera() -> crate::styles::machi::gpu_camera::CameraFrame {
        let points = vec![
            Vec3 { x: -5.0, y: 0.0, z: -4.0 },
            Vec3 { x: 5.0, y: 0.0, z: 4.0 },
            Vec3 { x: -4.0, y: 2.5, z: 0.0 },
            Vec3 { x: 4.0, y: 2.5, z: 0.0 },
        ];
        let home = MachiView { azimuth: 38.0 * DEG, elevation: 30.0 * DEG, zoom: 1.35 };
        camera_frame(&points, home, home, 16.0 / 9.0, 0.0, 0.0)
    }

    fn test_rig() -> LightRig {
        let mut rig = LightRig::default();
        rig.lights.push(LocalLight::point([1.5, 2.5, 2.0], [1.0, 0.45, 0.2], 5.0, 7.0));
        rig.lights.push(LocalLight::point([-2.5, 3.0, -1.0], [0.3, 0.6, 1.0], 3.5, 6.0));
        rig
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

        /// Mean absolute horizontal neighbour difference in a region — a sharpness/edge-energy proxy.
        fn edge_energy(&self, x0: u32, y0: u32, w: u32, h: u32) -> f64 {
            let mut sum = 0.0;
            let mut count = 0u32;
            for y in y0..(y0 + h).min(self.height) {
                for x in x0..(x0 + w).min(self.width.saturating_sub(1)) {
                    let a = self.pixel(x, y);
                    let b = self.pixel(x + 1, y);
                    sum += (a[0] as f64 - b[0] as f64).abs()
                        + (a[1] as f64 - b[1] as f64).abs()
                        + (a[2] as f64 - b[2] as f64).abs();
                    count += 1;
                }
            }
            if count == 0 { 0.0 } else { sum / count as f64 }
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

    /// Render the depth-varying scene through the full chain and read back the display output.
    fn render_through_chain(
        width: u32,
        height: u32,
        settings: &PostFrameSettings,
        name: &str,
    ) -> Option<RenderedImage> {
        let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
            eprintln!("no GPU available; skipping");
            return None;
        };
        let (device, queue) = (&device, &queue);
        let mut renderer = MeshRenderer::new(device, SCENE_FORMAT);
        let scene = MeshScene::new(dof_street_scene());
        let geometry = GeometryStore::new(device, &scene);
        geometry.upload(queue, scene.geometries());
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let overrides: Vec<(String, [f32; 3])> = vec![
            ("lampWarm".to_string(), [6.0, 2.8, 0.9]),
            ("lampCool".to_string(), [1.2, 2.6, 6.0]),
            ("lampPink".to_string(), [6.0, 0.9, 2.2]),
        ];
        let materials = MaterialFrame { blend: &blend, glows: None, overrides: &overrides, wetness: 0.0 };
        let camera = test_camera();
        let rig = test_rig();
        let frame = renderer.prepare(device, queue, &scene, &camera, &rig, &materials);

        let mut chain = MachiPostChain::new(device, queue, DISPLAY_FORMAT);
        chain.resize(device, queue, width, height);

        // Final output texture (what would be the surface).
        let output_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("machi-post-test-output"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DISPLAY_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let output_view = output_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.render(
            &mut encoder,
            chain.scene_color_view(),
            chain.depth_view(),
            &geometry,
            &frame,
            [0.004, 0.005, 0.012, 1.0],
        );
        chain.encode(queue, &mut encoder, &output_view, settings);

        let bytes_per_row = width * 4;
        let padded = (bytes_per_row + 255) / 256 * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("machi-post-readback"),
            size: (padded * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &output_texture,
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
        let image = RenderedImage { data: tight, width, height };
        save_png(&image, name);
        Some(image)
    }

    fn dof_settings(focus: f64, dof_enabled: bool) -> PostFrameSettings {
        // f/2.8 strength 1: a shallow band with strong blur — the tilt-shift miniature look.
        let lens = crate::styles::machi::lens::resolve_lens(2.8, 1.0, 1.0, 0.35, 1.35);
        PostFrameSettings {
            lens: MachiLensSettings {
                focus: focus - crate::styles::machi::gpu_camera::CAMERA_NEAR,
                focus_band: lens.focus_band,
                focus_falloff: lens.focus_falloff,
                coc: lens.coc,
                tilt: lens.tilt,
                aberration: 0.014,
                vignette: 0.55,
                grain: 0.0, // zero grain in the harness: pixel statistics stay interpretable
                stars: Some(0.0),
                fade: Some(1.0),
            },
            depth_range: crate::styles::machi::gpu_camera::CAMERA_FAR - crate::styles::machi::gpu_camera::CAMERA_NEAR,
            time: 3.0,
            bloom_strength: 0.55,
            streak_strength: 0.55,
            bloom_allowed: true,
            streaks_allowed: true,
            dof_enabled,
            post_aa: PostAA::Fxaa,
        }
    }

    #[test]
    fn visual_dof_sharp_band_with_blurred_depth() {
        let _lock = crate::gpu_test_lock();
        let (width, height) = (640u32, 360u32);
        let settings = dof_settings(60.0, true);
        let Some(image) = render_through_chain(width, height, &settings, "post-dof.png") else { return };
        let lit = image.count_lit(12);
        assert!(lit > (width * height) as usize / 3, "scene is lit across most of the frame: {lit}");
        let bright = image.count_lit(200);
        assert!(bright > 30, "intense lamps survive the chain: {bright}");
    }

    #[test]
    fn dof_toggle_changes_the_image() {
        let _lock = crate::gpu_test_lock();
        let (width, height) = (640u32, 360u32);
        let Some(blurred) = render_through_chain(width, height, &dof_settings(60.0, true), "post-dof-on.png") else {
            return;
        };
        let Some(sharp) = render_through_chain(width, height, &dof_settings(60.0, false), "post-dof-off.png") else {
            return;
        };
        let mut differing = 0usize;
        for (a, b) in blurred.data.chunks_exact(4).zip(sharp.data.chunks_exact(4)) {
            let delta = (a[0] as i32 - b[0] as i32).abs()
                + (a[1] as i32 - b[1] as i32).abs()
                + (a[2] as i32 - b[2] as i32).abs();
            if delta > 6 {
                differing += 1;
            }
        }
        assert!(differing > 2000, "depth of field visibly changes the frame: {differing} differing pixels");
    }

    #[test]
    fn focal_band_is_sharper_than_frame_edges() {
        let _lock = crate::gpu_test_lock();
        let (width, height) = (640u32, 360u32);
        // Focused at the camera target distance; tilt-shift off-band rows should soften.
        let settings = dof_settings(60.0, true);
        let Some(image) = render_through_chain(width, height, &settings, "post-dof-bands.png") else { return };
        let centre = image.edge_energy(width / 2 - 60, height / 2 - 20, 120, 40);
        let top = image.edge_energy(width / 2 - 60, 8, 120, 40);
        let bottom = image.edge_energy(width / 2 - 60, height - 48, 120, 40);
        eprintln!("edge energy centre={centre:.2} top={top:.2} bottom={bottom:.2}");
        assert!(
            centre >= top || centre >= bottom,
            "focal band keeps more local contrast than at least one blurred band"
        );
    }

    #[test]
    fn visual_bloom_blooms_lamps() {
        let _lock = crate::gpu_test_lock();
        let (width, height) = (640u32, 360u32);
        let mut settings = dof_settings(60.0, false);
        settings.bloom_strength = 0.9;
        let Some(bloomed) = render_through_chain(width, height, &settings, "post-bloom.png") else { return };
        settings.bloom_strength = 0.0;
        let Some(unbloomed) = render_through_chain(width, height, &settings, "post-no-bloom.png") else { return };
        let mut halo_gain = 0usize;
        for (a, b) in bloomed.data.chunks_exact(4).zip(unbloomed.data.chunks_exact(4)) {
            if a[1] as i32 - b[1] as i32 > 8 {
                halo_gain += 1;
            }
        }
        assert!(halo_gain > 500, "bloom spreads light into neighbouring pixels: {halo_gain}");
    }

    #[test]
    fn settings_from_runtime_subtracts_near_and_injects_stars() {
        let post = crate::styles::machi::runtime::PostFrame {
            bloom_strength: 0.5,
            streak_strength: 0.55,
            focus: 61.0,
            center_distance: 60.0,
            lens: crate::styles::machi::lens::LensParams {
                focus_band: 3.0,
                focus_falloff: 7.0,
                coc: 0.012,
                tilt: 0.004,
            },
            aberration: 0.014,
            vignette: 0.55,
            grain: 0.032,
            fade: 0.75,
            dof_enabled: true,
            msaa_samples: 0,
            post_aa: PostAA::Fxaa,
            ink_scale: 1.0,
        };
        let settings = PostFrameSettings::from_runtime(&post, 0.6, 12.0);
        assert!((settings.lens.focus - 60.9).abs() < 1e-9, "focus loses the near plane");
        assert_eq!(settings.lens.stars, Some(0.6));
        assert_eq!(settings.lens.fade, Some(0.75));
        assert!((settings.depth_range - 199.9).abs() < 1e-9);
    }

    /// Stage-by-stage differential — each variant enables exactly one stage over a
    /// pure copy baseline, so blur/haze sources can be attributed visually in the PNGs.
    #[test]
    fn visual_stage_differential() {
        let _lock = crate::gpu_test_lock();
        let (width, height) = (640u32, 360u32);
        let base = || {
            let mut settings = dof_settings(60.0, false);
            settings.bloom_strength = 0.0;
            settings.streak_strength = 0.0;
            settings.lens.aberration = 0.0;
            settings.lens.vignette = 0.0;
            settings.post_aa = PostAA::None;
            settings
        };
        let mut variants: Vec<(&str, PostFrameSettings)> = vec![];
        // 1: pure copy + tonemap + srgb.
        variants.push(("diag-copy", base()));
        // 2: copy + FXAA only.
        let mut v = base();
        v.post_aa = PostAA::Fxaa;
        variants.push(("diag-fxaa", v));
        // 3: bloom only.
        let mut v = base();
        v.bloom_strength = 0.55;
        variants.push(("diag-bloom", v));
        // 4: streaks only.
        let mut v = base();
        v.streak_strength = 0.55;
        variants.push(("diag-streak", v));
        // 5: aberration + vignette only.
        let mut v = base();
        v.lens.aberration = 0.014;
        v.lens.vignette = 0.55;
        variants.push(("diag-aberration", v));
        // 6: DoF only (no glow).
        let mut v = base();
        v.dof_enabled = true;
        variants.push(("diag-dof", v));
        // 7: everything on, tuned as the harness default.
        let mut v = dof_settings(60.0, true);
        v.post_aa = PostAA::None;
        variants.push(("diag-all-noaa", v));
        for (name, settings) in &variants {
            if let Some(image) = render_through_chain(width, height, settings, name) {
                save_png(&image, &format!("{name}.png"));
                eprintln!("rendered {name}");
            }
        }
    }

    /// Debug: high-resolution DoF judgement — at 720 px height the CoC is twice the harness
    /// size, so the focal band versus near/far blur is unambiguous when inspected visually.
    #[test]
    fn visual_large_dof_judgement() {
        let _lock = crate::gpu_test_lock();
        let (width, height) = (1280u32, 720u32);
        // Variant A: DoF only — nothing veils the blur pattern.
        let mut dof_only = dof_settings(60.0, true);
        dof_only.bloom_strength = 0.0;
        dof_only.streak_strength = 0.0;
        dof_only.lens.aberration = 0.0;
        dof_only.lens.vignette = 0.0;
        dof_only.post_aa = PostAA::None;
        if let Some(image) = render_through_chain(width, height, &dof_only, "large-dof-only") {
            save_png(&image, "large-dof-only.png");
        }
        // Variant B: the full harness look at production-ish scale.
        let full = dof_settings(60.0, true);
        if let Some(image) = render_through_chain(width, height, &full, "large-full") {
            save_png(&image, "large-full.png");
        }
    }
}
