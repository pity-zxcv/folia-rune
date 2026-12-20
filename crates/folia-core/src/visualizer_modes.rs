//! Port of `folia-major/src/types/visualizerModes.ts`.
//!
//! Authoritative list of built-in visualizer and background mode IDs and validation helpers.

pub const BUILTIN_VISUALIZER_MODES: &[&str] = &[
    "cadenza", "cappella", "claddagh", "classic", "diorama", "nebbia", "fume", "hanabi", "lumiere", "machi",
    "metaphor", "monet", "partita", "pendolo", "sonnet", "still", "tempera", "tilt", "tune",
];

pub const BUILTIN_VISUALIZER_BACKGROUND_MODES: &[&str] = &["common", "latent", "monet", "nomand", "sora", "url"];

pub const DEFAULT_VISUALIZER_MODE: &str = "classic";
pub const DEFAULT_VISUALIZER_BACKGROUND_MODE: &str = "latent";

/// Returns whether `mode` is one of the built-in visualizer modes (excludes `mod:` prefixed ids).
pub fn is_builtin_visualizer_mode(mode: &str) -> bool {
    BUILTIN_VISUALIZER_MODES.contains(&mode)
}

/// Returns whether `mode` is one of the built-in visualizer background modes.
pub fn is_builtin_visualizer_background_mode(mode: &str) -> bool {
    BUILTIN_VISUALIZER_BACKGROUND_MODES.contains(&mode)
}

/// Self-check comparing discovered mode IDs against the declared list.
pub fn assert_builtin_mode_list(label: &str, discovered: &[&str], declared: &[&str]) -> Result<(), String> {
    let missing: Vec<&str> = discovered.iter().copied().filter(|m| !declared.contains(m)).collect();
    let stale: Vec<&str> = declared.iter().copied().filter(|m| !discovered.contains(m)).collect();
    if missing.is_empty() && stale.is_empty() {
        return Ok(());
    }
    let mut msg = format!("[{label}] src/types/visualizerModes.ts 的清单与 entry 目录不一致：");
    if !missing.is_empty() {
        msg.push_str(&format!(" 缺少 {}；", missing.join(", ")));
    }
    if !stale.is_empty() {
        msg.push_str(&format!(" 多出 {}；", stale.join(", ")));
    }
    msg.push_str(" 改完模式目录请同步这份清单。");
    Err(msg)
}
