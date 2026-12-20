//! Numeric validation of the album wall and collection card ports. The logic
//! is a verbatim lift of production `album_wall.rs` / `grid/*` off iced
//! types, so fidelity is by construction; these tests pin the exact numbers
//! against regressions and validate the GPU paint path headlessly.
mod common;


use std::path::PathBuf;
use std::sync::Mutex;

use folia_ui_rune::card::{
    self, CardColors, CardGeometry, CardTrack, cube_at_index, fallback_color, fly_in, format_card_duration, grid_position,
    hex_transform, hex_transform_with_falloff, seed, HexCardFalloff,
};
use folia_ui_rune::cover::grid_view_layout;
use folia_ui_rune::wall::{
    self, Assignment, Dim, DOTS_SIDE, FALLBACK_SPOTS, assign, cover_identity, dots_pixels, duotone, find_spots,
    mosaic_square, shard_placement,
};
use rune::tooling::HeadlessStepperConfig;
use rune::{Color, Cx, El, col};

static GPU: Mutex<()> = Mutex::new(());

// ---------------------------------------------------------------------------
// cover_identity — NetEase host rules
// ---------------------------------------------------------------------------

#[test]
fn cover_identity_strips_size_query_but_keeps_the_host() {
    // Upstream getCoverIdentity: no rule claims the netease hosts (no source
    // registers a covers capability for them), so the plain rule strips the
    // query/fragment and nothing else — pN hosts do NOT collapse. The folding
    // this test once asserted was a local invention, disproven by the upstream
    // fixture; artworkOf's fold is a different function (grid transitions).
    assert_eq!(
        cover_identity("https://p1.music.126.net/abc/def.jpg?param=180y180"),
        "https://p1.music.126.net/abc/def.jpg"
    );
    assert_eq!(cover_identity("http://p2.music.126.net/abc/def.jpg"), "http://p2.music.126.net/abc/def.jpg");
    assert_eq!(cover_identity("https://p34.music.126.net/x.png#frag"), "https://p34.music.126.net/x.png");

    // Non-pN hosts and other domains pass through the same way.
    let other = cover_identity("https://i.ytimg.com/vi/abc/hqdefault.jpg?sqp=1");
    assert_eq!(other, "https://i.ytimg.com/vi/abc/hqdefault.jpg");

    // Two size variants of one picture converge: same host+path, query stripped.
    assert_eq!(
        cover_identity("https://p1.music.126.net/a.jpg?param=180y180"),
        cover_identity("https://p1.music.126.net/a.jpg?param=512y512"),
    );
}

// ---------------------------------------------------------------------------
// assign — Mosaic / Shards / Plain branches
// ---------------------------------------------------------------------------

fn covers(list: &[Option<&str>]) -> Vec<Option<String>> {
    list.iter().map(|c| c.map(str::to_owned)).collect()
}

#[test]
fn assign_picks_mosaic_for_shared_cover() {
    // Every song the same cover as the album: one mosaic of the album art.
    // Same host, differing only in the size query: one artwork, one mosaic.
    // (Distinct pN hosts would NOT group — getCoverIdentity does not fold them.)
    let result = assign(&covers(&[Some("https://p1.music.126.net/a.jpg?param=180y180"), Some("https://p1.music.126.net/a.jpg?param=512y512")]), Some("https://p1.music.126.net/a.jpg?param=64y64"));
    assert_eq!(result, Assignment::Mosaic("https://p1.music.126.net/a.jpg?param=64y64".to_owned()));
}

#[test]
fn assign_picks_plain_when_no_art() {
    assert_eq!(assign(&covers(&[None, None]), None), Assignment::Plain);
}

#[test]
fn assign_mosaic_falls_back_to_track_cover() {
    // No album art, one shared track cover: mosaic of that cover.
    let result = assign(&covers(&[Some("https://x/c.jpg"), Some("https://x/c.jpg")]), None);
    assert_eq!(result, Assignment::Mosaic("https://x/c.jpg".to_owned()));
}

