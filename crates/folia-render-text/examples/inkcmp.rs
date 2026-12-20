// Ink-coverage comparison harness: rasterizes the same strings through the port's
// swash pipeline (the same rasterize_text the production renderers use) and reports
// inked-pixel count, ink mass, and mean density in the chromium-ink.txt row format.
use folia_render_text::glyphs::rasterize_text;
use folia_render_text::Font;

fn main() {
    folia_render_text::typeface::install();
    let strings = ["Settings", "Now Playing", "正在播放", "lllliiiiwwwwmmmm"];
    let families = ["Segoe UI", "Microsoft YaHei UI"];
    let sizes = [12.0f32, 14.0, 16.0];
    let weights = [
        (folia_render_text::font::Weight::Normal, 400),
        (folia_render_text::font::Weight::Medium, 500),
        (folia_render_text::font::Weight::Bold, 700),
    ];
    for fam in families {
        for size in sizes {
            for (wt, wnum) in weights {
                for s in strings {
                    let font = Font { weight: wt, ..Font::with_name(if fam == "Segoe UI" { "Segoe UI" } else { "Microsoft YaHei UI" }) };
                    let r = rasterize_text(s, size, font, 1.0, 1.6);
                    let mut inked = 0u32;
                    let mut mass = 0f64;
                    let mut minx = u32::MAX; let mut maxx = 0u32; let mut miny = u32::MAX; let mut maxy = 0u32;
                    for y in 0..r.height {
                        for x in 0..r.width {
                            let v = r.coverage[(y * r.width + x) as usize];
                            if v > 8 {
                                inked += 1;
                                mass += v as f64 / 255.0;
                                if x < minx { minx = x }
                                if x > maxx { maxx = x }
                                if y < miny { miny = y }
                                if y > maxy { maxy = y }
                            }
                        }
                    }
                    let w = if maxx >= minx { maxx - minx + 1 } else { 0 };
                    let h = if maxy >= miny { maxy - miny + 1 } else { 0 };
                    let density = if inked > 0 { mass / inked as f64 } else { 0.0 };
                    println!("'{}'|{}|{}|{}|inked={}|mass={:.1}|bbox={}x{}|density={:.3}",
                        fam, size as u32, wnum, s, inked, mass, w, h, density);
                }
            }
        }
    }
}
