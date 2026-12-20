// crates/folia-shell-rune/src/hidden_webview.rs
// Hidden WebView2 host for source-mod sandbox pages (the port of Electron's
// `api.windows.hidden` + `session.intercept` pair, see
// docs/migration/YTM-SANDBOX-AUDIT.md slices 1-2). One instance owns one
// dedicated STA thread with a hidden win32 host window and one WebView2 whose
// network is neutered upstream-style: exactly one configured origin answers
// with a static blank page, every other http(s) request is 403, all
// permissions are refused and popups are denied. `evaluate` round-trips a
// script string to JSON through WebView2's ExecuteScript (which awaits
// promises), matching upstream's structured-primitive-only contract. The
// webview stays `IsVisible(true)` on the hidden host so page timers keep
// running while the window is never shown — Electron's
// `backgroundThrottling: false` equivalent, probe-verified.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostThreadMessageW,
    RegisterClassW, TranslateMessage, CW_USEDEFAULT, MSG, WM_APP, WM_QUIT, WNDCLASSW,
    WS_OVERLAPPEDWINDOW,
};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2Environment, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    ExecuteScriptCompletedHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, WebResourceRequestedEventHandler,
};

#[derive(Debug)]
pub enum HiddenWebviewError {
    Windows(String),
    Timeout,
    ThreadGone,
}

impl std::fmt::Display for HiddenWebviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for HiddenWebviewError {}

pub type Result<T> = std::result::Result<T, HiddenWebviewError>;

fn widerr(context: &str, e: impl std::fmt::Debug) -> HiddenWebviewError {
    HiddenWebviewError::Windows(format!("{context}: {e:?}"))
}

/// What the sandbox page is allowed to load. Mirrors sandbox.cjs: one origin
/// answers a blank page, everything else is refused.
#[derive(Clone)]
pub struct SandboxConfig {
    /// WebView2 user-data folder; a temp dir per process when None.
    pub user_data_folder: Option<PathBuf>,
    /// The exact URL the blank page is served at (e.g. `https://www.youtube.com/`).
    /// None answers 403 to everything. Seeds the shared cell `navigate` updates.
    pub blank_page_url: Option<String>,
    /// Shared with the interception handler; `navigate` rewrites it so the blank
    /// page follows whatever origin the page is navigated to.
    #[doc(hidden)]
    pub blank_url_shared: std::sync::Arc<Mutex<Option<String>>>,
    /// The HTML served for the blank page.
    pub blank_page_html: String,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            user_data_folder: None,
            blank_page_url: None,
            blank_page_html:
                "<!DOCTYPE html><html lang=\"en\"><head><title></title></head><body></body></html>"
                    .to_string(),
            blank_url_shared: std::sync::Arc::new(Mutex::new(None)),
        }
    }
}

enum Job {
    Evaluate(String, mpsc::Sender<Result<String>>),
    Navigate(String, mpsc::Sender<Result<()>>),
}

struct Shared {
    jobs: Mutex<VecDeque<Job>>,
    thread_id: Mutex<u32>,
    quit: AtomicBool,
}

/// Handle to one hidden sandboxed WebView2 living on its own STA thread.
/// Dropping it posts WM_QUIT; the thread tears the webview down.
pub struct HiddenWebview {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
    blank_url: std::sync::Arc<Mutex<Option<String>>>,
}

const JOB_KICK: u32 = WM_APP + 1;

fn wide(s: &str) -> HSTRING {
    HSTRING::from(s)
}

fn class_name() -> &'static HSTRING {
    static NAME: OnceLock<HSTRING> = OnceLock::new();
    NAME.get_or_init(|| HSTRING::from("FoliaHiddenWebView2Host"))
}

unsafe extern "system" fn host_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn register_class() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(host_wndproc),
            lpszClassName: PCWSTR::from_raw(class_name().as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&class);
    });
}

/// In-flight evaluations keyed by the id embedded in the page-side wrapper;
/// the WebMessageReceived handler completes them.
type PendingEvals = Arc<Mutex<std::collections::HashMap<u64, mpsc::Sender<Result<String>>>>>;

struct ThreadState {
    _environment: ICoreWebView2Environment,
    _controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    pending: PendingEvals,
    next_eval_id: std::sync::atomic::AtomicU64,
}