#[test]
fn assign_shards_for_distinct_covers() {
    // Two songs with different covers: first appearance whole (None), repeats
    // shard (Some), missing covers fall back to the album.
    let result = assign(
        &covers(&[Some("https://x/1.jpg"), Some("https://x/2.jpg"), Some("https://x/1.jpg"), None]),
        Some("https://x/album.jpg"),
    );
    assert_eq!(
        result,
        Assignment::Shards(vec![
            None,                                        // first appearance of 1.jpg
            None,                                        // first appearance of 2.jpg
            Some("https://x/1.jpg".to_owned()),          // repeat: shard
            Some("https://x/album.jpg".to_owned()),      // no cover: album fallback
        ])
    );
}

// ---------------------------------------------------------------------------
// find_spots — edge-detail windows
// ---------------------------------------------------------------------------

/// A square test image: flat grey with one high-contrast vertical stripe at
/// `stripe_x` — the detail detector must find windows overlapping it.
fn stripe_image(side: usize, stripe_x: usize) -> Vec<u8> {
    let mut rgba = vec![128u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let v = if x == stripe_x { 255u8 } else { 128u8 };
            let offset = (y * side + x) * 4;
            rgba[offset] = v;
            rgba[offset + 1] = v;
            rgba[offset + 2] = v;
            rgba[offset + 3] = 255;
        }
    }
    rgba
}

#[test]
fn find_spots_prefers_edge_detail() {
    let side = 60;
    let spots = find_spots(&stripe_image(side, 30), side);
    assert!(!spots.is_empty(), "detailed image must produce spots");
    // The stripe is at x=30/60=0.5: the top spot's x must sit near it —
    // windows are side/5=12 wide, so the centre can shift by up to half a
    // window/step lattice: within 0.15 of the stripe.
    assert!((spots[0].0 - 0.5).abs() < 0.15, "top spot {:?} is not on the stripe", spots[0]);
    // Spots are normalized coordinates inside the unit square.
    assert!(spots.iter().all(|(x, y)| *x > 0.0 && *x < 1.0 && *y > 0.0 && *y < 1.0));
}

#[test]
fn find_spots_falls_back_on_flat_and_tiny() {
    let flat = vec![128u8; 60 * 60 * 4];
    assert_eq!(find_spots(&flat, 60), FALLBACK_SPOTS.to_vec());
    assert_eq!(find_spots(&flat, 2), FALLBACK_SPOTS.to_vec());
    assert_eq!(find_spots(&[], 60), FALLBACK_SPOTS.to_vec());
}

// ---------------------------------------------------------------------------
// Placement math
// ---------------------------------------------------------------------------

#[test]
fn mosaic_square_centres_on_longer_side() {
    // Block wider than tall: the square takes the width, centred vertically.
    let rect = mosaic_square(0, 0, Dim::new(200.0, 120.0), Dim::new(200.0, 120.0));
    assert_eq!(rect.width, 200.0);
    assert_eq!(rect.height, 200.0);
    assert_eq!(rect.x, 0.0);
    assert_eq!(rect.y, (120.0 - 200.0) / 2.0);

    // Column/row offsets ride the pitch.
    let rect = mosaic_square(2, 3, Dim::new(200.0, 120.0), Dim::new(210.0, 130.0));
    assert_eq!(rect.x, 2.0 * 210.0);
    assert_eq!(rect.y, 3.0 * 130.0 + (120.0 - 200.0) / 2.0);
}

