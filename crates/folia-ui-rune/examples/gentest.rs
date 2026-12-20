// quick coverless generation probe — prints what the port generates with empty cover colors
fn main() {
    for seed in 1u32..=8 {
        let mut s = seed as u64 * 987654321;
        let mut random = move || { s = (s.wrapping_mul(1103515245).wrapping_add(12345)) & 0x7fffffff; s as f64 / 0x7fffffff as f64 };
        let dual = folia_ui_rune::theme::generate_builtin_dual_theme(&[], &mut random);
        println!("{}: bg={} prim={} sec={} acc={}", seed, dual.dark.background_color, dual.dark.primary_color, dual.dark.secondary_color, dual.dark.accent_color);
    }
}
