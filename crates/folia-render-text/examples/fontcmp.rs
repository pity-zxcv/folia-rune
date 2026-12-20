// Advance-width comparison harness: measures the same strings cosmic-text shapes,
// for the Chromium-vs-port font comparison in docs/migration/DESIGN-TOKENS.md section 5.
use folia_render_text::cosmic_text::{self as ct};
use folia_render_text::font_system;

fn main() {
    let strings = [
        "Settings",
        "Now Playing",
        "Add to playlist",
        "Search results",
        "正在播放",
        "设置",
        "歌单",
        "Konnichiwa世界123",
        "The quick brown fox jumps",
        "lllliiiiwwwwmmmm",
        "0123456789",
    ];
    let families = ["Segoe UI", "Microsoft YaHei UI", "Microsoft YaHei"];
    let sizes = [12.0f32, 14.0, 16.0];
    let weights = [(400u16, "400"), (500, "500"), (700, "700")];
    let mut rows = Vec::new();
    {
        let Ok(mut guard) = font_system().write() else { return };
        let system = &mut *guard;
        for fam in families {
            for size in sizes {
                for (w, wname) in weights {
                    for s in strings {
                        let mut buffer = ct::Buffer::new(system, ct::Metrics::new(size, size * 1.2));
                        buffer.set_size(system, None, None);
                        let attrs = ct::Attrs::new()
                            .family(ct::Family::Name(fam))
                            .weight(ct::Weight(w));
                        buffer.set_text(system, s, &attrs, ct::Shaping::Advanced, None);
                        buffer.shape_until_scroll(system, false);
                        let mut width = 0.0f32;
                        for run in buffer.layout_runs() {
                            width = width.max(run.line_w);
                        }
                        rows.push(format!("{}|{}|{}|{}|cosmic={:.2}", fam, size as u32, wname, s, width));
                    }
                }
            }
        }
    }
    println!("{}", rows.join("\n"));
}