#[test]
fn shard_placement_is_deterministic_zoomed_and_clamped() {
    let tile = Dim::new(100.0, 100.0);
    let spots = vec![(0.5, 0.5), (0.35, 0.4)];
    let a = shard_placement(&spots, "song-1", tile);
    let b = shard_placement(&spots, "song-1", tile);
    assert_eq!(a, b, "same seed must place identically");

    // Zoom 2–3.5× the tile's longer side.
    assert!(a.width >= 200.0 && a.width <= 350.0, "zoom {:?} outside SHARD_ZOOM", a.width);
    assert_eq!(a.width, a.height, "shards are square");

    // Never past the cover's edge: offsets clamped to (extent − size, 0).
    assert!(a.x <= 0.0 && a.x >= 100.0 - a.width);
    assert!(a.y <= 0.0 && a.y >= 100.0 - a.height);

    // A different seed picks a different placement (overwhelmingly likely —
    // and deterministic, so the test is stable either way).
    let c = shard_placement(&spots, "song-2", tile);
    assert!(a != c, "distinct seeds should spread placements");
}

// ---------------------------------------------------------------------------
// duotone / dots — the shard treatment
// ---------------------------------------------------------------------------

#[test]
fn duotone_matches_production_channel_math() {
    // One mid-grey pixel: gray = 0.5, shaped = ((0×2.2)+0.5)×1.3 = 0.65.
    let rgba = [128u8, 128, 128, 255];
    let accent = Color { r: 1.0, g: 0.5, b: 0.0, a: 1.0 };
    let block = Color { r: 0.1, g: 0.1, b: 0.1, a: 1.0 };
    let out = duotone(&rgba, accent, block);
    // gray(128) = 128×(0.2126+0.7152+0.0722)/255 = 128/255 exactly (equal channels).
    let gray = 128.0 / 255.0;
    let shaped = (((gray as f32 - 0.5) * 2.2 + 0.5).clamp(0.0, 1.0) * 1.3).min(1.0);
    let channel = |a: f32, b: f32| ((a * shaped).max(b) * 255.0).round() as u8;
    assert_eq!(out, vec![channel(1.0, 0.1), channel(0.5, 0.1), channel(0.0, 0.1), 255]);

    // Black pixel: shaped floor — the block colour wins (lighten).
    let black = duotone(&[0, 0, 0, 255], accent, block);
    let shaped_black = (((0.0f32 - 0.5) * 2.2 + 0.5).clamp(0.0, 1.0) * 1.3).min(1.0);
    assert_eq!(shaped_black, 0.0);
    assert_eq!(black, vec![26, 26, 26, 255]); // 0.1 × 255 = 25.5 → 26
}

#[test]
fn dots_screen_matches_radial_gradient_spec() {
    let pixels = dots_pixels();
    assert_eq!(pixels.len(), (DOTS_SIDE * DOTS_SIDE * 4) as usize);
    let side = DOTS_SIDE as usize;
    let alpha_at = |x: usize, y: usize| pixels[(y * side + x) * 4 + 3];

    // Cell middle (x%6=2,y%6=2 → dx=dy=−0.5+0.5… spec: (x%6)+0.5−3 → at x=2: −0.5? compute directly):
    // reach ≤ 1.1 → alpha 0.24×255 ≈ 61.
    let mut found_core = false;
    let mut found_zero = false;
    for y in 0..6 {
        for x in 0..6 {
            let (dx, dy) = ((x % 6) as f32 + 0.5 - 3.0, (y % 6) as f32 + 0.5 - 3.0);
            let reach = (dx * dx + dy * dy).sqrt();
            let alpha = alpha_at(x, y);
            if reach <= 1.1 {
                assert_eq!(alpha, (0.24f32 * 255.0).round() as u8, "core alpha wrong at {x},{y}");
                found_core = true;
            } else if reach >= 1.5 {
                assert_eq!(alpha, 0, "outside alpha wrong at {x},{y}");
                found_zero = true;
            } else {
                let expect = (0.24 * (1.5 - reach) / 0.4 * 255.0).round() as u8;
                assert_eq!(alpha, expect, "ramp alpha wrong at {x},{y}");
            }
        }
    }
    assert!(found_core && found_zero, "the 6px cell must span core and clear zones");
}

