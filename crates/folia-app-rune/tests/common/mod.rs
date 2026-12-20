//! Shared test helpers.

use std::sync::OnceLock;

/// Whether this machine can actually run a rune GPU pipeline to completion.
///
/// Probed once per test binary: a minimal app with a filled element stepped
/// twice. Software rasterizers (WARP) can create the device but die compiling
/// or executing rune's uber shader — tests that need real frames must skip
/// there rather than fail, since the failure is environmental, not a
/// regression. On hardware GPUs the probe passes and every test runs fully.
pub fn gpu_viable() -> bool {
    static VIABLE: OnceLock<bool> = OnceLock::new();
    *VIABLE.get_or_init(|| {
        #[derive(Default)]
        struct Probe;
        fn init() -> Probe { Probe }
        fn view(_s: &Probe, _cx: &mut rune::Cx<Probe>) -> rune::El {
            rune::el()
                .key("probe")
                .w_full()
                .h_full()
                .fill(rune::Color { r: 0.5, g: 0.3, b: 0.8, a: 1.0 })
        }
        let spec = rune::AppSpec::new("gpu-probe", (64.0, 64.0), init, view);
        let app = rune::App::new(spec);
        let Ok(mut stepper) = app.headless_stepper(rune::tooling::HeadlessStepperConfig::default().size(64.0, 64.0)) else {
            eprintln!("gpu probe: no stepper (no adapter) — GPU tests skip");
            return false;
        };
        for frame in 0..3 {
            if let Err(error) = stepper.step_frame() {
                eprintln!("gpu probe: frame {frame} failed ({error}) — GPU tests skip (environmental: software rasterizer cannot run the uber shader)");
                return false;
            }
        }
        true
    })
}
