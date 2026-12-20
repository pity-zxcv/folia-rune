//! Folia Wallpaper helper library + embedded host API.
//! Extracted from the standalone helper binary so `folia-app-rune` can drive the
//! WorkerW attach / mouse forwarding lifecycle in-process while the binary keeps
//! the original JSONL stdin/stdout protocol.

pub mod cli;
pub mod events;

#[cfg(windows)]
pub mod attach;
#[cfg(windows)]
pub mod message_window;
#[cfg(windows)]
pub mod monitor;
#[cfg(windows)]
pub mod mouse_forward;

use cli::Command;
use events::Event;

pub fn run_cli() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Ok(command) => run(command),
        Err(message) => {
            eprintln!("usage: folia-wallpaper-helper attach --hwnd <n> [--forward-mouse] [--zguard]");
            eprintln!("       folia-wallpaper-helper move --hwnd <n>");
            eprintln!("       folia-wallpaper-helper detach --hwnd <n>");
            eprintln!("       folia-wallpaper-helper refresh");
            eprintln!("error: {message}");
            std::process::exit(2);
        }
    }
}

fn run(command: Command) {
    #[cfg(not(windows))]
    {
        let _ = command;
        events::emit(&Event::Error { message: "this helper only runs on Windows".to_string(), kind: None });
        std::process::exit(2);
    }

    #[cfg(windows)]
    run_windows(command);
}

#[cfg(windows)]
use windows::Win32::Foundation::HWND;

#[cfg(windows)]
pub static DETACH_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
unsafe fn set_process_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
}

#[cfg(windows)]
fn run_windows(command: Command) {
    unsafe {
        set_process_dpi_awareness();
        match command {
            Command::Move { hwnd } => {
                attach::reassert_geometry(HWND(hwnd as _));
                events::emit(&Event::Moved { hwnd });
            }
            Command::Refresh => {
                if let Err(message) = attach::refresh_desktop_wallpaper() {
                    events::emit(&Event::Error { message, kind: None });
                    std::process::exit(1);
                }
                events::emit(&Event::Refreshed {});
            }
            Command::Detach { hwnd } => {
                detach_and_report(hwnd);
            }
            Command::Attach { hwnd, forward_mouse, zguard } => {
                attach_resident(hwnd, forward_mouse, zguard);
            }
        }
    }
}

/// One-shot detach (`detach` subcommand): un-parent and restore styles, repaint the WorkerW,
/// then re-apply the desktop wallpaper before exiting.
#[cfg(windows)]
unsafe fn detach_and_report(hwnd: isize) {
    match attach::detach_window(HWND(hwnd as _)) {
        Ok(()) => {
            events::emit(&Event::Detached { hwnd });
            if let Err(message) = attach::refresh_desktop_wallpaper() {
                events::emit(&Event::Error { message, kind: None });
            }
        }
        Err(message) => {
            events::emit(&Event::Error { message, kind: None });
            std::process::exit(1);
        }
    }
}

/// Create the message window, mount the window in WorkerW, install monitoring and
/// optional mouse forwarding, and pump the thread's message loop until detach.
#[cfg(windows)]
unsafe fn resident_attach_core(hwnd: isize, forward_mouse: bool, zguard: bool) -> Result<(), String> {
    message_window::create()?;
    let hwnd = HWND(hwnd as _);
    let (worker_w, mode) = attach::attach_window(hwnd)?;
    if let Err(err) = monitor::start(hwnd, worker_w, zguard) {
        let _ = attach::detach_window(hwnd);
        return Err(err);
    }
    if forward_mouse {
        if let Err(err) = mouse_forward::register(worker_w) {
            monitor::shutdown();
            let _ = attach::detach_window(hwnd);
            return Err(format!("mouse forwarding unavailable: {err}"));
        }
    }
    events::emit(&Event::Attached { hwnd: hwnd.0 as isize, workerw: worker_w.0 as isize, mode: mode.as_str() });
    message_window::run_message_loop();
    Ok(())
}

