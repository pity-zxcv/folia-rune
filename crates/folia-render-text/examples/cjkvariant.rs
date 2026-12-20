// CJK variant selection: which downsample variant brings YaHei 12px closest to
// chromium (inked=353 mass=200.3 density=0.568) without breaking latin?
use folia_render_text::font::{font_system, Font, Weight};
use folia_render_text::glyphs::shape;
use cosmic_text::{CacheKey, fontdb, SwashCache, SwashContent};

fn raster2x(text: &str, px: f32, font: Font) -> (Vec<u8>, u32, u32, i32, i32) {
    let shaped = shape(text, px * 2.0, font);
    let mut raster = SwashCache::new();
    let mut fonts = font_system().write().unwrap();
    let system = &mut *fonts;
    let width = shaped.width.ceil() as u32 + 20;
    let height = ((px * 2.0) * 1.6).ceil() as u32 + 20;
    let mut coverage = vec![0u8; (width * height) as usize];
    let band_centre = height as f32 * 0.5;
    for glyph in &shaped.glyphs {
        let pen_x = glyph.x + 10.0;
        let baseline_y = band_centre + glyph.y;
        let (cache_key, _, _) =
            CacheKey::new(glyph.font, glyph.id, px * 2.0, (pen_x.fract(), baseline_y.fract()), fontdb::Weight(glyph.weight), glyph.flags);
        let Some(image) = raster.get_image_uncached(system, cache_key) else { continue };
        let (bw, bh) = (image.placement.width as i32, image.placement.height as i32);
        if bw == 0 || bh == 0 { continue }
        let data = match image.content {
            SwashContent::Mask => image.data,
            SwashContent::Color => image.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
            SwashContent::SubpixelMask => image.data.as_chunks::<4>().0.iter().map(|p| p[1]).collect(),
        };
        let origin_x = pen_x.floor() as i32 + image.placement.left;
        let origin_y = baseline_y.floor() as i32 - image.placement.top;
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
    (coverage, width, height, 0, 0)
}

fn stats(cov: &[u8], w: u32, h: u32) -> (u32, f64, f64) {
    let mut inked = 0u32; let mut mass = 0f64;
    for y in 0..h { for x in 0..w {
        let v = cov[(y * w + x) as usize];
        if v > 8 { inked += 1; mass += v as f64 / 255.0; }
    }}
    (inked, mass, if inked > 0 { mass / inked as f64 } else { 0.0 })
}

// box-downsample 2x2, aligned so input pixel pairs start at even coords
fn down2(cov: &[u8], w: u32, h: u32) -> Vec<u8> {
    let ow = w / 2; let oh = h / 2;
    let mut out = vec![0u8; (ow * oh) as usize];
    for y in 0..oh { for x in 0..ow {
        let s = cov[((y*2)*w + x*2) as usize] as u32 + cov[((y*2)*w + x*2+1) as usize] as u32
              + cov[((y*2+1)*w + x*2) as usize] as u32 + cov[((y*2+1)*w + x*2+1) as usize] as u32;
        out[(y*ow+x) as usize] = (s/4) as u8;
    }}
    out
}

// x-only box downsample (image stays 2x tall — then take every other row to simulate y-hinted sharpness)
fn down2x_only(cov: &[u8], w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let ow = w / 2;
    let mut out = vec![0u8; (ow * h) as usize];
    for y in 0..h { for x in 0..ow {
        let s = cov[(y*w + x*2) as usize] as u32 + cov[(y*w + x*2+1) as usize] as u32;
        out[(y*ow+x) as usize] = (s/2) as u8;
    }}
    // pick every 2nd row to return to 1x vertically WITHOUT filtering (y stays sharp/hinted)
    let oh = h / 2;
    let mut final_out = vec![0u8; (ow * oh) as usize];
    for y in 0..oh { for x in 0..ow {
        final_out[(y*ow+x) as usize] = out[((y*2)*ow + x) as usize];
    }}
    (final_out, ow, oh)
}

// box downsample then gamma-ish boost pow(c, 0.85)
fn boost(cov: &mut [u8], gamma: f32) {
    for v in cov.iter_mut() {
        let c = *v as f32 / 255.0;
        *v = (c.powf(gamma) * 255.0).round().min(255.0) as u8;
    }
}

fn raster_scaled(text: &str, px: f32, font: Font) -> (Vec<u8>, u32, u32) {
    // shape at 1x, rasterize images at 2x with positions doubled — what glyphs.rs now does
    let shaped = shape(text, px, font);
    let mut raster = SwashCache::new();
    let mut fonts = font_system().write().unwrap();
    let system = &mut *fonts;
    let width = ((shaped.width.ceil() as u32 + 20) * 2).max(1);
    let height = ((px * 1.6).ceil() as u32 + 20) * 2;
    let mut coverage = vec![0u8; (width * height) as usize];
    let band_centre = height as f32 * 0.5;
    for glyph in &shaped.glyphs {
        let pen_x = (glyph.x + 10.0) * 2.0;
        let baseline_y = band_centre + glyph.y * 2.0;
        let (cache_key, _, _) =
            CacheKey::new(glyph.font, glyph.id, px * 2.0, (pen_x.fract(), baseline_y.fract()), fontdb::Weight(glyph.weight), glyph.flags);
        let Some(image) = raster.get_image_uncached(system, cache_key) else { continue };
        let (bw, bh) = (image.placement.width as i32, image.placement.height as i32);
        if bw == 0 || bh == 0 { continue }
        let data = match image.content {
            SwashContent::Mask => image.data,
            SwashContent::Color => image.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
            SwashContent::SubpixelMask => image.data.as_chunks::<4>().0.iter().map(|p| p[1]).collect(),
        };
        let origin_x = pen_x.floor() as i32 + image.placement.left;
        let origin_y = baseline_y.floor() as i32 - image.placement.top;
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
    (coverage, width, height)
}

fn main() {
    folia_render_text::typeface::install();
    let cases = [
        ("Microsoft YaHei UI", 12.0f32, "正在播放", 353u32, 200.3f64, 0.568f64),
        ("Segoe UI", 12.0, "Settings", 231, 110.1, 0.477),
    ];
    for (fam, size, s, ci, cm, cd) in cases {
        let font = Font { weight: Weight::Normal, ..Font::with_name(fam) };
        let (cov2, w2, h2, _, _) = raster2x(s, size, font);
        let w2a = w2 - w2 % 2; let h2a = h2 - h2 % 2;
        // variant a: plain 2x boxdown
        let va = down2(&cov2, w2a, h2a);
        let (i, m, d) = stats(&va, w2a/2, h2a/2);
        println!("{}|{}|(a) 2x boxdown|inked={} mass={:.1} density={:.3} | chromium {} {:.1} {:.3}", fam, s, i, m, d, ci, cm, cd);
        // variant a+boost
        let mut vb = down2(&cov2, w2a, h2a);
        boost(&mut vb, 0.85);
        let (i, m, d) = stats(&vb, w2a/2, h2a/2);
        println!("{}|{}|(a') boxdown+pow0.85|inked={} mass={:.1} density={:.3}", fam, s, i, m, d);
        // variant b: x-only filter, y nearest
        let (vc, ow, oh) = down2x_only(&cov2, w2a, h2a);
        let (i, m, d) = stats(&vc, ow, oh);
        println!("{}|{}|(b) x-filter y-nearest|inked={} mass={:.1} density={:.3}", fam, s, i, m, d);
        // variant b+boost
        let (mut vd, ow, oh) = down2x_only(&cov2, w2a, h2a);
        boost(&mut vd, 0.85);
        let (i, m, d) = stats(&vd, ow, oh);
        println!("{}|{}|(b') xfilter+pow0.85|inked={} mass={:.1} density={:.3}", fam, s, i, m, d);
        // variant e: impl replica
        let (ce, we, he) = raster_scaled(s, size, font);
        let we2 = we - we % 2; let he2 = he - he % 2;
        let (mut ve, ow, oh) = down2x_only(&ce, we2, he2);
        boost(&mut ve, 0.85);
        let (i, m, d) = stats(&ve, ow, oh);
        println!("{}|{}|(e) impl-replica|inked={} mass={:.1} density={:.3}", fam, s, i, m, d);
        // variant a+boost 0.8
        let mut ve = down2(&cov2, w2a, h2a);
        boost(&mut ve, 0.8);
        let (i, m, d) = stats(&ve, w2a/2, h2a/2);
        println!("{}|{}|(a'') boxdown+pow0.8|inked={} mass={:.1} density={:.3}", fam, s, i, m, d);
    }
}
