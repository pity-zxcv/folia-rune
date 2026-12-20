//! Debug HTTP API, after the spike's DEBUG-API contract, adapted for
//! production:
//!
//! - **Opt-in**: the server only starts when `FOLIA_DEBUG_API` is truthy
//!   (`1`/`true`/`yes`/`on` — the same parsing `FOLIA_DEBUG_INPUT` uses in
//!   `folia-ui`'s phone_remote). That variable guards LAN pairing debug
//!   input; this server exposes window internals (layout, screenshots,
//!   synthesized input) on loopback, a different surface with its own trust
//!   decision, so it does not share the flag.
//! - **Port**: `FOLIA_DEBUG_PORT`, default **4790** (4780-4783 belong to the
//!   spike harness). Loopback only; requests require `FOLIA_DEBUG_TOKEN`
//!   (at least 16 characters) via `X-Folia-Debug-Token` or
//!   `Authorization: Bearer <token>`. The server refuses to start without it.
//! - Input injection goes through the real Win32 message path
//!   (`PostMessageW` to the window's HWND), except `ime` which the contract
//!   allows to synthesize directly — routed to the app through
//!   [`DebugDelegate::ime_inject`] since the text field is app state.
//! - Every state-changing wake is `update_if` gated on visibility, so a
//!   covered window is never asked a frame (zero-present contract).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Map, Value, json};

use crate::shared::{ShellShared, lock};

/// Default production debug port. 4780-4783 are the spike harness (iced
/// control, arm A, arm B, arm C); production continues the sequence.
pub const DEFAULT_PORT: u16 = 4790;
/// Required bearer token environment variable for the debug HTTP server.
pub const TOKEN_ENV: &str = "FOLIA_DEBUG_TOKEN";

/// App-specific hooks for the endpoints the shell can't answer on its own.
/// All methods have empty defaults, so an app can implement only what it has.
pub trait DebugDelegate: Send + Sync + 'static {
    /// Extra keys merged into `/api/debug/ui-state` (e.g. `search_text`,
    /// `search_preedit`, scene state).
    fn ui_state_extra(&self) -> Map<String, Value> {
        Map::new()
    }
    /// Current scene object for `/api/debug/scene` responses.
    fn scene_state(&self) -> Value {
        json!({})
    }
    /// Apply a partial scene update. Keys the app doesn't know are ignored.
    fn scene_update(&self, patch: &Map<String, Value>) {
        let _ = patch;
    }
    /// Synthesize IME input into the app's text field. `commit` routes a
    /// committed string, otherwise a preedit. Return false if the app has no
    /// IME-capable field, so the endpoint reports it honestly.
    fn ime_inject(&self, text: &str, commit: bool) -> bool {
        let _ = (text, commit);
        false
    }
    /// Inject a key chord at the app level (`key` plus modifier flags).
    /// Win32 message synthesis cannot carry modifiers into rune's input
    /// pipeline — winit derives them from the thread key state, which
    /// posted messages do not move — so chords the automation relies on
    /// (Ctrl+K et al.) go through the app's own event path instead. Return
    /// false when the app has no such path and the caller should fall back
    /// to keystroke synthesis.
    fn debug_key(&self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let _ = (key, ctrl, shift, alt);
        false
    }
}

pub struct DebugConfig {
    pub port: u16,
    /// Reported by `/api/debug/version`.
    pub app_name: String,
    pub commit: String,
    pub delegate: Option<Arc<dyn DebugDelegate>>,
}

/// Whether the environment asks for the debug server.
pub fn env_enabled() -> bool {
    std::env::var("FOLIA_DEBUG_API").is_ok_and(|value| matches!(value.as_str(), "1" | "true" | "yes" | "on"))
}

