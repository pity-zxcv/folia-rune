// Density-cause isolation probe: rasterizes the inkcmp strings in a 2x2 matrix of
// hinting on/off x integer/fractional positioning, to identify what makes the port
// ~14-30% denser than Chromium.
use folia_render_text::font::{font_system, Font, Weight};
use folia_render_text::glyphs::shape;
use cosmic_text::{CacheKey, CacheKeyFlags, fontdb, SwashCache, SwashContent};

fn raster_variant(text: &str, px: f32, font: Font, hint: bool, fractional: bool) -> (u32, f64, u32) {
    let shaped = shape(text, px, font);
    let mut raster = SwashCache::new();
    let mut fonts = font_system().write().unwrap();
    let system = &mut *fonts;
    let width = (shaped.width.ceil() as u32 + 20).max(1);
    let height = (px * 1.6).ceil() as u32 + 20;
    let mut coverage = vec![0u8; (width * height) as usize];
    let band_centre = height as f32 * 0.5;
    for glyph in &shaped.glyphs {
        let pen_x = glyph.x + 10.0;
        let baseline_y = band_centre + glyph.y;
        let (fx, fy, ox, oy) = if fractional {
            let rx = pen_x.fract();
            let ry = baseline_y.fract();
            (rx, ry, pen_x.floor() as i32, baseline_y.floor() as i32)
        } else {
            (0.0f32, 0.0f32, pen_x.round() as i32, baseline_y.round() as i32)
        };
        let flags = if hint { glyph.flags } else { glyph.flags | CacheKeyFlags::DISABLE_HINTING };
        let (cache_key, _, _) =
            CacheKey::new(glyph.font, glyph.id, px, (fx, fy), fontdb::Weight(glyph.weight), flags);
        let Some(image) = raster.get_image_uncached(system, cache_key) else { continue };
        let (bw, bh) = (image.placement.width as i32, image.placement.height as i32);
        if bw == 0 || bh == 0 { continue }
        let data = match image.content {
            SwashContent::Mask => image.data,
            SwashContent::Color => image.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
            SwashContent::SubpixelMask => image.data.as_chunks::<4>().0.iter().map(|p| p[1]).collect(),
        };
        let origin_x = ox + image.placement.left;
        let origin_y = oy - image.placement.top;
        for row in 0..bh {
            for column in 0..bw {
                let dx = origin_x + column;
                let dy = origin_y + row;
                if dx < 0 || dy < 0 || dx >= width as i32 || dy >= height as i32 { continue }
                let src = data[(row * bw + column) as usize];
                let dst = &mut coverage[(dy as u32 * width + dx as u32) as usize];
                *dst = (*dst).max(src);
            }
        }
    }
    let mut inked = 0u32; let mut mass = 0f64;
    let mut maxx = 0u32; let mut minx = u32::MAX;
    for y in 0..height {
        for x in 0..width {
            let v = coverage[(y * width + x) as usize];
            if v > 8 {
                inked += 1;
                mass += v as f64 / 255.0;
                if x < minx { minx = x }
                if x > maxx { maxx = x }
            }
        }
    }
    let _ = (minx, maxx);
    (inked, mass, inked)
}

fn main() {
    folia_render_text::typeface::install();
    // focused set: 12px and 16px Segoe latin regular + bold, plus CJK control
    let cases = [
        ("Segoe UI", 12.0f32, Weight::Normal, "Settings"),
        ("Segoe UI", 12.0, Weight::Normal, "Now Playing"),
        ("Segoe UI", 12.0, Weight::Normal, "lllliiiiwwwwmmmm"),
        ("Segoe UI", 16.0, Weight::Normal, "Settings"),
        ("Segoe UI", 12.0, Weight::Bold, "Settings"),
        ("Microsoft YaHei UI", 12.0, Weight::Normal, "正在播放"),
    ];
    for (fam, size, wt, s) in cases {
        let font = Font { weight: wt, ..Font::with_name(fam) };
        for (hint, frac, label) in [
            (true, false, "hint+int  (current port)"),
            (true, true, "hint+frac"),
            (false, false, "nohint+int"),
            (false, true, "nohint+frac"),
        ] {
            let (inked, mass, _) = raster_variant(s, size, font, hint, frac);
            let density = if inked > 0 { mass / inked as f64 } else { 0.0 };
            println!("{}|{}|{}|{}|inked={}|mass={:.1}|density={:.3}", fam, size as u32, s, label, inked, mass, density);
        }
    }
}