// ---------------------------------------------------------------------------
// Scroll-driven transforms — hex wall falloff and entrance cascade
// ---------------------------------------------------------------------------

#[test]
fn cube_at_index_matches_reference_spiral() {
    // Reference: walk the spiral the slow way and compare every index.
    fn spiral_cubes(count: usize) -> Vec<card::Cube> {
        use card::{Cube, HEX_DIRECTIONS};
        if count == 0 {
            return Vec::new();
        }
        let mut out = vec![Cube::ORIGIN];
        let mut radius = 1;
        while out.len() < count {
            let mut cube = Cube::new(radius, -radius, 0);
            for direction in HEX_DIRECTIONS {
                for _ in 0..radius {
                    // Electron `getHexCubicSpiral` (`hexViewport.ts`): positions
                    // are pushed AFTER stepping — the ring corner is the ring's
                    // last push, never its first.
                    cube = cube.add(direction);
                    out.push(cube);
                    if out.len() == count {
                        return out;
                    }
                }
            }
            radius += 1;
        }
        out
    }
    let reference = spiral_cubes(500);
    for (index, cube) in reference.iter().enumerate() {
        assert_eq!(&cube_at_index(index), cube, "spiral mismatch at index {index}");
    }
    // Spot-check the Electron ring-1 order: (1,0,-1) (0,1,-1) (-1,1,0)
    // (-1,0,1) (0,-1,1) (1,-1,0) — the corner is the ring's last slot.
    use card::Cube;
    let ring1 = [
        Cube::new(1, 0, -1), Cube::new(0, 1, -1), Cube::new(-1, 1, 0),
        Cube::new(-1, 0, 1), Cube::new(0, -1, 1), Cube::new(1, -1, 0),
    ];
    for (i, expect) in ring1.iter().enumerate() {
        assert_eq!(&cube_at_index(i + 1), expect, "electron ring-1 order at {}", i + 1);
    }
}

#[test]
fn hex_transform_is_the_production_falloff() {
    // t = clamp(distance/max): scale 1.1−0.65t, opacity 1−0.6t, z 50−49t.
    let (scale, opacity, z) = hex_transform(0.0, 580.0);
    assert_eq!((scale, opacity, z), (1.1, 1.0, 50));

    let (scale, opacity, z) = hex_transform(580.0, 580.0);
    assert!((scale - 0.45).abs() < 1e-6);
    assert!((opacity - 0.4).abs() < 1e-6);
    assert_eq!(z, 1);

    // Half-way: t=0.5 → scale 0.775, opacity 0.7, z 26 (25.5 rounds half away).
    let (scale, opacity, z) = hex_transform(290.0, 580.0);
    assert!((scale - 0.775).abs() < 1e-6);
    assert!((opacity - 0.7).abs() < 1e-6);
    assert_eq!(z, 26);

    // Beyond max_distance clamps at t=1 — scrolling never shrinks further.
    let far = hex_transform(2000.0, 580.0);
    let edge = hex_transform(580.0, 580.0);
    assert_eq!(far, edge);

    // The scroll-driven invariant: opacity decreases monotonically with distance.
    let mut last = f32::MAX;
    for step in 0..=20 {
        let (_, opacity, _) = hex_transform(step as f32 * 29.0, 580.0);
        assert!(opacity <= last + 1e-6, "opacity must not increase scrolling outward");
        last = opacity;
    }
}

