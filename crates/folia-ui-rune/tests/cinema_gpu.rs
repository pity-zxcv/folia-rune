//! Owner-GPU verification for the cinema renderer. Runs headless — no window — so the
//! owner's RX 9070 XT can execute it any time with `cargo test -p folia-ui-rune --test cinema_gpu`.
//! On machines without a working GPU adapter (the cloud box: T4 is TCC-locked, WARP dies
//! on real shaders) every test skips explicitly.
//!
//! Serial execution: run with `--test-threads 1` (GPU probes are process-wide).

use folia_ui_rune::cinema_render::*;
use rune::wgpu;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

/// Request a real adapter; None where no GPU exists (or only the broken WARP path).
fn gpu() -> Option<Gpu> {
    // Explicit opt-in: the cloud box must not run these (device dies instantly).
    if std::env::var("CINEMA_GPU_TESTS").as_deref() != Ok("1") {
        return None;
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    })).ok()?;
    if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
        return None;
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    Some(Gpu { device, queue })
}

macro_rules! require_gpu {
    () => {
        match gpu() {
            Some(g) => g,
            None => {
                eprintln!("SKIP: no GPU or CINEMA_GPU_TESTS != 1 (owner: set CINEMA_GPU_TESTS=1)");
                return;
            }
        }
    };
}

/// A blank 64x64 texture standing in for a reel (the leader's grey).
fn reel_texture(device: &wgpu::Device) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("reel-stub"),
        size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    texture.create_view(&Default::default())
}

#[test]
fn pipelines_build_and_frame_renders() {
    let Gpu { device, queue } = require_gpu!();
    // Match the real windowed surface format: the internal hall stays Rgba8Unorm,
    // while only the composite pipeline targets this host format.
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let size = [640u32, 360u32];
    let mut gpu = CinemaGpu::new(&device, &queue, format);

    let host = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("host"),
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let host_view = host.create_view(&Default::default());

    // One frame from the state machine at t=1/60, running, mid-change.
    let mut state = folia_ui_rune::cinema_scene::CinemaSceneState::new();
    state.set_reel_lights(&[[0.5, 0.3, 0.2], [0.6, 0.4, 0.3], [0.5, 0.3, 0.2]], false);
    let input = folia_ui_rune::cinema_scene::FrameInput {
        dt: 1.0 / 60.0,
        running: true,
        power: 0.4,
        bass: 0.3,
        lights_up: false,
        still: false,
        curtains_on_pause: true,
        cove: [0.3, 0.2, 0.15],
        camera_position: [0.0, 4.0, 18.0],
        camera_fov_deg: 36.0,
        buffer_height: size[1] as f64,
    };
    let uniforms = state.update(&input);

    let aspect = size[0] as f64 / size[1] as f64;
    let eye = [0.0, 4.885 - 1.5, 18.0];
    let target = [0.0, 4.885, 0.0];
    let fov = folia_ui_rune::cinema_reel::fit_fov(aspect);
    let camera = camera_matrices(eye, target, fov, aspect, 0.1, 90.0);
    let view = folia_ui_rune::cinema_primitives::mat4_look_at(eye, target, [0.0, 1.0, 0.0]);

    let reel_a = reel_texture(&device);
    let reel_b = reel_texture(&device);
    let frame = CinemaFrame {
        uniforms: &uniforms,
        camera: &camera,
        view: &view,
        cove: [0.3, 0.2, 0.15],
        exposure: 1.0,
        aspect_a: 1.0,
        aspect_b: 1.0,
        reel_a: &reel_a,
        reel_b: &reel_b,
        post: folia_ui_rune::cinema_scene::PostFrame::derive(uniforms.time, uniforms.day, uniforms.focus, 0.1),
        size,
    };

    let mut encoder = device.create_command_encoder(&Default::default());
    gpu.render(&device, &queue, &mut encoder, &host_view, &frame);
    queue.submit([encoder.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).expect("device alive after frame");

    // Readback: the frame must not be uniform black — the hall's lights are on.
    let bytes = size[0] as usize * size[1] as usize * 4;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: bytes as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &host,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some((size[0] * 4 + 255) / 256 * 256),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| ());
    device.poll(wgpu::PollType::wait_indefinitely()).expect("map");
    let data = slice.get_mapped_range().expect("range");
    let bytes: &[u8] = &data;
    let lit = bytes.iter().skip(2).step_by(4).filter(|&&b| b > 8).count();
    // Rows are padded; count is approximate. Any lit blue channel anywhere means the hall rendered.
    assert!(lit > 0, "frame is uniformly dark — pipeline output missing");
    drop(data);
    buffer.unmap();
    eprintln!("lit samples: {lit}");
}
