// Visual integration harness for the complete machi pass chain. It is included inside
// view.rs's test module so it can exercise the same private renderer path the widget uses.

fn visual_lines() -> Vec<folia_core::Line> {
    vec![
        folia_core::Line { text: "夜の街に灯りがともる".into(), start: 1.0, end: 5.0, translation: Some("Lights come on in the night town".into()), ..Default::default() },
        folia_core::Line { text: "雨の音がリズムを刻む".into(), start: 6.0, end: 10.0, translation: Some("The sound of rain keeps time".into()), ..Default::default() },
        folia_core::Line { text: "霓虹の影が揺れている".into(), start: 11.0, end: 16.0, translation: Some("Neon shadows are swaying".into()), ..Default::default() },
    ]
}

fn visual_runtime(
    id: MachiSceneId,
    time_of_day: &str,
    weather: &str,
    song_time: f64,
) -> (MachiRuntime, Arc<Mutex<SceneRenderState>>, RuntimeFrame) {
    let seed = "visual-42";
    let lines = visual_lines();
    let palette = palette();
    let (catalog, assemblies) = catalog_for(seed, &lines, &palette);
    let shared = Arc::new(Mutex::new(SceneRenderState::default()));
    shared.lock().unwrap().install_library(seed, song_key(seed, &lines), assemblies);
    let mut tuning = MachiTuning::default();
    tuning.scene = id.as_str().to_string();
    tuning.time_of_day = time_of_day.to_string();
    tuning.weather = weather.to_string();
    tuning.motion = false;
    let config = MachiRuntimeConfig {
        song: MachiSongContext {
            seed: seed.into(),
            lines: lines.clone(),
            title: "夜の歌".into(),
            artist: "Machi Artist".into(),
            album: "Night Album".into(),
            ..Default::default()
        },
        tuning,
        width: 800.0,
        height: 500.0,
        ..Default::default()
    };
    let mut runtime = MachiRuntime::new_ready(config, catalog);
    runtime.request_scene(id, true);
    let input = FrameInput::at(12_000.0, song_time);
    let mut frame = runtime.frame(&input);
    for _ in 0..4 {
        if frame.is_some() { break }
        if let Some(build) = runtime.pump_scene_builder() {
            shared.lock().unwrap().ensure_scene(build, &palette);
            runtime.complete_scene_build(true);
        }
        frame = runtime.frame(&input);
    }
    let frame = frame.unwrap_or_else(|| runtime.advance(&input));
    assert_eq!(frame.scene_id, id, "requested scene is mounted");
    {
        let mut state = shared.lock().unwrap();
        state.ensure_scene(id, &palette);
        apply_scene_direction(&mut state, &runtime, &frame);
    }
    (runtime, shared, frame)
}

fn block_on_test<F: std::future::Future>(future: F) -> F::Output {
    use std::sync::Arc as StdArc;
    use std::task::{Context, Poll, Wake, Waker};
    struct Noop;
    impl Wake for Noop { fn wake(self: StdArc<Self>) {} }
    let waker = Waker::from(StdArc::new(Noop));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn save_visual_png(data: &[u8], width: u32, height: u32, name: &str) {
    let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/machi-visual");
    std::fs::create_dir_all(&out_dir).unwrap();
    let png = out_dir.join(name);
    image::save_buffer(&png, data, width, height, image::ColorType::Rgba8).unwrap();
    eprintln!("saved {}", png.display());
}

fn render_visual(id: MachiSceneId, time_of_day: &str, weather: &str, name: &str) -> Option<(Vec<u8>, u32, u32, usize)> {
    let (runtime, shared, frame) = visual_runtime(id, time_of_day, weather, 7.2);
    let (camera, rig, clear, generation, fx, panel_count) = {
        let state = shared.lock().unwrap();
        let sky = runtime.color("skyBottom");
        let clear = [(sky[0] * 0.55) as f64, (sky[1] * 0.55) as f64, (sky[2] * 0.62) as f64, 1.0];
        let cone_level = f64::from(level(&state, "lamp")).max(f64::from(level(&state, "street")));
        (camera_frame(&frame), light_rig(&state, &runtime, &frame), clear, state.generation, fx_input(&runtime, &frame, cone_level), state.panels.len())
    };
    let owner = Arc::new(AtomicBool::new(true));
    let primitive = Primitive {
        state: shared,
        camera,
        rig,
        clear,
        generation,
        scene_id: id,
        weather_hook: WeatherHook { rain: frame.weather.rain, snow: frame.weather.snow, wetness: frame.weather.wetness },
        fx,
        post: PostFrameSettings::from_runtime(&frame.post, frame.atmosphere.stars, frame.atmosphere.time),
        owner: Arc::downgrade(&owner),
    };
    let Ok((_adapter, device, queue)) = block_on_test(folia_render::backend::device()) else {
        eprintln!("no GPU available; skipping visual render");
        return None;
    };
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&device, &queue, format);
    let width = 800;
    let height = 500;
    renderer.prepare(&device, &queue, &primitive, [width as f32, height as f32], 1.0);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("machi-scene-visual"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.render(&mut encoder, &target, [0, 0, width, height]);
    let bytes_per_row = width * 4;
    let padded = (bytes_per_row + 255) / 256 * 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("machi-visual-readback"),
        size: (padded * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(height) } },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    let mapped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = mapped.clone();
    slice.map_async(wgpu::MapMode::Read, move |_| flag.store(true, std::sync::atomic::Ordering::SeqCst));
    for _ in 0..20_000 {
        let _ = device.poll(wgpu::PollType::Poll);
        if mapped.load(std::sync::atomic::Ordering::SeqCst) { break }
        std::thread::yield_now();
    }
    if !mapped.load(std::sync::atomic::Ordering::SeqCst) { return None }
    let data = slice.get_mapped_range().expect("mapped buffer");
    let mut tight = vec![0u8; (width * height * 4) as usize];
    for row in 0..height {
        let src = (row * padded) as usize;
        let dst = (row * width * 4) as usize;
        tight[dst..dst + (width * 4) as usize].copy_from_slice(&data[src..src + (width * 4) as usize]);
    }
    drop(data);
    readback.unmap();
    save_visual_png(&tight, width, height, name);
    Some((tight, width, height, panel_count))
}