/// Port from `FOLIA_DEBUG_PORT`, falling back to [`DEFAULT_PORT`].
pub fn env_port() -> u16 {
    std::env::var("FOLIA_DEBUG_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_PORT)
}

/// The debug API auth token: non-empty, at least 16 chars. The server fails
/// closed when this is absent or too short.
pub fn env_token() -> Option<String> {
    std::env::var(TOKEN_ENV).ok().map(|value| value.trim().to_owned()).filter(|value| value.len() >= 16)
}

fn header_value<'a>(head: &'a str, wanted: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim().eq_ignore_ascii_case(wanted).then_some(value.trim())
    })
}

fn bearer_value(head: &str) -> Option<&str> {
    let value = header_value(head, "authorization")?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then_some(token.trim())
}

fn token_matches(head: &str, token: &str) -> bool {
    let supplied = header_value(head, "x-folia-debug-token").or_else(|| bearer_value(head));
    let Some(supplied) = supplied else { return false };
    let left = supplied.as_bytes();
    let right = token.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    left.iter().zip(right).fold(0u8, |diff, (a, b)| diff | (a ^ b)) == 0
}

/// Spawn the debug server if (and only if) `FOLIA_DEBUG_API` is truthy.
/// Returns the bound port when serving.
pub fn spawn<S: Send + 'static>(
    state: Arc<ShellShared>,
    handle: rune::AppHandle<S>,
    mut cfg: DebugConfig,
) -> Option<u16> {
    if !env_enabled() {
        return None;
    }
    let Some(token) = env_token() else {
        tracing::warn!("debug api: {TOKEN_ENV} must be set to a token of at least 16 characters; refusing to start");
        return None;
    };
    cfg.port = std::env::var("FOLIA_DEBUG_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(cfg.port);
    let listener = match TcpListener::bind(("127.0.0.1", cfg.port)) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("debug api: bind 127.0.0.1:{} failed: {e}", cfg.port);
            return None;
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(cfg.port);
    tracing::info!("debug api listening on 127.0.0.1:{port}");
    let cfg = Arc::new(cfg);
    let token = Arc::new(token);
    std::thread::Builder::new()
        .name("folia-debug-api".into())
        .spawn(move || {
            for mut s in listener.incoming().flatten() {
                let st = state.clone();
                let h = handle.clone();
                let cfg = cfg.clone();
                let token = token.clone();
                std::thread::spawn(move || {
                    let _ = handle_conn(&mut s, st, h, cfg, &token);
                });
            }
        })
        .map_err(|e| tracing::warn!("debug api failed to spawn: {e}"))
        .ok()?;
    Some(port)
}

/// Wake the UI thread so a state change paints — but only when the window is
/// visible. While occluded/hidden, `update_if` returns false and no frame is
/// asked: zero presents.
fn kick<S: Send + 'static>(state: &Arc<ShellShared>, handle: &rune::AppHandle<S>) {
    let st = state.clone();
    handle.update_if(move |_s, _tx| {
        // Ordinary automation wakes stay visibility-gated (zero-present).
        // An explicit screenshot request is different: the compositor
        // re-renders into its own texture, so onboarding/toast automation
        // must be able to capture even when the host window is transiently
        // treated as occluded during a relaunch or focus handoff.
        st.visible.load(Ordering::Acquire) || st.shot_pending.load(Ordering::Acquire)
    });
}