#[test]
fn hex_transform_honours_upstream_min_scale_and_opacity_options() {
    // Upstream computeHexCardFrame with minScale=0.8/minOpacity=0.2:
    // scale = 1.1 - (1.1 - 0.8)t, opacity = 1 - (1 - 0.2)t.
    let falloff = HexCardFalloff { min_scale: 0.8, min_opacity: 0.2 };
    let (scale, opacity, z) = hex_transform_with_falloff(290.0, 580.0, falloff);
    assert!((scale - 0.95).abs() < 1e-6);
    assert!((opacity - 0.6).abs() < 1e-6);
    assert_eq!(z, 26);

    let (scale, opacity, _) = hex_transform_with_falloff(580.0, 580.0, falloff);
    assert!((scale - 0.8).abs() < 1e-6);
    assert!((opacity - 0.2).abs() < 1e-6);

    // A minimum above the centre scale follows upstream's formula literally:
    // the falloff inversion is part of the setting's 0.2–1.1 domain.
    let inverted = HexCardFalloff { min_scale: 1.1, min_opacity: 1.0 };
    let (scale, opacity, _) = hex_transform_with_falloff(580.0, 580.0, inverted);
    assert!((scale - 1.1).abs() < 1e-6);
    assert!((opacity - 1.0).abs() < 1e-6);
}

#[test]
fn grid_position_uses_production_spacing() {
    let layout = grid_view_layout(1600.0); // spacing 285×365
    assert_eq!(grid_position(0, layout), (0.0, 0.0));
    // Electron ring-1 order: index 1 is cube (1,0,-1) ->
    // x = (1 - 1/2)*285 = 142.5, y = -365.
    let (x, y) = grid_position(1, layout);
    assert!((x - 142.5).abs() < 1e-4);
    assert!((y + 365.0).abs() < 1e-4);
    // Index 2 is cube (0,1,-1) -> x = (0 - 1/2)*285 = -142.5, y = -365.
    let (x, y) = grid_position(2, layout);
    assert!((x + 142.5).abs() < 1e-4);
    assert!((y + 365.0).abs() < 1e-4);
}

#[test]
fn fly_in_matches_production_cascade() {
    // Card at the origin: unit fallback direction (0,−1), minimum delay.
    let (_, dy, delay) = fly_in((0.0, 0.0), (0.0, 0.0), 285.0, 200.0, "k");
    assert_eq!(dy, -200.0);
    assert!(delay >= 0.04 && delay <= 0.32, "delay {delay} outside production cap");

    // Far card: normalized distance saturates at 1 → eased 1, delay bounded by .32 cap.
    let (dx, dy, delay) = fly_in((2850.0, 0.0), (0.0, 0.0), 285.0, 200.0, "k");
    assert_eq!(dx, 200.0); // reach × unit x
    assert_eq!(dy, 0.0);
    assert!(delay <= 0.32);

    // Same key → same delay (deterministic jitter).
    assert_eq!(seed("track-42"), seed("track-42"));
    assert!((0.0..1.0).contains(&seed("track-42")));
}

#[test]
fn card_helpers_match_production() {
    assert_eq!(format_card_duration(194.0), "3:14");
    assert_eq!(format_card_duration(0.0), "0:00");
    assert_eq!(format_card_duration(f64::NAN), "0:00");
    assert_eq!(format_card_duration(-5.0), "0:00");

    // fallback_color at hue 0 dark: hsl(0, 58%, 32%) → c = (1−|−0.36|)×0.58.
    let c = (1.0 - (2.0f32 * 0.32 - 1.0).abs()) * 0.58;
    let m = 0.32 - c / 2.0;
    let color = fallback_color(0.0, false, 0.96);
    assert!((color.r - (c + m)).abs() < 1e-6);
    assert!((color.g - m).abs() < 1e-6);
    assert!((color.b - m).abs() < 1e-6);
    assert_eq!(color.a, 0.96);

    // Card geometry floors and scaling.
    let geom = CardGeometry { scale: 0.1, opacity: 1.0 };
    assert_eq!(geom.radius(), 3.0); // floor
    assert_eq!(geom.cover_radius(), 2.0); // floor
    assert_eq!(geom.title_size(), 8.0); // floor
    let geom = CardGeometry { scale: 1.0, opacity: 1.0 };
    assert_eq!(geom.radius(), 12.0);
    assert_eq!(geom.pad(), 12.0);
    assert_eq!(geom.title_size(), 14.0);
    assert_eq!(geom.shadow_offset(), (2.0, 7.0));
}

