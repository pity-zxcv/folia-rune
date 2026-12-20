fn main() {
    // Windows gives the main thread 1 MiB of stack by default. Rune's shared
    // secondary-window creation moves the app state (63 KiB for `AppState`)
    // by value through enough nested generic frames to overflow that — the
    // process died with a bare "thread 'main' has overflowed its stack" before
    // the lyric window's first view built (spike evidence:
    // docs/migration/DESKTOP-LYRICS-REMOTE-WINDOW-FEASIBILITY.md). 32 MiB of
    // reserved main-thread stack is commit-free virtual memory — pages commit
    // only as the stack actually grows — so this costs nothing until needed.
    #[cfg(target_os = "windows")]
    {
        println!("cargo::rustc-link-arg-bin=folia-rune=/STACK:33554432");
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/icon.ico");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=failed to embed assets/icon.ico: {error}");
        }
    }
}
