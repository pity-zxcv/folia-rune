//! Idle commit-loop bisect harness. Modes (IDLE_PROBE_MODE):
//!   min  — bare rune app, static text, no compositor, no poll
//!   comp — static text + ShellCompositor<NullProducer>
//!   poll — bare app + a poll that always returns false
//! Run with RUNE_FRAME_LOG=<file>; count lines over a window to get the
//! present rate. A strict-zero pass is: no new lines after startup settles.

use std::sync::Arc;

use folia_shell_rune::compositor::{NullProducer, ShellCompositor};
use folia_shell_rune::shared::ShellShared;

fn main() {
    let mode = std::env::var("IDLE_PROBE_MODE").unwrap_or_else(|_| "min".into());
    let shared = ShellShared::new();
    match mode.as_str() {
        "min" => {
            let spec = rune::AppSpec::new("idle-probe", (400.0, 300.0), || (), |_s, _cx| {
                rune::text("static")
            });
            rune::App::new(spec).run();
        }
        "comp" => {
            let spec = rune::AppSpec::new("idle-probe", (400.0, 300.0), || (), |_s, _cx| {
                rune::text("static")
            });
            rune::App::new(spec)
                .compositor(ShellCompositor::new(shared, NullProducer))
                .run();
        }
        "poll" => {
            let mut spec = rune::AppSpec::new("idle-probe", (400.0, 300.0), || (), |_s, _cx| {
                rune::text("static")
            });
            spec.poll = Some(|_s: &mut (), _clock: f64, _tx: &mut rune::Tx| false);
            rune::App::new(spec).run();
        }
        "conf" => {
            // configure() replica: compositor + titlebar + transparency +
            // visibility hook, static content. NullProducer stands in for the
            // real producer tuple.
            struct Stub(Arc<ShellShared>);
            impl folia_shell_rune::ShellWindowState for Stub {
                fn shell_shared(&self) -> &Arc<ShellShared> { &self.0 }
            }
            fn make_stub() -> Stub { Stub(ShellShared::new()) }
            let spec = rune::AppSpec::new("idle-probe", (400.0, 300.0), make_stub, |_s, _cx| {
                rune::text("static")
            });
            let app = rune::App::new(spec)
                .compositor(ShellCompositor::new(shared.clone(), NullProducer));
            let app = folia_shell_rune::window::configure(
                app,
                shared.clone(),
                &folia_shell_rune::window::ShellWindowConfig::default(),
            );
            app.run();
        }
        "confnotrans" => {
            let spec = rune::AppSpec::new("idle-probe", (400.0, 300.0), || (), |_s, _cx| {
                rune::text("static")
            });
            let app = rune::App::new(spec)
                .compositor(ShellCompositor::new(shared.clone(), NullProducer))
                .titlebar(rune::Titlebar::new(28.0).controls(false))
                .on_visibility(|_s: &mut (), _visible: bool, _tx: &mut rune::Tx| {});
            app.run();
        }
        other => {
            eprintln!("unknown IDLE_PROBE_MODE {other}");
            std::process::exit(2);
        }
    }
    let _ = Arc::new(());
}