#[test]
fn kowloon_hologram_panel_uses_shader_glitch_mode() {
    let (runtime, shared, frame) = visual_runtime(MachiSceneId::Kowloon, "night", "rain", 7.2);
    // The first non-immediate frame starts the text-switch tear; the pending repaint lands
    // only after the envelope crosses t=0.4, exactly as in the original. Advance the same
    // frame far enough for the harness to inspect the repainted texture rather than the
    // intentionally blank pre-switch panel.
    for _ in 0..24 {
        let mut state = shared.lock().unwrap();
        apply_scene_direction(&mut state, &runtime, &frame);
    }
    let state = shared.lock().unwrap();
    let panel = state.panels.iter().find(|panel| panel.key == "kowloon-hologram").expect("hologram panel");
    assert_eq!(panel.params[0], 3.0, "hologram shader mode");
    assert!((panel.params[3] - (3.0 / 1.1) as f32).abs() < 1e-5, "panel aspect reaches the shader");
    assert!(panel.tint[1] > panel.tint[0], "cyan hologram colour, not a white level-only tint");
    assert!(panel.rgba.chunks_exact(4).any(|px| px[0] > 200), "white text is present in the texture");
}

#[test]
fn lyric_and_led_panels_carry_original_shader_uniforms() {
    let (_runtime, shared, frame) = visual_runtime(MachiSceneId::Konbini, "night", "rain", 7.2);
    let state = shared.lock().unwrap();
    let lyric = state.panels.iter().find(|panel| panel.key.starts_with("machi-lyric-screen-")).expect("lyric panel");
    assert_eq!(lyric.params[0], 2.0, "lyric shader mode");
    assert_eq!(lyric.width, crate::styles::machi::lyric_screen::TEXTURE_WIDTH as u32);
    assert_eq!(lyric.height % 2, 0, "texture is the original's two vertical halves");
    assert_eq!(lyric.fx[0][3], crate::styles::machi::lyric_screen::CELLS_X as f32, "horizontal pixel cells");
    assert!(lyric.fx[1][3] > 1.0, "vertical cell count reaches the shader");
    assert!(lyric.fx[0][0] <= lyric.fx[0][1] && lyric.fx[0][1] <= lyric.fx[0][2], "row bottoms are ordered");
    assert!(lyric.fx[1][0] >= 0.0 && lyric.fx[1][2] <= 1.0, "row reveals normalized");
    assert!(lyric.fx[2][0] > 0.0 && lyric.fx[2][2] > 0.0, "lit gain and brightness present");
    assert!(lyric.tint.iter().take(3).any(|channel| *channel > 0.0), "moon sheen colour reaches the shader");
    assert!(lyric.rgba.chunks_exact(4).any(|px| px[3] > 0), "per-glyph board texture painted");

    let led = state.panels.iter().find(|panel| panel.key == "konbini-led").expect("konbini LED panel");
    assert_eq!(led.params[0], 1.0, "LED dot-matrix shader mode");
    assert_eq!(led.width, crate::styles::machi::led_strip::TEXTURE_WIDTH as u32);
    assert_eq!(led.height, crate::styles::machi::led_strip::TEXTURE_HEIGHT as u32);
    assert!(led.params[2] > 0.0 && led.params[2] <= 1.0, "used texture fraction");
    assert!(led.params[3] > 0.0 && led.params[3] <= 4.0, "wrapped horizontal window");
    assert_eq!(led.fx[0][0], 18.0, "konbini vertical dot count");
    assert!(led.fx[0][1] > 1.0 && led.fx[0][2] >= 0.9, "aspect and audio brightness");
    let opaque_black = led.rgba.chunks_exact(4).any(|px| px[3] == 255 && px[0] == 0);
    let white_text = led.rgba.chunks_exact(4).any(|px| px[0] > 200 && px[3] > 0);
    assert!(opaque_black && white_text, "black strip with white text is painted for dot sampling");
    assert_eq!(frame.scene_id, MachiSceneId::Konbini);
}

#[test]
fn full_scenes_render_signs_weather_pools_and_save_pngs() {
    let _gpu_serial = crate::gpu_test_lock();
    for (id, time, weather, name) in [
        (MachiSceneId::Konbini, "night", "rain", "integration-konbini-night-rain.png"),
        (MachiSceneId::Station, "dusk", "clear", "integration-station-dusk.png"),
        (MachiSceneId::Kowloon, "night", "rain", "integration-kowloon-night-neon.png"),
    ] {
        let Some((pixels, width, height, panels)) = render_visual(id, time, weather, name) else { continue };
        let lit = pixels.chunks_exact(4).filter(|px| px[0].max(px[1]).max(px[2]) > 45).count();
        assert!(lit > width as usize * height as usize / 8, "{name}: substantial lit scene, {lit}px");
        assert!(panels >= 8, "{name}: sign and pool panels wired, {panels}");
    }
}