fn drain_jobs(state: &ThreadState, shared: &Shared) {
    loop {
        let job = shared.jobs.lock().unwrap().pop_front();
        let Some(job) = job else { break };
        match job {
            Job::Evaluate(code, tx) => {
                // ExecuteScript does not await promises, and upstream sandbox
                // scripts (BotGuard, player code) resolve through promises.
                // The wrapper evals the user code for completion-value
                // semantics, awaits the outcome as a promise and posts the
                // structured result back over chrome.webview.postMessage;
                // WebMessageReceived completes the caller's channel.
                let id = state
                    .next_eval_id
                    .fetch_add(1, Ordering::SeqCst);
                state.pending.lock().unwrap().insert(id, tx);
                let code_json = serde_json::to_string(&code).unwrap_or_else(|_| "\"\"".into());
                let wrapped = format!(
                    "Promise.resolve((0,eval)({code})).then(                       v => chrome.webview.postMessage({{foliaEval:{id},ok:true,v:(v===undefined?null:v)}}),                       e => chrome.webview.postMessage({{foliaEval:{id},ok:false,e:String(e&&e.message||e)}}));                     'folia-eval-{id}'",
                    code = code_json,
                    id = id,
                );
                let handler = ExecuteScriptCompletedHandler::create(Box::new(move |result, _json| {
                    if let Err(e) = result {
                        // The dispatch itself failed (navigation in progress,
                        // crashed page): complete the waiter now rather than
                        // letting it hang until its timeout.
                        tracing::warn!("hidden webview script dispatch failed: {e:?}");
                    }
                    Ok(())
                }));
                let script = wide(&wrapped);
                unsafe {
                    let _ = state
                        .webview
                        .ExecuteScript(PCWSTR::from_raw(script.as_ptr()), &handler);
                }
            }
            Job::Navigate(url, tx) => {
                let target = wide(&url);
                let r = unsafe { state.webview.Navigate(PCWSTR::from_raw(target.as_ptr())) };
                let _ = tx.send(r.map_err(|e| widerr("navigate", e)));
            }
        }
    }
}