fn handle_conn<S: Send + 'static>(
    stream: &mut std::net::TcpStream,
    state: Arc<ShellShared>,
    handle: rune::AppHandle<S>,
    cfg: Arc<DebugConfig>,
    token: &str,
) -> std::io::Result<()> {
    // TCP gives no message boundaries: the first `read` often contains only
    // the headers, especially for POSTs from non-curl clients. Read through
    // the header terminator and then exactly the declared Content-Length.
    stream.set_read_timeout(Some(std::time::Duration::from_secs(2)))?;
    let mut wire = Vec::<u8>::new();
    let mut chunk = [0u8; 16384];
    let mut header_end = None::<usize>;
    let mut content_length = 0usize;
    loop {
        let n = match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock || error.kind() == std::io::ErrorKind::TimedOut => break,
            Err(error) => return Err(error),
        };
        wire.extend_from_slice(&chunk[..n]);
        if header_end.is_none() {
            if let Some(pos) = wire.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let head = String::from_utf8_lossy(&wire[..pos]);
                content_length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse::<usize>().ok()).flatten()
                    })
                    .unwrap_or(0);
            }
        }
        if let Some(end) = header_end {
            if wire.len() >= end + content_length || wire.len() > 1024 * 1024 {
                break;
            }
        }
    }
    let req = String::from_utf8_lossy(&wire).to_string();
    let mut parts = req.split("\r\n\r\n");
    let head = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("");
    let mut lines = head.lines();
    let request = lines.next().unwrap_or("");
    let mut it = request.split_whitespace();
    let method = it.next().unwrap_or("");
    let path = it.next().unwrap_or("");

    if !token_matches(head, token) {
        let payload = json!({"error":"unauthorized"}).to_string();
        let resp = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        );
        stream.write_all(resp.as_bytes())?;
        return Ok(());
    }

    let (status, ctype, payload): (u16, &str, Vec<u8>) = match (method, path) {
        ("GET", "/api/debug/clock") => (200, "application/json", clock(&state).to_string().into_bytes()),
        ("GET", "/api/debug/ui-state") => (200, "application/json", ui_state(&state, &cfg).to_string().into_bytes()),
        ("POST", "/api/debug/input") => match input(&state, &handle, &cfg, body) {
            Ok(v) => (200, "application/json", v.to_string().into_bytes()),
            Err(e) => (400, "application/json", json!({"ok":false,"error":e}).to_string().into_bytes()),
        },
        ("POST", "/api/debug/scene") => match scene_post(&state, &handle, &cfg, body) {
            Ok(v) => (200, "application/json", v.to_string().into_bytes()),
            Err(e) => (400, "application/json", json!({"error":e}).to_string().into_bytes()),
        },
        ("GET", "/api/debug/layout") => (200, "application/json", layout(&state).to_string().into_bytes()),
        ("POST", "/api/debug/tray") => {
            // The OS popup itself stays manual (GUI automation territory), but
            // everything after the click — id dispatch, Game Mode flip, window
            // hide/restore — is the tray's real event handler, driven here
            // verbatim so automation can verify the behavior chain.
            let parsed: Value = serde_json::from_str(body).unwrap_or_else(|_| json!({}));
            let menu = parsed.get("menu").and_then(Value::as_str).unwrap_or("").to_owned();
            if crate::tray::simulate_menu(&menu) {
                (200, "application/json", json!({"ok":true,"menu":menu}).to_string().into_bytes())
            } else {
                (503, "application/json", json!({"ok":false,"error":"no tray spawned"}).to_string().into_bytes())
            }
        }
        ("POST", "/api/debug/minimize") => {
            // AppHandle-driven minimize, bypassing the click/handler path —
            // splits tx.minimize investigations into view-side vs shell-side.
            handle.minimize();
            (200, "application/json", json!({"ok":true}).to_string().into_bytes())
        }
        ("POST", "/api/debug/perf/reset") => {
            lock(&state.frame_times).clear();
            (200, "application/json", json!({"ok":true}).to_string().into_bytes())
        }
        ("GET", "/api/debug/perf") => (200, "application/json", perf(&state).to_string().into_bytes()),
        ("GET", "/api/debug/shot") => match shot(&state, &handle) {
            Some(png) if !png.is_empty() => (200, "image/png", png),
            _ => (503, "application/json", json!({"error":"frame capture unavailable"}).to_string().into_bytes()),
        },
        ("GET", "/api/debug/version") => (
            200,
            "application/json",
            json!({
                "app": cfg.app_name,
                "framework": "rune",
                "framework_version": "rune@afd6ec07",
                "build": if cfg!(debug_assertions) { "debug" } else { "release" },
                "commit": cfg.commit,
            })
            .to_string()
            .into_bytes(),
        ),
        _ => (404, "application/json", json!({"error":"not found"}).to_string().into_bytes()),
    };

    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(resp.as_bytes())?;
    stream.write_all(&payload)?;
    Ok(())
}

