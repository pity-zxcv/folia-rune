// Does supersampled rasterization (render large, box-downsample) reproduce Chromium's spread?
use folia_render_text::font::{font_system, Font, Weight};
use folia_render_text::glyphs::shape;
use cosmic_text::{CacheKey, fontdb, SwashCache, SwashContent};

fn raster_at(text: &str, px: f32, font: Font, scale: f32) -> (Vec<u8>, u32, u32, f32) {
    let shaped = shape(text, px * scale, font);
    let mut raster = SwashCache::new();
    let mut fonts = font_system().write().unwrap();
    let system = &mut *fonts;
    let width = (shaped.width.ceil() as u32 + 20);
    let height = ((px * scale) * 1.6).ceil() as u32 + 20;
    let mut coverage = vec![0u8; (width * height) as usize];
    let band_centre = height as f32 * 0.5;
    for glyph in &shaped.glyphs {
        let pen_x = glyph.x + 10.0;
        let baseline_y = band_centre + glyph.y;
        let fx = pen_x.fract(); let fy = baseline_y.fract();
        let ox = pen_x.floor() as i32; let oy = baseline_y.floor() as i32;
        let (cache_key, _, _) =
            CacheKey::new(glyph.font, glyph.id, px * scale, (fx, fy), fontdb::Weight(glyph.weight), glyph.flags);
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
                let dx = origin_x + column; let dy = origin_y + row;
                if dx < 0 || dy < 0 || dx >= width as i32 || dy >= height as i32 { continue }
                let src = data[(row * bw + column) as usize];
                let dst = &mut coverage[(dy as u32 * width + dx as u32) as usize];
                *dst = (*dst).max(src);
            }
        }
    }
    (coverage, width, height, shaped.width)
}

fn downsample(cov: &[u8], w: u32, h: u32, factor: u32) -> (Vec<u8>, u32, u32) {
    let ow = w / factor; let oh = h / factor;
    let mut out = vec![0u8; (ow * oh) as usize];
    for y in 0..oh {
        for x in 0..ow {
            let mut sum = 0u32;
            for dy in 0..factor { for dx in 0..factor {
                sum += cov[((y * factor + dy) * w + (x * factor + dx)) as usize] as u32;
            }}
            out[(y * ow + x) as usize] = (sum / (factor * factor)) as u8;
        }
    }
    (out, ow, oh)
}

fn stats(cov: &[u8]) -> (u32, f64, f64) {
    let mut inked = 0u32; let mut mass = 0f64;
    for &v in cov { if v > 8 { inked += 1; mass += v as f64 / 255.0; } }
    (inked, mass, if inked > 0 { mass / inked as f64 } else { 0.0 })
}

fn main() {
    folia_render_text::typeface::install();
    let cases = [
        ("Segoe UI", 12.0f32, "Settings", 231u32, 110.1f64, 0.477f64),
        ("Segoe UI", 12.0, "Now Playing", 363, 157.5, 0.434),
        ("Segoe UI", 12.0, "lllliiiiwwwwmmmm", 534, 217.8, 0.408),
        ("Microsoft YaHei UI", 12.0, "正在播放", 353, 200.3, 0.568),
        ("Segoe UI", 14.0, "Settings", 285, 141.0, 0.495),
    ];
    for (fam, size, s, c_inked, c_mass, c_den) in cases {
        let font = Font { weight: Weight::Normal, ..Font::with_name(fam) };
        for scale in [2.0f32] {
            let (cov, w, h, _adv) = raster_at(s, size, font, scale);
            let (cov, w, h, label) = if scale > 1.0 {
                let (d, ow, oh) = downsample(&cov, w - w % scale as u32, h - h % scale as u32, scale as u32);
                (d, ow, oh, format!("{}x+boxdown", scale as u32))
            } else { (cov, w, h, "1x direct".to_string()) };
            let _ = (w, h);
            let (inked, mass, den) = stats(&cov);
            println!("{}|{}|{}|{}|inked={} (chromium {})|mass={:.1} (chromium {})|density={:.3} (chromium {})",
                fam, size as u32, s, label, inked, c_inked, mass, c_mass, den, c_den);
        }
    }
}
