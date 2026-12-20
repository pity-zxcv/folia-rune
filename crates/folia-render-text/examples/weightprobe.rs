// Weight-resolution probe: measures cosmic widths across the weight sweep for
// before/after comparison of the weight-matching fix.
use folia_render_text::cosmic_text::{self as ct};
use folia_render_text::font_system;

fn main() {
    let do_install = std::env::args().any(|a| a == "--installed");
    if do_install {
        folia_render_text::typeface::install();
    }
    let strings = ["Settings", "Now Playing"];
    let weights = [100u16, 250, 300, 350, 399, 400, 450, 499, 500, 510, 550, 600, 650, 700, 750, 800, 900];
    let Ok(mut guard) = font_system().write() else { return };
    let system = &mut *guard;
    for s in strings {
        for w in weights {
            let mut buffer = ct::Buffer::new(system, ct::Metrics::new(12.0, 14.4));
            buffer.set_size(system, None, None);
            let attrs = ct::Attrs::new().family(ct::Family::Name("Segoe UI")).weight(ct::Weight(w));
            buffer.set_text(system, s, &attrs, ct::Shaping::Advanced, None);
            buffer.shape_until_scroll(system, false);
            let mut width = 0.0f32;
            for run in buffer.layout_runs() {
                width = width.max(run.line_w);
            }
            println!("{}|{}|{:.2}", w, s, width);
        }
    }
}