fn clock(state: &ShellShared) -> Value {
    // Pull the live present counter so reports are exact even between frames.
    state.sample_presents();
    json!({
        "mono_ms": state.mono_ms(),
        "frame_count": state.frame_count.load(Ordering::Acquire),
        "present_count": state.present_count.load(Ordering::Acquire),
        "gpu_submit_count": state.submits.load(Ordering::Acquire),
    })
}

fn ui_state(state: &ShellShared, cfg: &DebugConfig) -> Value {
    let scale = *lock(&state.window_scale);
    let layout = lock(&state.layout);
    let visible = state.visible.load(Ordering::Acquire);
    let mut obj = json!({
        "window_width": layout.width * scale,
        "window_height": layout.height * scale,
        "window_scale": scale,
        "occluded": state.occluded(),
        "game_mode": state.game_mode.load(Ordering::Acquire),
        "visible": visible,
        "animating": state.animating.load(Ordering::Acquire),
        "scene": cfg.delegate.as_ref().map(|d| d.scene_state()).unwrap_or_else(|| json!({})),
    });
    if let (Some(extra), Some(map)) = (cfg.delegate.as_ref().map(|d| d.ui_state_extra()), obj.as_object_mut()) {
        for (k, v) in extra {
            map.insert(k, v);
        }
    }
    obj
}

fn layout(state: &ShellShared) -> Value {
    let l = lock(&state.layout);
    json!({
        "scale": l.scale,
        "width": l.width,
        "height": l.height,
        "elements": l.elements,
    })
}

fn perf(state: &ShellShared) -> Value {
    // Fresh present/submit samples so the *_last_1s diffs are current.
    state.sample_presents();
    let mut intervals: Vec<f64> = {
        let times = lock(&state.frame_times);
        times.iter().collect::<Vec<_>>().windows(2).map(|w| w[1] - w[0]).collect()
    };
    intervals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = |p: f64| -> f64 {
        if intervals.is_empty() {
            return 0.0;
        }
        intervals[((intervals.len() - 1) as f64 * p) as usize]
    };
    let (private_bytes, ws) = process_memory();
    json!({
        "mono_ms": state.mono_ms(),
        "frames_total": state.frame_count.load(Ordering::Acquire),
        "presents_total": state.present_count.load(Ordering::Acquire),
        "presents_last_1s": state.presents_last_1s(),
        "gpu_submits_last_1s": state.submits_last_1s(),
        "gpu_submits_total": state.submits.load(Ordering::Acquire),
        "frame_ms_p50": pct(0.50),
        "frame_ms_p95": pct(0.95),
        "frame_ms_p99": pct(0.99),
        "private_bytes": private_bytes,
        "working_set_bytes": ws,
    })
}

#[cfg(windows)]
fn process_memory() -> (u64, u64) {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut counters =
            PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb).is_ok() {
            (counters.PagefileUsage as u64, counters.WorkingSetSize as u64)
        } else {
            (0, 0)
        }
    }
}

#[cfg(not(windows))]
fn process_memory() -> (u64, u64) {
    (0, 0)
}

