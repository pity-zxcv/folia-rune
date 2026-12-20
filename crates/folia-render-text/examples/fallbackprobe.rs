// Which fontdb face does each glyph actually use, per family request?
use folia_render_text::font::{font_system, Font, Weight};
use folia_render_text::glyphs::shape;

fn main() {
    folia_render_text::typeface::install();
    for family in ["Segoe UI", "Inter", "Microsoft YaHei UI"] {
        let font = Font { weight: Weight::Normal, ..Font::with_name(family) };
        for text in ["Settings", "正在播放", "プレイヤー", "すべて Scratchpad に追加"] {
            let shaped = shape(text, 12.0, font);
            print!("{family} | {text} |");
            for g in &shaped.glyphs {
                let name = font_system().read().unwrap().db().face(g.font).map(|f| f.families.first().map(|(n, _)| n.clone()).unwrap_or_default()).unwrap_or_else(|| "?".into());
                let ch = text.chars().nth(0).unwrap_or('?');
                print!(" [{}]:{}:{}", g.cluster, name, g.id);
                let _ = ch;
            }
            println!();
        }
    }
    // what CJK-capable faces exist in db at all?
    println!("--- faces with CJK coverage:");
    for face in font_system().read().unwrap().db().faces().cloned().collect::<Vec<_>>() {
        let has_cjk = face.families.iter().any(|(n, _)| n.contains("YaHei") || n.contains("Yu Gothic") || n.contains("Noto Sans CJK") || n.contains("Meiryo") || n.contains("SimSun") || n.contains("MS Gothic"));
        if has_cjk {
            println!("  {} ({}) weight {}", face.families.first().map(|(n,_)| n.as_str()).unwrap_or("?"), "src", face.weight.0);
        }
    }
}
