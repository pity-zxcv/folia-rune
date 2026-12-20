// Enumerates the faces fontdb sees for the comparison families.
use folia_render_text::font_system;
fn main() {
    let Ok(guard) = font_system().read() else { return };
    let system = &*guard;
    for fam in ["Segoe UI", "Microsoft YaHei UI", "Microsoft YaHei", "Inter"] {
        println!("== {}", fam);
        for face in system.db().faces() {
            if face.families.iter().any(|(name, _)| name == fam) {
                println!("  weight={} style={:?} stretch={:?} source={:?}",
                    face.weight.0, face.style, face.stretch,
                    match &face.source { cosmic_text::fontdb::Source::File(p) => format!("{}", p.display()), _ => "mem".to_owned() });
            }
        }
    }
}