fn shot<S: Send + 'static>(state: &Arc<ShellShared>, handle: &rune::AppHandle<S>) -> Option<Vec<u8>> {
    *lock(&state.shot) = None;
    state.shot_pending.store(true, Ordering::Release);
    // Wake the UI: shot_pending is consumed inside a compositor frame. While
    // occluded no frames run and the request times out below → 503. winit's
    // own cover state still gates that frame after update_if answers true,
    // so on Windows post the same harmless pointer sighting the occlusion
    // restorer uses; rune maps it to sighted() and lets this explicit
    // diagnostic capture render. No pointer button or position meaningful to
    // the app is synthesized (x=1,y=1 is the shell's established uncover
    // probe).
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MOUSEMOVE};
        let hwnd = HWND(state.hwnd.load(Ordering::Acquire) as _);
        if !(hwnd.0 as isize == 0) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), LPARAM(0x0001_0001));
            }
        }
    }
    kick(state, handle);
    for _ in 0..200 {
        let got = lock(&state.shot).take();
        if let Some(png) = got {
            return Some(png);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    None
}

/// Partial scene update; returns the delegate's full current scene. The
/// update applies in shared state immediately (it takes effect on restore
/// even while occluded); the rebuild is asked only when the window shows.
fn scene_post<S: Send + 'static>(
    state: &Arc<ShellShared>,
    handle: &rune::AppHandle<S>,
    cfg: &DebugConfig,
    body: &str,
) -> Result<Value, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or("object expected")?;
    if let Some(d) = cfg.delegate.as_ref() {
        d.scene_update(obj);
    }
    kick(state, handle);
    Ok(cfg.delegate.as_ref().map(|d| d.scene_state()).unwrap_or_else(|| json!({})))
}

