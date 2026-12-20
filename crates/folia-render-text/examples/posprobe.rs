use folia_render_text::font::{Font, Weight};
use folia_render_text::glyphs::shape;

fn main() {
    folia_render_text::typeface::install();
    let font = Font { weight: Weight::Normal, ..Font::with_name("Segoe UI") };
    let s1 = shape("Settings", 12.0, font);
    let s2 = shape("Settings", 24.0, font);
    println!("1x width {} 2x width {} ratio {}", s1.width, s2.width, s2.width / s1.width);
    for (g1, g2) in s1.glyphs.iter().zip(s2.glyphs.iter()) {
        println!("id {} x1={:.3} y1={:.3} | x2={:.3} y2={:.3} | x2/2={:.3} dx={:.4}",
            g1.id, g1.x, g1.y, g2.x, g2.y, g2.x / 2.0, g2.x / 2.0 - g1.x);
    }
}
