pub fn export_mode_problem(mode:&str,has_visualizer_mode:bool)->Option<&'static str>{
    if mode.starts_with("mod:")&&!has_visualizer_mode{Some("export-mod-style-not-started")}else{None}
}
pub fn export_mode_mod_id(mode:&str)->&str{mode.split(':').nth(1).unwrap_or("")}

/// The client start `waitForExportMode` must await, or `None` when the answer is already final.
///
/// Upstream first asks `exportModeProblem`: a built-in or already registered mode never waits. Only an
/// unregistered `mod:` style whose client start is still in state `starting` is awaited; a missing,
/// `started`, or `failed` start is already an end. The caller re-reads the registry and evaluates
/// `export_mode_problem` again after the matching start-ended notification (upstream emits that
/// notification for both success and failure).
pub fn export_mode_wait_target(mode:&str,has_visualizer_mode:bool,client_starting:bool)->Option<String>{
    if export_mode_problem(mode,has_visualizer_mode).is_some()&&client_starting{
        Some(export_mode_mod_id(mode).to_owned())
    }else{None}
}