/// Inject input through the real Win32 message path, per the contract.
#[cfg(windows)]
fn input<S: Send + 'static>(
    state: &Arc<ShellShared>,
    handle: &rune::AppHandle<S>,
    cfg: &DebugConfig,
    body: &str,
) -> Result<Value, String> {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;

    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let ty = v["type"].as_str().ok_or("type required")?;
    let hwnd_val = state.hwnd.load(Ordering::Acquire);
    let hwnd = HWND(hwnd_val as _);
    let xy = |name_x: &str, name_y: &str| -> Result<(i32, i32), String> {
        let scale = *lock(&state.window_scale) as f64;
        Ok((
            (v[name_x].as_f64().ok_or("x required")? * scale) as i32,
            (v[name_y].as_f64().ok_or("y required")? * scale) as i32,
        ))
    };
    let lparam = |x: i32, y: i32| LPARAM(((y as u32) << 16 | (x as u32 & 0xffff)) as isize);
    match ty {
        "ime" => {
            // Direct preedit/commit synthesis is permitted by the contract:
            // the app drives its field's TextEdit through the same `Ime`
            // events an input method sends.
            let text = v["text"].as_str().unwrap_or("").to_string();
            let action = v["action"].as_str().unwrap_or("preedit");
            let commit = action == "commit";
            let injected = cfg.delegate.as_ref().is_some_and(|d| d.ime_inject(&text, commit));
            if !injected {
                return Err("ime injection unsupported by this app".into());
            }
        }
        _ => {
            if hwnd.0 as isize == 0 {
                return Err("window not ready".into());
            }
            unsafe {
                match ty {
                    "move" => {
                        let (x, y) = xy("x", "y")?;
                        let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), lparam(x, y));
                    }
                    "click" => {
                        let (x, y) = xy("x", "y")?;
                        // A real click is preceded by pointer position. Some hit
                        // tracking paths read the current hover before the button
                        // transition, so synthesize the move as well.
                        let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), lparam(x, y));
                        let _ = PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(0x0001), lparam(x, y));
                        let _ = PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), lparam(x, y));
                    }
                    "drag" => {
                        // A press-drag-release sequence: move to the start,
                        // button down, intermediate moves, button up at the
                        // end. Posted messages queue in order, so the runtime
                        // observes the exact gesture ordering a hand produces;
                        // `steps` intermediate points give the Move phases.
                        let (x, y) = xy("x", "y")?;
                        let x2 = v["x2"].as_f64().ok_or("x2 required")? as i32;
                        let y2 = v["y2"].as_f64().ok_or("y2 required")? as i32;
                        let steps = v["steps"].as_u64().unwrap_or(4).max(1) as i32;
                        let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), lparam(x, y));
                        let _ = PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(0x0001), lparam(x, y));
                        for step in 1..=steps {
                            let ix = x + (x2 - x) * step / steps;
                            let iy = y + (y2 - y) * step / steps;
                            let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0x0001), lparam(ix, iy));
                        }
                        let _ = PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), lparam(x2, y2));
                    }
                    "scroll" => {
                        let (x, y) = xy("x", "y")?;
                        // WM_MOUSEWHEEL lParam is screen coordinates, unlike the
                        // button/move messages which take client coordinates. A real
                        // wheel turn always happens with the cursor inside the window,
                        // and rune ignores wheel deltas while its tracked pointer is
                        // unset — so establish position first, as click/drag do.
                        let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), lparam(x, y));
                        let mut pt = windows::Win32::Foundation::POINT { x, y };
                        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
                        let delta = (v["delta_y"].as_f64().unwrap_or(-120.) as i32) << 16;
                        let _ = PostMessageW(Some(hwnd), WM_MOUSEWHEEL, WPARAM(delta as usize), lparam(pt.x, pt.y));
                    }
                    "key" => {
                        let key = v["key"].as_str().ok_or("key required")?;
                        let vk: u32 = match key {
                            "Escape" => 0x1B,
                            "Enter" | "Return" => 0x0D,
                            "Backspace" => 0x08,
                            "Tab" => 0x09,
                            "Left" => 0x25,
                            "Right" => 0x27,
                            "Up" => 0x26,
                            "Down" => 0x28,
                            "Home" => 0x24,
                            "End" => 0x23,
                            "PageUp" => 0x21,
                            "PageDown" => 0x22,
                            "Insert" => 0x2D,
                            "Delete" => 0x2E,
                            "F6" => 0x75,
                            _ => key.chars().next().map(|c| c.to_ascii_uppercase() as u32).unwrap_or(0),
                        };
                        if vk == 0 {
                            return Err("unknown key".into());
                        }
                        // Modifiers ride as real key events around the press:
                        // the receiver's keyboard state (GetKeyState) tracks
                        // posted messages, so Ctrl+K and friends arrive as the
                        // chords they are. `"ctrl"`, `"shift"`, `"alt"` are
                        // optional booleans on the input object.
                        const VK_CONTROL: u32 = 0x11;
                        const VK_SHIFT: u32 = 0x10;
                        const VK_MENU: u32 = 0x12;
                        let mut mods: Vec<u32> = Vec::new();
                        if v["ctrl"].as_bool().unwrap_or(false) {
                            mods.push(VK_CONTROL);
                        }
                        if v["shift"].as_bool().unwrap_or(false) {
                            mods.push(VK_SHIFT);
                        }
                        if v["alt"].as_bool().unwrap_or(false) {
                            mods.push(VK_MENU);
                        }
                        let ctrl = v["ctrl"].as_bool().unwrap_or(false);
                        let shift = v["shift"].as_bool().unwrap_or(false);
                        let alt = v["alt"].as_bool().unwrap_or(false);
                        // The delegate path is preferred for every key, not
                        // just chords: it builds the exact KeyEvent a real
                        // press builds and dispatches it through the app's
                        // own routing on the UI thread — focus-independent,
                        // which both posted messages (rune reads the real
                        // input stream, not WM_KEYDOWN) and SendInput (needs
                        // OS foreground — unacceptable on an attended machine)
                        // structurally lack.
                        if cfg.delegate.as_ref().is_some_and(|d| d.debug_key(key, ctrl, shift, alt)) {
                            return Ok(json!({"ok": true, "injected": "app"}));
                        }
                        if mods.is_empty() {
                            let _ = PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(vk as usize), LPARAM(0));
                            let _ = PostMessageW(Some(hwnd), WM_KEYUP, WPARAM(vk as usize), LPARAM(0));
                        } else {
                            // Chords go through SendInput: posted messages do
                            // not move the thread key state rune reads with
                            // GetKeyState, so a posted WM_KEYDOWN for control
                            // never registers as a held modifier. SendInput
                            // enters the real input stream — the foregrounded
                            // debug target receives exactly what a keyboard
                            // would send. Debug-only endpoint, so the focus
                            // requirement is documented, not enforced.
                            use windows::Win32::UI::Input::KeyboardAndMouse::{
                                INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
                            };
                            let mut presses: Vec<INPUT> = Vec::new();
                            let mut push_key = |key: u32, up: bool| {
                                presses.push(INPUT {
                                    r#type: INPUT_KEYBOARD,
                                    Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
                                        ki: KEYBDINPUT {
                                            wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(key as u16),
                                            wScan: 0,
                                            dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                                            time: 0,
                                            dwExtraInfo: 0,
                                        },
                                    },
                                });
                            };
                            for m in &mods {
                                push_key(*m, false);
                            }
                            push_key(vk, false);
                            push_key(vk, true);
                            for m in mods.iter().rev() {
                                push_key(*m, true);
                            }
                            unsafe {
                                let _ = SendInput(&presses, std::mem::size_of::<INPUT>() as i32);
                            }
                        }
                    }
                    "text" => {
                        let text = v["text"].as_str().ok_or("text required")?;
                        for unit in text.encode_utf16() {
                            let _ = PostMessageW(Some(hwnd), WM_CHAR, WPARAM(unit as usize), LPARAM(0));
                        }
                    }
                    _ => return Err(format!("unknown type {ty}")),
                }
            }
        }
    }
    kick(state, handle);
    Ok(json!({"ok": true}))
}