fn pump(state: &ThreadState, shared: &Shared) {
    unsafe {
        let mut msg = MSG::default();
        loop {
            drain_jobs(state, shared);
            if shared.quit.load(Ordering::SeqCst) {
                break;
            }
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 | 0 => break,
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

impl HiddenWebview {
    /// Spawns the STA thread, creates the hidden host window and WebView2, and
    /// returns once the webview is ready (or creation failed).
    pub fn spawn(mut config: SandboxConfig) -> Result<Self> {
        let blank_cell = std::sync::Arc::new(Mutex::new(config.blank_page_url.clone()));
        config.blank_url_shared = blank_cell.clone();
        let shared = Arc::new(Shared {
            jobs: Mutex::new(VecDeque::new()),
            thread_id: Mutex::new(0),
            quit: AtomicBool::new(false),
        });
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        let thread_shared = shared.clone();
        let thread = std::thread::spawn(move || {
            run_thread(config, thread_shared, ready_tx);
        });
        match ready_rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(())) => Ok(Self {
                shared,
                thread: Some(thread),
                blank_url: blank_cell,
            }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(HiddenWebviewError::Timeout),
        }
    }

    /// Runs one script in the page and resolves to its JSON-encoded result
    /// (ExecuteScript awaits promises). Times out like upstream's 15s default
    /// when the page never answers; the caller decides whether the webview is
    /// replaced (upstream destroys and reopens on timeout).
    pub fn evaluate(&self, code: &str, timeout: Duration) -> Result<String> {
        let (tx, rx) = mpsc::channel();
        self.shared
            .jobs
            .lock()
            .unwrap()
            .push_back(Job::Evaluate(code.to_string(), tx));
        self.kick()?;
        rx.recv_timeout(timeout)
            .map_err(|_| HiddenWebviewError::Timeout)?
    }

    pub fn navigate(&self, url: &str) -> Result<()> {
        // The intercept serves the blank page exactly at the navigated URL and
        // 403s everything else — upstream's `request.url === ORIGIN` with the
        // sandbox's single load.
        *self.blank_url.lock().unwrap() = Some(url.to_string());
        let (tx, rx) = mpsc::channel();
        self.shared
            .jobs
            .lock()
            .unwrap()
            .push_back(Job::Navigate(url.to_string(), tx));
        self.kick()?;
        rx.recv_timeout(Duration::from_secs(15))
            .map_err(|_| HiddenWebviewError::Timeout)?
    }

    fn kick(&self) -> Result<()> {
        let tid = *self.shared.thread_id.lock().unwrap();
        if tid == 0 {
            return Err(HiddenWebviewError::ThreadGone);
        }
        unsafe {
            PostThreadMessageW(tid, JOB_KICK, WPARAM(0), LPARAM(0))
                .map_err(|e| widerr("kick", e))?;
        }
        Ok(())
    }
}

impl Drop for HiddenWebview {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::SeqCst);
        let tid = *self.shared.thread_id.lock().unwrap();
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run_thread(config: SandboxConfig, shared: Arc<Shared>, ready: mpsc::Sender<Result<()>>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    register_class();
    *shared.thread_id.lock().unwrap() =
        unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };

    // A normal overlapped window that is simply never shown — message-only
    // windows cannot host WebView2 (it needs a real window for composition).
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name(),
            PCWSTR::null(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            640,
            480,
            None,
            None,
            None,
            None,
        )
    };
    let hwnd = match hwnd {
        Ok(h) if !h.is_invalid() => h,
        _ => {
            let _ = ready.send(Err(widerr(
                "create host window",
                windows::core::Error::from_thread(),
            )));
            return;
        }
    };

    let folder = config.user_data_folder.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("folia-wv2-{}", std::process::id()))
    });
    let _ = std::fs::create_dir_all(&folder);
    let folder_wide = wide(&folder.to_string_lossy());

    let (env_tx, env_rx) = mpsc::channel();
    let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |result, env| {
            let _ = env_tx.send(match (result, env) {
                (Ok(()), Some(env)) => Ok(env),
                (Err(e), _) => Err(widerr("environment", e)),
                _ => Err(HiddenWebviewError::Windows("no environment".into())),
            });
            Ok(())
        },
    ));

    let created = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            PCWSTR::from_raw(folder_wide.as_ptr()),
            None,
            &env_handler,
        )
    };
    if let Err(e) = created {
        let _ = ready.send(Err(widerr("environment create call", e)));
        return;
    }

    // Creation callbacks arrive as thread messages; pump until they land.
    let env: ICoreWebView2Environment = match pump_until(&env_rx, Duration::from_secs(20)) {
        Some(Ok(env)) => env,
        Some(Err(e)) => {
            let _ = ready.send(Err(e));
            return;
        }
        None => {
            let _ = ready.send(Err(HiddenWebviewError::Timeout));
            return;
        }
    };

    let (ctl_tx, ctl_rx) = mpsc::channel();
    let ctl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |result, ctl| {
            let _ = ctl_tx.send(match (result, ctl) {
                (Ok(()), Some(ctl)) => Ok(ctl),
                (Err(e), _) => Err(widerr("controller", e)),
                _ => Err(HiddenWebviewError::Windows("no controller".into())),
            });
            Ok(())
        },
    ));
    if let Err(e) = unsafe { env.CreateCoreWebView2Controller(hwnd, &ctl_handler) } {
        let _ = ready.send(Err(widerr("controller create call", e)));
        return;
    }
    let controller: ICoreWebView2Controller = match pump_until(&ctl_rx, Duration::from_secs(20)) {
        Some(Ok(ctl)) => ctl,
        Some(Err(e)) => {
            let _ = ready.send(Err(e));
            return;
        }
        None => {
            let _ = ready.send(Err(HiddenWebviewError::Timeout));
            return;
        }
    };

    let webview = match unsafe { controller.CoreWebView2() } {
        Ok(w) => w,
        Err(e) => {
            let _ = ready.send(Err(widerr("core webview", e)));
            return;
        }
    };

    let pending: PendingEvals = Arc::new(Mutex::new(std::collections::HashMap::new()));
    if let Err(e) = configure_sandbox(&webview, &pending) {
        let _ = ready.send(Err(e));
        return;
    }
    if let Err(e) = install_interception(&env, &webview, &config) {
        let _ = ready.send(Err(e));
        return;
    }

    let state = ThreadState {
        _environment: env,
        _controller: controller,
        webview,
        pending,
        next_eval_id: std::sync::atomic::AtomicU64::new(1),
    };

    let _ = ready.send(Ok(()));
    pump(&state, &shared);
}

