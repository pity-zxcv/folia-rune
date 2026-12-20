use tracing_subscriber::EnvFilter;

#[cfg(feature = "alloc-count")]
#[global_allocator]
static GLOBAL_ALLOC: folia_app_rune::alloc_count::Counting = folia_app_rune::alloc_count::Counting;

const DEFAULT_LOG: &str = if cfg!(debug_assertions) { "debug,wgpu=warn,naga=warn" } else { "info,wgpu=warn,naga=warn" };

fn main() {
    folia_app_rune::mark_process_start();
    let filter = EnvFilter::try_from_env("FOLIA_LOG").unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG));
    tracing_subscriber::fmt().with_env_filter(filter).init();
    if let Some(result) = folia_app_rune::electron_import::run_cli_if_requested() {
        match result {
            Ok(()) => std::process::exit(0),
            Err(error) => {
                use std::io::Write;
                let _ = writeln!(std::io::stderr(), "Electron profile import failed: {error}");
                std::process::exit(2);
            }
        }
    }
    folia_app_rune::run();
}