#[cfg(not(windows))]
fn input<S: Send + 'static>(
    state: &Arc<ShellShared>,
    handle: &rune::AppHandle<S>,
    cfg: &DebugConfig,
    body: &str,
) -> Result<Value, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if v["type"].as_str() == Some("ime") {
        let text = v["text"].as_str().unwrap_or("").to_string();
        let commit = v["action"].as_str().unwrap_or("preedit") == "commit";
        let injected = cfg.delegate.as_ref().is_some_and(|d| d.ime_inject(&text, commit));
        if injected {
            kick(state, handle);
            return Ok(json!({"ok": true}));
        }
    }
    Err("synthesized input is only implemented on windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_port_beyond_spike_harness() {
        assert!(DEFAULT_PORT > 4783);
    }

    #[test]
    fn env_port_falls_back() {
        // FOLIA_DEBUG_PORT is not set in test environments; if it is, the
        // parse path is what's under test anyway.
        match std::env::var("FOLIA_DEBUG_PORT") {
            Ok(v) => assert_eq!(env_port(), v.parse().unwrap_or(DEFAULT_PORT)),
            Err(_) => assert_eq!(env_port(), DEFAULT_PORT),
        }
    }

    #[test]
    fn debug_auth_accepts_only_the_configured_token() {
        let token = "0123456789abcdef0123456789abcdef";
        let header = "GET /api/debug/version HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Folia-Debug-Token: 0123456789abcdef0123456789abcdef\r\n\r\n";
        assert!(token_matches(header, token));
        let bearer = "GET /api/debug/version HTTP/1.1\r\nAuthorization: Bearer 0123456789abcdef0123456789abcdef\r\n\r\n";
        assert!(token_matches(bearer, token));
        assert!(!token_matches("GET /api/debug/version HTTP/1.1\r\n\r\n", token));
        assert!(!token_matches("GET /api/debug/version HTTP/1.1\r\nX-Folia-Debug-Token: short\r\n\r\n", token));
        assert!(!token_matches("GET /api/debug/version HTTP/1.1\r\nX-Folia-Debug-Token: 0123456789abcdef0123456789abcdee\r\n\r\n", token));
    }
}
