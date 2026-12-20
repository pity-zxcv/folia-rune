// Visual harness: renders the tunnel through the real GPU pipeline and saves PNGs for
// inspection. Run: cargo test -p folia-visualizer --lib diorama::visual_harness -- --nocapture
#![cfg(test)]

use std::sync::Arc;

use super::camera_path::DioramaVec;
use super::camera_rig::look_at_quaternion;
use super::gpu::{Frame, Renderer};
use super::math3d::Mat4;
use super::motes::{CORRIDOR_RADIUS, build_corridor_window};
use super::particle_model::{RIPPLE_COUNT, build_corridor_geometry, wave_number_max};
use super::sequencer::Sequencer;
use folia_core::{Line, WordColor};

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = std::task::Waker::noop().clone();
    let mut context = std::task::Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(output) => return output,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn lines(count: usize) -> Vec<Line> {
    (0..count)
        .map(|i| Line {
            text: format!("line {i}"),
            start: i as f64 * 3.0,
            end: i as f64 * 3.0 + 2.5,
            ..Default::default()
        })
        .collect()
}

/// Lyric-shaped lines for the visual tests — mixed CJK so unit splitting exercises.
fn lyric_lines() -> Vec<Line> {
    let texts = [
        "夜の歌が響く",
        "星の海を越えて",
        "あなたの声がする",
        "月光浴びて踊る",
        "静寂の中で光る",
        "風に乗り届ける",
        "夢の続きを見よう",
        "朝焼けの空へ",
        "涙もいつか乾く",
        "歌い続けようずっと",
        "夜明け前の青",
        "心の奥の灯",
        "遠くで鐘が鳴る",
        "また会える日まで",
    ];
    texts
        .iter()
        .enumerate()
        .map(|(i, t)| Line {
            text: t.to_string(),
            start: i as f64 * 3.0,
            end: i as f64 * 3.0 + 2.5,
            ..Default::default()
        })
        .collect()
}

/// Minimal PNG writer (no dependencies): uncompressed zlib stream inside a valid PNG.
pub fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) {
    use std::io::Write;
    let mut raw = Vec::with_capacity((h * (w * 4 + 1)) as usize);
    for row in 0..h {
        raw.push(0u8);
        let start = (row * w * 4) as usize;
        raw.extend_from_slice(&rgba[start..start + (w * 4) as usize]);
    }
    let mut z = Vec::new();
    z.extend_from_slice(&[0x78, 0x01]);
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(chunk) = chunks.next() {
        let last = chunks.peek().is_none();
        z.push(if last { 1 } else { 0 });
        z.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
        z.extend_from_slice(chunk);
    }
    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for byte in data {
            a = (a + *byte as u32) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for byte in data {
            crc ^= *byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        let mut crc_input = Vec::with_capacity(4 + payload.len());
        crc_input.extend_from_slice(kind);
        crc_input.extend_from_slice(payload);
        out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    }
    let mut png = Vec::new();
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &z);
    chunk(&mut png, b"IEND", &[]);
    let mut file = std::fs::File::create(path).expect("create png");
    file.write_all(&png).expect("write png");
    eprintln!("saved {}", path.display());
}