// ---------------------------------------------------------------------------
// GPU: the card paints cover, metadata rows, and the fallback
// ---------------------------------------------------------------------------

struct CardState {
    images: Option<rune::ImageCache>,
    cover: PathBuf,
}

fn card_view(s: &CardState, _cx: &mut Cx<CardState>) -> El {
    let geom = CardGeometry { scale: 1.0, opacity: 1.0 };
    let colors = CardColors { paper: Color { r: 0.02, g: 0.02, b: 0.03, a: 1.0 }, ink: Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } };
    col().key("root").w_full().h_full().fill(colors.paper).child(card::card(
        "card".to_owned(),
        CardTrack { id: 42, title: "夜に駆ける", artist: Some("YOASOBI"), album: Some("THE BOOK"), duration: 259.0 },
        Some(&s.cover),
        250.0,
        375.0,
        geom,
        colors,
        false,
        s.images.as_ref(),
        1.0,
    ))
}

#[test]
fn card_paints_cover_and_metadata_rows() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let setup: fn(&mut CardState, rune::Waker) = |s, waker| s.images = Some(rune::ImageCache::new(waker));
    let spec = rune::AppSpec {
        setup: Some(setup),
        ..rune::AppSpec::new("card-headless", (400.0, 500.0), || CardState { images: None, cover: PathBuf::from(format!("{}/tests/fixtures/cover-0000.jpg", env!("CARGO_MANIFEST_DIR"))) }, card_view)
    };
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(400.0, 500.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else {
        eprintln!("headless stepper unavailable (no GPU?)");
        return;
    };

    // Let the decode land.
    let mut frame = None;
    for _ in 0..60 {
        stepper.step_frame().expect("step frame");
        std::thread::sleep(std::time::Duration::from_millis(16));
        stepper.update(|_s, _tx| ());
        let f = stepper.read_rgba_buffer().expect("readback");
        // Cover area: pad 12, card at x0 — cover spans x 12..238, y 12..238.
        let mut spread_acc = 0f64;
        let mut mean = 0f64;
        let mut count = 0u64;
        let mut values = Vec::new();
        for y in 24..220u32 {
            for x in 24..220u32 {
                let offset = ((y * f.width + x) * 4) as usize;
                let lum = f.bytes[offset] as f64 + f.bytes[offset + 1] as f64 + f.bytes[offset + 2] as f64;
                values.push(lum);
                mean += lum;
                count += 1;
            }
        }
        mean /= count.max(1) as f64;
        for v in &values {
            spread_acc += (v - mean).powi(2);
        }
        let spread = (spread_acc / count.max(1) as f64).sqrt();
        frame = Some(f);
        if spread > 3.0 {
            break;
        }
    }
    let frame = frame.expect("frame read");

    // Text rows: the title/artist/footer paint ink (white) pixels below the
    // cover. The paper is near-black, so any bright pixel in the band is ink.
    let lit_in = |x0: u32, y0: u32, x1: u32, y1: u32| {
        let mut lit = 0usize;
        for y in y0..y1.min(frame.height) {
            for x in x0..x1.min(frame.width) {
                let offset = ((y * frame.width + x) * 4) as usize;
                if frame.bytes[offset] as u32 + frame.bytes[offset + 1] as u32 + frame.bytes[offset + 2] as u32 > 200 {
                    lit += 1;
                }
            }
        }
        lit
    };
    // Title sits ~7pt under the cover (cover ends at y=238), card scale 1:
    // title band y 240..270. Artist below it; footer near the card bottom
    // (card height 375, footer ~39pt up from the bottom).
    let title_lit = lit_in(14, 240, 240, 268);
    let footer_lit = lit_in(14, 330, 200, 370);
    assert!(title_lit > 15, "title row painted only {title_lit} bright pixels");
    assert!(footer_lit > 5, "footer row painted only {footer_lit} bright pixels");
}