/// Standalone binary resident attach: prints attached/error JSONL and reads stdin detach lines.
#[cfg(windows)]
unsafe fn attach_resident(hwnd: isize, forward_mouse: bool, zguard: bool) {
    if let Err(message) = message_window::create() {
        events::emit(&Event::Error { message, kind: None });
        std::process::exit(1);
    }
    let hwnd_w = HWND(hwnd as _);
    let (worker_w, mode) = match attach::attach_window(hwnd_w) {
        Ok(result) => result,
        Err(message) => {
            events::emit(&Event::Error { message, kind: None });
            std::process::exit(1);
        }
    };
    if let Err(err) = monitor::start(hwnd_w, worker_w, zguard) {
        let _ = attach::detach_window(hwnd_w);
        events::emit(&Event::Error { message: err, kind: None });
        std::process::exit(1);
    }
    if forward_mouse {
        if let Err(err) = mouse_forward::register(worker_w) {
            events::emit(&Event::Error { message: format!("mouse forwarding unavailable: {err}"), kind: None });
            std::process::exit(1);
        }
    }
    events::emit(&Event::Attached { hwnd: hwnd_w.0 as isize, workerw: worker_w.0 as isize, mode: mode.as_str() });

    std::thread::spawn(|| {
        use std::io::BufRead;
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line.as_deref().map(str::trim) {
                Ok("detach") => {
                    post_detach_to_message_thread();
                    return;
                }
                Ok(_) => {}
                Err(_) => {
                    post_detach_to_message_thread();
                    return;
                }
            }
        }
        post_detach_to_message_thread();
    });

    message_window::run_message_loop();
}

/// Embedded entry for the app host: runs the resident attach session on a background thread with
/// event callbacks instead of stdin/stdout. Detach with [`request_detach`].
pub fn spawn_embedded(
    hwnd: isize,
    forward_mouse: bool,
    zguard: bool,
    sink: impl Fn(&Event) + Send + Sync + 'static,
) -> Result<std::thread::JoinHandle<()>, String> {
    #[cfg(not(windows))]
    {
        let _ = (hwnd, forward_mouse, zguard, sink);
        return Err("wallpaper helper is only implemented on Windows".to_string());
    }
    #[cfg(windows)]
    {
        events::set_sink(std::sync::Arc::new(sink));
        DETACH_REQUESTED.store(false, std::sync::atomic::Ordering::SeqCst);
        std::thread::Builder::new()
            .name("folia-wallpaper-helper".to_owned())
            .spawn(move || unsafe {
                set_process_dpi_awareness();
                if let Err(message) = resident_attach_core(hwnd, forward_mouse, zguard) {
                    events::emit(&Event::Error { message, kind: None });
                }
            })
            .map_err(|error| format!("helper thread spawn failed: {error}"))
    }
}

/// Ask an embedded resident helper to un-parent the window and stop its message loop.
pub fn request_detach() {
    #[cfg(windows)]
    post_detach_to_message_thread();
}

/// WM_CLOSE handler on the message thread: un-parent the Folia window, then let the loop end.
#[cfg(windows)]
pub fn handle_detach_request() {
    if DETACH_REQUESTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    unsafe {
        if let Some(hwnd) = monitor::resident_folia_hwnd() {
            match attach::detach_window(HWND(hwnd as _)) {
                Ok(()) => events::emit(&Event::Detached { hwnd }),
                Err(message) => events::emit(&Event::Error { message, kind: None }),
            }
        }
        if let Some(worker_w) = monitor::resident_worker_w() {
            attach::invalidate_window(HWND(worker_w as _));
        }
        if let Err(message) = attach::refresh_desktop_wallpaper() {
            events::emit(&Event::Error { message, kind: None });
        }
        monitor::shutdown();
    }
}

#[cfg(windows)]
fn post_detach_to_message_thread() {
    if let Some(target) = message_window::hwnd() {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        unsafe {
            let _ = PostMessageW(Some(target), WM_CLOSE, WPARAM::default(), LPARAM::default());
        }
    }
}