/// Render one frame through the real pipeline and return the pixels.
pub fn render_frame(frame: &Frame, w: u32, h: u32) -> Option<Vec<u8>> {
    let Ok((_adapter, device, queue)) = block_on(folia_render::backend::device()) else {
        eprintln!("no GPU available; skipping");
        return None;
    };
    let (device, queue) = (&device, &queue);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(device, queue, format);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("diorama-visual-target"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.prepare(device, queue, frame, [w as f32, h as f32], 1.0);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.render(&mut encoder, &target, [0, 0, w, h]);
    let bytes_per_row = w * 4;
    let padded = (bytes_per_row + 255) / 256 * 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diorama-visual-readback"),
        size: (padded * h) as u64,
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
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    let mapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = mapped.clone();
    slice.map_async(wgpu::MapMode::Read, move |_| {
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    for _ in 0..10_000 {
        let _ = device.poll(wgpu::PollType::Poll);
        if mapped.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
        std::thread::yield_now();
    }
    if !mapped.load(std::sync::atomic::Ordering::SeqCst) {
        return None;
    }
    let data = slice.get_mapped_range().expect("mapped buffer");
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h {
        let start = (row * padded) as usize;
        rgba.extend_from_slice(&data[start..start + (w * 4) as usize]);
    }
    drop(data);
    readback.unmap();
    Some(rgba)
}

#[test]
fn tunnel_visual_saves_png() {
    let _gpu_serial = crate::gpu_test_lock();
    let mut seq = Sequencer::new();
    seq.append("visual-tunnel", lyric_lines(), 0, DioramaVec::default());
    let spans = build_corridor_window(&seq, 2, 2, 5);
    let geometry = Arc::new(build_corridor_geometry(&spans, 1024, CORRIDOR_RADIUS));

    // Camera inside the tunnel trailing line 2, looking forward down the path.
    let line2 = seq.resolve(2).unwrap().frame;
    let cam_pos = DioramaVec {
        x: line2.position.x - line2.forward.x * 4.5 + line2.up.x * 0.5,
        y: line2.position.y - line2.forward.y * 4.5 + line2.up.y * 0.5 + 0.4,
        z: line2.position.z - line2.forward.z * 4.5 + line2.up.z * 0.5,
    };
    // The camera rig's reading alignment trucks the camera toward the active line's
    // placement and aims at it — the harness mirrors that or the deliberately off-centre
    // text frames nothing. Compute the placement like build_visible_lines does.
    let mounted_probe = super::layout::resolve_mounted_indices(2, None, 14);
    let visible_probe = super::layout::build_visible_lines(&seq, &mounted_probe, 2, None, 1.0);
    let active_placement = visible_probe.iter().find(|v| v.index == 2).map(|v| v.position).unwrap_or([
        line2.position.x,
        line2.position.y,
        line2.position.z,
    ]);
    let ahead = DioramaVec { x: active_placement[0], y: active_placement[1], z: active_placement[2] };
    // Truck the camera beside the placement so the line sits inside the frame — the rig's
    // keep-in-frame clamp pulls the camera toward the text, never centres it dead-on.
    let cam_pos = DioramaVec {
        x: ahead.x - line2.forward.x * 4.5 + line2.right.x * 1.2 + line2.up.x * 0.4,
        y: ahead.y - line2.forward.y * 4.5 + line2.right.y * 1.2 + line2.up.y * 0.4 + 0.3,
        z: ahead.z - line2.forward.z * 4.5 + line2.right.z * 1.2 + line2.up.z * 0.4,
    };
    let look_q = look_at_quaternion(cam_pos, ahead);

    // One bass swell ahead of the read-head, mid-propagation.
    let mut sources = [0f32; RIPPLE_COUNT * 4];
    let mut shapes = [0f32; RIPPLE_COUNT * 4];
    let along = 2.0 * (super::camera_path::DIORAMA_STEP_DISTANCE / CORRIDOR_RADIUS);
    sources[0] = (along + 1.2) as f32;
    sources[1] = 1.1;
    sources[3] = 0.55; // born 0.45s before the frame's flow time of 1.0
    shapes[0] = 1.3;
    shapes[1] = 0.9;
    shapes[2] = 0.66;
    shapes[3] = 3.4;

    // Lyric text planes through the real emit path — visible window around line 2,
    // active line 2 mid-song so follow-sing tinting shows in the still.
    let mounted = super::layout::resolve_mounted_indices(2, None, 14);
    let visible = super::layout::build_visible_lines(&seq, &mounted, 2, None, 1.0);
    let mut text_cache = super::emit::TextCache::default();
    let mut text_state = super::emit::ActiveTextState::default();
    let time = 2.0 * 3.0 + 1.2; // mid-way through line 2
    let text_effects = super::emit::TextEffects {
        word_colors: &[],
        keyword_coloring: true,
        background: [0.012, 0.012, 0.03],
        keyword_primary: [0.92, 0.92, 0.96],
        keyword_accent: super::colors::hex_to_linear(0x6cd4e8),
        secondary: super::colors::hex_to_linear(0xec6aa5),
        glow_intensity: 1.0,
        soul_intensity: 1.0,
        soul_active_enabled: false,
        gradient_intensity: 0.0,
        lyrics_font_scale: 1.0,
        audio_power: 0.4,
        elapsed: time,
        delta: 1.0 / 60.0,
        beat_fx_on: false,
        beat_impact: 0.0,
        downbeat_impact: 0.0,
        fired_beats: 0,
    };
    let text_quads = super::emit::emit_text_quads(
        &visible,
        2,
        None,
        time,
        &mut text_cache,
        &mut text_state,
        [cam_pos.x as f32, cam_pos.y as f32, cam_pos.z as f32],
        [0.92, 0.92, 0.96],
        super::colors::hex_to_linear(0x6cd4e8),
        &text_effects,
        55.0,
        960.0 / 540.0,
    );
    eprintln!("visual: {} text quads emitted", text_quads.len());
    for (i, v) in visible.iter().enumerate() {
        eprintln!("  line idx {} pos {:?} outgoing {}", v.index, v.position, v.outgoing);
        let _ = i;
    }
    for (i, q) in text_quads.iter().enumerate() {
        eprintln!(
            "  quad{i}: center {:?} dist {:.1} halfW {:.2}",
            q.center,
            q.distance,
            (q.right[0].powi(2) + q.right[1].powi(2) + q.right[2].powi(2)).sqrt()
        );
    }
    // Diagnostic: project every quad centre into view space — depth sign tells whether the
    // plane is in front of the camera at all, x/y the frustum fit.
    {
        let view = Mat4::view(cam_pos, look_q);
        let aim = view.transform_point([ahead.x, ahead.y, ahead.z]);
        eprintln!("  AIM CHECK: target in view = {:?} (want x~0 y~0 z<0)", aim);
        for (i, q) in text_quads.iter().enumerate() {
            let c = [q.center[0] as f64, q.center[1] as f64, q.center[2] as f64];
            let v = view.transform_point(c);
            eprintln!("  view quad{i}: x {:.2} y {:.2} z(depth) {:.2}", v[0], v[1], v[2]);
        }
    }

    let (w, h) = (960u32, 540u32);
    let frame = Frame {
        geometry: geometry.clone(),
        generation: 7,
        view: Mat4::view(cam_pos, look_q),
        proj: Mat4::perspective(55.0, w as f64 / h as f64, 0.1, 200.0),
        camera_pos: [cam_pos.x as f32, cam_pos.y as f32, cam_pos.z as f32],
        time: 1.0,
        corridor: 1.0,
        amplitude: 0.3,
        max_swell: 0.38,
        wave_number_max: wave_number_max(geometry.spacing) as f32,
        detail: 0.4,
        offset_gain: 0.5,
        formation: 1.0,
        scatter: 6.0,
        pulse: 1.06,
        spectral_centroid: 0.55,
        size_base: 0.072,
        size_gain: 0.34,
        particle_glow_intensity: 0.8,
        particle_glow_enabled: true,
        mote_time: 0.0,
        mote_size: 1.0,
        mote_alpha: 0.0,
        primary: super::colors::hex_to_linear(0xe8a35c),
        accent: super::colors::hex_to_linear(0x6cd4e8),
        secondary: super::colors::hex_to_linear(0xe86c9c),
        ripple_sources: sources,
        ripple_shapes: shapes,
        clear: [0.012, 0.012, 0.03, 1.0],
        fog: [12.0, 30.0],
        text_quads,
    };

    let Some(rgba) = render_frame(&frame, w, h) else { return };
    let mut lit = 0usize;
    for px in rgba.chunks(4) {
        if px[0] as u32 + px[1] as u32 + px[2] as u32 > 40 {
            lit += 1;
        }
    }
    eprintln!("visual: lit pixels {lit}/{}", w * h);
    let dir = std::path::Path::new("target/diorama-visual");
    std::fs::create_dir_all(dir).expect("mkdir");
    write_png(&dir.join("tunnel.png"), w, h, &rgba);
    assert!(lit > 15_000, "the tunnel fills the view: {lit}");
}

/// Rasterize sample text and save the coverage as a PNG — verifies pen/baseline compositing
/// before any GPU text work depends on it.
#[test]
fn text_raster_visual_saves_png() {
    let raster = folia_render_text::glyphs::rasterize_text("夜の歌Ab", 128.0, folia_visualizer_core::core::Font::default(), 0.2, 1.4);
    eprintln!("raster: {}x{} advance {:.1}", raster.width, raster.height, raster.advance);
    assert!(raster.width > 100, "real width");
    // Coverage → white-on-black RGBA.
    let mut rgba = Vec::with_capacity((raster.width * raster.height * 4) as usize);
    for c in &raster.coverage {
        rgba.extend_from_slice(&[*c, *c, *c, 255]);
    }
    let dir = std::path::Path::new("target/diorama-visual");
    std::fs::create_dir_all(dir).expect("mkdir");
    write_png(&dir.join("text-raster.png"), raster.width, raster.height, &rgba);
    // Sanity: ink coverage in a sane band — not empty, not solid.
    let inked = raster.coverage.iter().filter(|c| **c > 40).count();
    let total = raster.coverage.len();
    let fraction = inked as f64 / total as f64;
    eprintln!("ink fraction {fraction:.3}");
    assert!(fraction > 0.02 && fraction < 0.6, "plausible ink coverage: {fraction}");
    // Vertical centre of mass should sit near the middle band, not at an edge — a baseline
    // error shows up as the mass pinned to the top or bottom.
    let mut weighted = 0f64;
    let mut mass = 0f64;
    for row in 0..raster.height {
        let row_ink: u32 =
            (0..raster.width).map(|col| raster.coverage[(row * raster.width + col) as usize] as u32).sum();
        weighted += row as f64 * row_ink as f64;
        mass += row_ink as f64;
    }
    let centre = weighted / mass.max(1.0) / raster.height as f64;
    eprintln!("vertical ink centre {centre:.3} (0.5 = dead centre)");
    assert!(centre > 0.3 && centre < 0.75, "ink sits inside the band: {centre}");
}

/// Isolation test: ONE text quad dead ahead of the camera, no particles — separates
/// text-pipeline faults from scene-placement faults.
#[test]
fn single_text_quad_renders() {
    let _gpu_serial = crate::gpu_test_lock();
    let raster = std::sync::Arc::new(super::text::rasterize_line("あなたの声がする"));
    let half_w = raster.width as f32 * super::text::WORLD_PER_PX * 0.5;
    let half_h = raster.height as f32 * super::text::WORLD_PER_PX * 0.5;
    let quad = super::emit::QuadDesc {
        center: [0.0, 0.0, -6.0],
        right: [half_w, 0.0, 0.0],
        up: [0.0, half_h, 0.0],
        raster,
        color_base: [1.0, 1.0, 1.0, 1.0],
        color_glow: [0.4, 0.8, 1.0, 0.8],
        additive_crisp: false,
        distance: 6.0,
    };
    // Two siblings sharing the raster — instance stepping under test: if only the first
    // instance draws, the stride/offsets are wrong.
    let quad_left = super::emit::QuadDesc {
        center: [-2.2, 1.0, -6.0],
        right: [half_w * 0.28, 0.0, 0.0],
        up: [0.0, half_h * 0.28, 0.0],
        raster: quad.raster.clone(),
        color_base: [1.0, 0.5, 0.5, 1.0],
        color_glow: [0.4, 0.8, 1.0, 0.8],
        additive_crisp: false,
        distance: 6.5,
    };
    let quad_right = super::emit::QuadDesc {
        center: [2.2, -1.0, -6.0],
        right: [half_w * 0.28, 0.0, 0.0],
        up: [0.0, half_h * 0.28, 0.0],
        raster: quad.raster.clone(),
        color_base: [0.5, 1.0, 0.5, 1.0],
        color_glow: [0.4, 0.8, 1.0, 0.8],
        additive_crisp: false,
        distance: 6.2,
    };
    let spans_lines = lines(4);
    let mut seq = Sequencer::new();
    seq.append("iso", spans_lines, 0, DioramaVec::default());
    let spans = build_corridor_window(&seq, 0, 0, 1);
    let geometry = Arc::new(build_corridor_geometry(&spans, 64, CORRIDOR_RADIUS));
    let (w, h) = (960u32, 540u32);
    let frame = Frame {
        geometry,
        generation: 3,
        view: Mat4::view(
            DioramaVec::default(),
            super::camera_rig::look_at_quaternion(DioramaVec::default(), DioramaVec { x: 0.0, y: 0.0, z: -6.0 }),
        ),
        proj: Mat4::perspective(55.0, w as f64 / h as f64, 0.1, 200.0),
        camera_pos: [0.0, 0.0, 0.0],
        time: 0.0,
        corridor: 1.0,
        amplitude: 0.0,
        max_swell: 0.0,
        wave_number_max: 1.0,
        detail: 0.0,
        offset_gain: 0.0,
        formation: 1.0,
        scatter: 0.0,
        pulse: 1.0,
        spectral_centroid: 0.5,
        size_base: 0.0,
        size_gain: 0.0,
        particle_glow_intensity: 0.0,
        particle_glow_enabled: true,
        mote_time: 0.0,
        mote_size: 1.0,
        mote_alpha: 0.0,
        primary: [0.0; 3],
        accent: [0.0; 3],
        secondary: [0.0; 3],
        ripple_sources: [0.0; RIPPLE_COUNT * 4],
        ripple_shapes: [0.0; RIPPLE_COUNT * 4],
        clear: [0.02, 0.02, 0.05, 1.0],
        fog: [12.0, 30.0],
        text_quads: vec![quad, quad_left, quad_right],
    };
    let Some(rgba) = render_frame(&frame, w, h) else { return };
    let dir = std::path::Path::new("target/diorama-visual");
    std::fs::create_dir_all(dir).expect("mkdir");
    write_png(&dir.join("text-quad.png"), w, h, &rgba);
    // Count brightly-lit pixels in the centre region where the glyph should be.
    let mut lit = 0usize;
    for y in (h / 4)..(h * 3 / 4) {
        for x in (w / 4)..(w * 3 / 4) {
            let i = ((y * w + x) * 4) as usize;
            if rgba[i] as u32 + rgba[i + 1] as u32 + rgba[i + 2] as u32 > 120 {
                lit += 1;
            }
        }
    }
    eprintln!("text-quad: centre lit {lit}");
    assert!(lit > 400, "the glyph is visible centre-frame: {lit}");
}

/// End-to-end: drive the assembled DioramaScene and render what it composes — the whole
/// chain (sequencer → rig → field → emit → gpu) exactly as the iced view will consume it.
#[test]
fn scene_driven_render_saves_png() {
    let _gpu_serial = crate::gpu_test_lock();
    let lines = lyric_lines();
    let mut scene = super::scene::DioramaScene::new();
    let motion = super::camera_path::MotionParams {
        move_scale: 1.0,
        drift_scale: 0.62,
        smooth_time: 0.42,
        audio_level: 1.0,
        weave_scale: 1.0,
        sub_mode: super::camera_path::SubMode::Normal,
    };
    // Play forward to mid-line-2 so the follow-sing and the corridor both show. The opening
    // phrase of that line is a theme keyword, so the still exercises the range-resolved
    // keyword recolouring through the real scene path.
    let keyword_colors = vec![WordColor { word: "あなた".to_string(), color: "#e86c9c".to_string() }];
    let mut composed = None;
    for step in 0..=90 {
        let time = step as f64 * 0.08;
        let input = super::scene::SceneInput {
            lines: &lines,
            seed: "visual-scene",
            time,
            elapsed: time,
            delta: 0.08,
            bands: (0.5, 0.35, 0.25),
            audio_power: 0.4,
            beat_events: None,
            beat_heard: None,
            beat_wall_ms: 0.0,
            beat_strength: 1.0,
            show_particles: true,
            mote_circumference: 28,
            mote_radial: 2,
            geometry_visibility: super::geometry::GeometryVisibility::default(),
            particle_density: 576,
            particle_scale: 1.0,
            motion: motion.clone(),
            primary: [0.92, 0.92, 0.96],
            accent: super::colors::hex_to_linear(0x6cd4e8),
            secondary: super::colors::hex_to_linear(0xe86c9c),
            clear: [0.012, 0.012, 0.03, 1.0],
            text_primary: [0.92, 0.92, 0.96],
            text_accent: super::colors::hex_to_linear(0x6cd4e8),
            background: [0.012, 0.012, 0.03],
            word_colors: &keyword_colors,
            keyword_coloring: true,
            aspect: 960.0 / 540.0,
            glow_intensity: 0.8,
            soul_intensity: 1.0,
            soul_active_enabled: false,
            gradient_intensity: 0.0,
            lyrics_font_scale: 1.0,
            particle_glow_enabled: true,
            particle_glow_intensity: 0.65,
            paused: false,
        };
        composed = scene.update(&input);
    }
    let composed = composed.expect("the scene composes");
    eprintln!("scene: {} quads, camera at {:?}", composed.quads, composed.pose.position);
    let (w, h) = (960u32, 540u32);
    let Some(rgba) = render_frame(&composed.frame, w, h) else { return };
    let dir = std::path::Path::new("target/diorama-visual");
    std::fs::create_dir_all(dir).expect("mkdir");
    write_png(&dir.join("scene.png"), w, h, &rgba);
    let mut lit = 0usize;
    for px in rgba.chunks(4) {
        if px[0] as u32 + px[1] as u32 + px[2] as u32 > 40 {
            lit += 1;
        }
    }
    eprintln!("scene visual: lit {lit}/{}", w * h);
    assert!(lit > 20_000, "the assembled scene fills the frame: {lit}");
}