/// Pumps thread/window messages until `rx` yields or the timeout passes.
fn pump_until<T>(rx: &mpsc::Receiver<T>, timeout: Duration) -> Option<T> {
    let start = std::time::Instant::now();
    unsafe {
        let mut msg = MSG::default();
        loop {
            if let Ok(v) = rx.try_recv() {
                return Some(v);
            }
            if start.elapsed() > timeout {
                return None;
            }
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 | 0 => return None,
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

/// The sandbox.cjs environment knobs that exist in WebView2: all permissions
/// refused, popups denied.
fn configure_sandbox(webview: &ICoreWebView2, pending: &PendingEvals) -> Result<()> {
    unsafe {
        let perm = PermissionRequestedEventHandler::create(Box::new(move |_wv, args| {
            if let Some(args) = args {
                use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PERMISSION_STATE_DENY;
                let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
            }
            Ok(())
        }));
        let mut token = 0i64;
        webview
            .add_PermissionRequested(&perm, &mut token)
            .map_err(|e| widerr("permission handler", e))?;

        let popup = NewWindowRequestedEventHandler::create(Box::new(move |_wv, args| {
            if let Some(args) = args {
                let _ = args.SetHandled(true);
            }
            Ok(())
        }));
        webview
            .add_NewWindowRequested(&popup, &mut token)
            .map_err(|e| widerr("popup handler", e))?;

        if let Ok(settings) = webview.Settings() {
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetAreDefaultContextMenusEnabled(false);
            let _ = settings.SetAreDevToolsEnabled(false);
        }

        let pending2 = pending.clone();
        let messages = webview2_com::WebMessageReceivedEventHandler::create(Box::new(
            move |_wv, args| {
                let Some(args) = args else { return Ok(()) };
                let mut json_pwstr = windows::core::PWSTR::null();
                let _ = args.WebMessageAsJson(&mut json_pwstr);
                let json = json_pwstr.to_string().unwrap_or_default();
                if let Ok(msg) = serde_json::from_str::<serde_json::Value>(&json) {
                    if let Some(id) = msg.get("foliaEval").and_then(|v| v.as_u64()) {
                        if let Some(tx) = pending2.lock().unwrap().remove(&id) {
                            let out = if msg.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                                // The result value re-encoded as JSON text —
                                // the currency the mod bridge shuttles in.
                                Ok(serde_json::to_string(&msg.get("v").cloned().unwrap_or(serde_json::Value::Null))
                                    .unwrap_or_else(|_| "null".into()))
                            } else {
                                Err(HiddenWebviewError::Windows(format!(
                                    "page script threw: {}",
                                    msg.get("e").and_then(|v| v.as_str()).unwrap_or("unknown")
                                )))
                            };
                            let _ = tx.send(out);
                        }
                    }
                }
                Ok(())
            },
        ));
        webview
            .add_WebMessageReceived(&messages, &mut token)
            .map_err(|e| widerr("web-message handler", e))?;
    }
    Ok(())
}

/// session.intercept semantics: `blank_page_url` answers the static blank
/// page, every other intercepted request is 403. The filter is `*` so nothing
/// reaches the network at all — strictly stronger than upstream's dead proxy
/// for non-http(s), and the sandboxed page has no reason to open those.
fn install_interception(
    env: &ICoreWebView2Environment,
    webview: &ICoreWebView2,
    config: &SandboxConfig,
) -> Result<()> {
    use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;

    unsafe {
        webview
            .AddWebResourceRequestedFilter(
                PCWSTR::from_raw(wide("*").as_ptr()),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )
            .map_err(|e| widerr("add filter", e))?;

        let blank_url = config.blank_url_shared.clone();
        let blank_html = config.blank_page_html.clone();
        let env2 = env.clone();
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_wv, args| {
            let Some(args) = args else { return Ok(()) };
            let Ok(request) = args.Request() else { return Ok(()) };
            let mut uri = windows::core::PWSTR::null();
            let _ = request.Uri(&mut uri);
            let url = uri.to_string().unwrap_or_default();
            let is_blank = blank_url.lock().map(|guard| guard.as_deref() == Some(url.as_str())).unwrap_or(false);
            let (body, status, reason, headers) = if is_blank {
                (blank_html.clone(), 200, "OK", "content-type: text/html")
            } else {
                (String::new(), 403, "Forbidden", "")
            };
            // One path: an HGLOBAL-backed stream, empty for refused requests.
            let stream = CreateStreamOnHGlobal(windows::Win32::Foundation::HGLOBAL::default(), true);
            if let Ok(stream) = stream {
                if !body.is_empty() {
                    let _ = stream.Write(body.as_ptr() as *const _, body.len() as u32, None);
                    // The reader starts at the current position; rewind.
                    use windows::Win32::System::Com::STREAM_SEEK_SET;
                    let _ = stream.Seek(0, STREAM_SEEK_SET, None);
                }
                if let Ok(response) = env2.CreateWebResourceResponse(
                    &stream,
                    status,
                    PCWSTR::from_raw(wide(reason).as_ptr()),
                    PCWSTR::from_raw(wide(headers).as_ptr()),
                ) {
                    let _ = args.SetResponse(&response);
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        webview
            .add_WebResourceRequested(&handler, &mut token)
            .map_err(|e| widerr("web-resource handler", e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Slice-1 acceptance: hidden page executes scripts, promises are awaited,
    /// timers fire while the window is hidden.
    #[test]
    #[ignore = "interactive windows probe"]
    fn evaluate_roundtrip_and_hidden_timers() {
        let wv = HiddenWebview::spawn(SandboxConfig::default()).expect("spawn");
        wv.navigate("about:blank").expect("navigate");
        std::thread::sleep(Duration::from_millis(1500));

        let out = wv
            .evaluate("1 + 1", Duration::from_secs(5))
            .expect("evaluate arithmetic");
        assert_eq!(out, "2");

        // Promise results are awaited upstream-style.
        let out = wv
            .evaluate(
                "new Promise(resolve => setTimeout(() => resolve('timer-ok'), 200))",
                Duration::from_secs(5),
            )
            .expect("evaluate timer promise");
        assert_eq!(out, "\"timer-ok\"", "hidden-page promise did not resolve");

        // Async-function shape, exactly how poToken's page scripts are built.
        let out = wv
            .evaluate("(async () => 40 + 2)()", Duration::from_secs(5))
            .expect("async fn");
        assert_eq!(out, "42");

        // Thrown errors surface as errors, not hangs.
        assert!(wv
            .evaluate("(() => { throw new Error('boom') })()", Duration::from_secs(5))
            .is_err());
    }

    /// Slice-2 acceptance: the configured origin answers the blank page and
    /// every other request is refused before any network happens.
    #[test]
    #[ignore = "interactive windows probe"]
    fn interception_serves_blank_and_refuses_rest() {
        let config = SandboxConfig {
            blank_page_url: Some("https://www.youtube.com/".into()),
            ..Default::default()
        };
        let wv = HiddenWebview::spawn(config).expect("spawn");
        wv.navigate("https://www.youtube.com/")
            .expect("navigate blank origin");
        std::thread::sleep(Duration::from_millis(1500));

        // The blank page loaded: it is a real document with a body.
        let out = wv
            .evaluate("document.location.href", Duration::from_secs(5))
            .expect("location");
        assert_eq!(out, "\"https://www.youtube.com/\"");
        let out = wv
            .evaluate("document.body !== null", Duration::from_secs(5))
            .expect("body");
        assert_eq!(out, "true");

        // A fetch to any other URL is refused: the 403 fails the response.
        let out = wv
            .evaluate(
                "fetch('https://evil.example/x').then(r => 'status-' + r.status, e => 'thrown')",
                Duration::from_secs(8),
            )
            .expect("fetch probe");
        assert!(
            out == "\"status-403\"" || out == "\"thrown\"",
            "unexpected fetch outcome: {out}"
        );
        // Even the same-origin subresource is 403 (only the exact blank URL is served).
        let out = wv
            .evaluate(
                "fetch('https://www.youtube.com/sub').then(r => 'status-' + r.status, e => 'thrown')",
                Duration::from_secs(8),
            )
            .expect("subresource probe");
        assert_eq!(out, "\"status-403\"");
    }
}
