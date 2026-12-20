// The browser sign-in machinery of upstream `browserSignIn.cjs` in Rust: browser discovery,
// the sign-in window on a profile folder of the app's own, the headless cookie read, and the
// profile hygiene. Cookie values never enter a log line, an error, or a panic message.
//
// Documented transport divergence: upstream reads cookies over `--remote-debugging-pipe` fds
// 3/4 — a libuv/CRT inheritance trick with no faithful Rust-std equivalent. Here the headless
// read uses `--remote-debugging-port=0`, the `DevToolsActivePort` file Chromium writes into the
// profile folder, and one CDP websocket. The semantics upstream cares about are identical: the
// read run is headless with `--no-startup-window`, so no page is ever loaded as the account in
// a browser that pages could tell is driven; the sign-in window itself carries no debugging
// switch at all, exactly as upstream.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::OmniError;

/// The Google sign-in page, continuing to YouTube Music — upstream SIGN_IN_URL.
pub const SIGN_IN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";
/// A browser started on a folder a running browser holds ends within a fraction of a second;
/// nobody signs in and closes a window this fast.
const AT_ONCE: Duration = Duration::from_millis(2000);
/// The pipe answered in about a quarter of a second when measured; a cold start on a slow disk takes longer.
const READ_LIMIT: Duration = Duration::from_millis(15000);
/// How long a browser asked to end is given before it is forced.
const STOP_GRACE: Duration = Duration::from_millis(5000);
/// The file the app puts into the sign-in folder: by it the folder is known as the app's own.
pub const FOLDER_MARK: &str = "folia-sign-in-folder";
/// One removal pass is retried after this wait, inside the overall limit.
const REMOVE_LIMIT: Duration = Duration::from_millis(4000);
const REMOVE_AGAIN: Duration = Duration::from_millis(250);

const REQUEST_HOST: &str = "www.youtube.com";
const REQUEST_PATH: &str = "/youtubei/";
const ACCOUNT_DOMAIN: &str = ".youtube.com";

/// Why the cookies could not be read; the four fixed upstream codes, no browser text inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFailure {
    NotStarted,
    Exited,
    Timeout,
    Protocol,
}

impl ReadFailure {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotStarted => "not-started",
            Self::Exited => "exited",
            Self::Timeout => "timeout",
            Self::Protocol => "protocol",
        }
    }
}

// ---------------------------------------------------------------------------
// The cookie selection — upstream `youtubeCookies`/`cookieHeaderOf`/`isSignedIn` exact.
// ---------------------------------------------------------------------------

fn is_youtube_host(host: &str) -> bool {
    host == "youtube.com" || host.ends_with(".youtube.com")
}

/// A cookie a page set inside another site is kept apart for that site and is not sent to
/// YouTube's own pages — upstream keptForAnotherSite.
fn kept_for_another_site(cookie: &Value) -> bool {
    let site = cookie.get("partitionKey").and_then(|key| {
        key.as_str().map(str::to_owned).or_else(|| key.get("topLevelSite").and_then(Value::as_str).map(str::to_owned))
    });
    match site {
        Some(site) if !site.is_empty() => {
            let host = site.trim_start_matches("http://").trim_start_matches("https://").to_lowercase();
            !is_youtube_host(&host)
        }
        _ => false,
    }
}

/// Of everything the profile holds, the cookies of youtube.com and its subdomains, reduced to
/// the four fields the requests need.
pub fn youtube_cookies(cookies: &[Value]) -> Vec<(String, String, String, String)> {
    cookies
        .iter()
        .filter(|cookie| {
            let (Some(name), Some(_value), Some(domain)) = (
                cookie.get("name").and_then(Value::as_str),
                cookie.get("value").and_then(Value::as_str),
                cookie.get("domain").and_then(Value::as_str),
            ) else {
                return false;
            };
            let _ = name;
            is_youtube_host(domain.trim_start_matches('.').to_lowercase().as_str()) && !kept_for_another_site(cookie)
        })
        .map(|cookie| {
            (
                cookie["name"].as_str().unwrap_or_default().to_owned(),
                cookie["value"].as_str().unwrap_or_default().to_owned(),
                cookie["domain"].as_str().unwrap_or_default().to_owned(),
                cookie.get("path").and_then(Value::as_str).unwrap_or("/").to_owned(),
            )
        })
        .collect()
}

/// Whether a browser would send the cookie with a request to www.youtube.com/youtubei/.
fn sent_with_requests(domain: &str, path: &str) -> bool {
    let domain = domain.to_lowercase();
    let folder = if path.ends_with('/') { path.to_owned() } else { format!("{path}/") };
    let domain_matches = if let Some(stripped) = domain.strip_prefix('.') {
        format!(".{REQUEST_HOST}").ends_with(&format!(".{stripped}")) || domain == format!(".{REQUEST_HOST}")
    } else {
        domain == REQUEST_HOST
    };
    // Upstream: `(domain.startsWith('.') ? `.${REQUEST_HOST}`.endsWith(domain) : domain === REQUEST_HOST)`
    let upstream_match = if domain.starts_with('.') { format!(".{REQUEST_HOST}").ends_with(&domain) } else { domain == REQUEST_HOST };
    let _ = domain_matches;
    upstream_match && REQUEST_PATH.starts_with(&folder)
}

/// One Cookie header for requests to www.youtube.com: each name once, and of two the account's
/// own (.youtube.com) wins.
pub fn cookie_header_of(cookies: &[(String, String, String, String)]) -> String {
    let mut chosen: Vec<(String, String, String, String)> = Vec::new();
    for cookie in cookies {
        if cookie.0.is_empty() || !sent_with_requests(&cookie.2, &cookie.3) {
            continue;
        }
        let held = chosen.iter().position(|held| held.0 == cookie.0);
        match held {
            Some(index) => {
                if chosen[index].2 != ACCOUNT_DOMAIN && cookie.2 == ACCOUNT_DOMAIN {
                    chosen[index] = cookie.clone();
                }
            }
            None => chosen.push(cookie.clone()),
        }
    }
    chosen.iter().map(|cookie| format!("{}={}", cookie.0, cookie.1)).collect::<Vec<_>>().join("; ")
}

/// The requests are signed with SAPISID: this is the test.
pub fn is_signed_in(cookies: &[(String, String, String, String)]) -> bool {
    cookies.iter().any(|cookie| cookie.0 == "SAPISID" && cookie.2 == ACCOUNT_DOMAIN && !cookie.1.is_empty())
}

/// The SAPISID value itself, for the Authorization signing.
pub fn sapisid_of(cookies: &[(String, String, String, String)]) -> Option<String> {
    cookies.iter().find(|cookie| cookie.0 == "SAPISID" && cookie.2 == ACCOUNT_DOMAIN && !cookie.1.is_empty()).map(|cookie| cookie.1.clone())
}

/// `Authorization: SAPISIDHASH` as youtubei.js signs: the time, then the sha1 of the time, the
/// SAPISID and the origin spaced. The hash is the account's signature; it is never logged.
pub fn sapisid_hash(sapisid: &str, origin: &str, millis: u64) -> String {
    use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
    let payload = format!("{millis} {sapisid} {origin}");
    let hash = digest(&SHA1_FOR_LEGACY_USE_ONLY, payload.as_bytes());
    format!("SAPISIDHASH {millis}_{}", hex_lower(hash.as_ref()))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

// ---------------------------------------------------------------------------
// Browser discovery — upstream browserPlaces/registeredPlaces.
// ---------------------------------------------------------------------------

/// The browsers in upstream order: the four stable, then Chrome's channels, then Helium.
/// (name, path pieces under a programs folder, per-user only)
const BROWSERS: &[(&str, &[&str], bool)] = &[
    ("Chrome", &["Google", "Chrome", "Application", "chrome.exe"], false),
    ("Edge", &["Microsoft", "Edge", "Application", "msedge.exe"], false),
    ("Chromium", &["Chromium", "Application", "chrome.exe"], false),
    ("Brave", &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"], false),
    ("Chrome Beta", &["Google", "Chrome Beta", "Application", "chrome.exe"], false),
    ("Chrome Dev", &["Google", "Chrome Dev", "Application", "chrome.exe"], false),
    ("Chrome Canary", &["Google", "Chrome SxS", "Application", "chrome.exe"], true),
    ("Helium", &["imput", "Helium", "Application", "chrome.exe"], false),
];

/// The executables a browser from the registry may be.
const REGISTERED_NAMES: &[&str] = &["chrome.exe", "msedge.exe", "brave.exe"];

fn install_candidates() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut shared_roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(root) = std::env::var_os(var) {
            let root = PathBuf::from(root);
            if !shared_roots.contains(&root) {
                shared_roots.push(root);
            }
        }
    }
    for root in &shared_roots {
        for (name, pieces, own_only) in BROWSERS {
            if *own_only {
                continue;
            }
            let mut file = root.clone();
            for piece in *pieces {
                file.push(piece);
            }
            out.push((name.to_string(), file));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        for (name, pieces, _) in BROWSERS {
            let mut file = PathBuf::from(&local);
            for piece in *pieces {
                file.push(piece);
            }
            out.push((name.to_string(), file));
        }
    }
    out
}

/// The executable a registry command starts: the path in quotes at its start, or the text up
/// to the first ".exe" followed by a space or the end.
fn command_executable(command: &str) -> Option<PathBuf> {
    let text = command.trim();
    if let Some(rest) = text.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return Some(PathBuf::from(&rest[..end]));
        }
    }
    let lower = text.to_lowercase();
    if let Some(index) = lower.find(".exe") {
        let end = index + 4;
        let after = lower[end..].trim_start();
        if after.is_empty() || text.as_bytes().get(end).is_some_and(|byte| byte.is_ascii_whitespace()) {
            return Some(PathBuf::from(&text[..end]));
        }
    }
    None
}

/// Windows: the registry commands upstream reads through PowerShell — the default https
/// browser first, then every browser registered under StartMenuInternet. Exact upstream script.
const REGISTERED_ON_WINDOWS: &str = concat!(
    "[Console]::OutputEncoding = [Text.Encoding]::UTF8; $ErrorPreference = \"SilentlyContinue\";",
    " $command = { param($key) (Get-ItemProperty -LiteralPath $key).'(default)' };",
    " foreach ($choice in \"UserChoiceLatest\", \"UserChoice\") {",
    " $key = \"HKCU:\\Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\$choice\";",
    " $id = (Get-ItemProperty -LiteralPath \"$key\\ProgId\").ProgId; if (-not $id) { $id = (Get-ItemProperty -LiteralPath $key).ProgId };",
    " if ($id) { & $command \"Registry::HKEY_CLASSES_ROOT\\$id\\shell\\open\\command\" } };",
    " foreach ($root in \"HKCU:\\SOFTWARE\\Clients\\StartMenuInternet\", \"HKLM:\\SOFTWARE\\Clients\\StartMenuInternet\", \"HKLM:\\SOFTWARE\\WOW6432Node\\Clients\\StartMenuInternet\") {",
    " Get-ChildItem -LiteralPath $root | ForEach-Object { & $command (Join-Path $_.PSPath \"shell\\open\\command\") } };",
    " exit 0"
);

fn registered_browsers() -> Vec<PathBuf> {
    let system_root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let powershell = system_root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let output = std::process::Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", REGISTERED_ON_WINDOWS])
        .output();
    let Ok(output) = output else { return Vec::new() };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut seen = Vec::new();
    for line in stdout.lines() {
        let Some(file) = command_executable(line) else { continue };
        if !file.is_absolute() {
            continue;
        }
        let Some(name) = file.file_name().and_then(|name| name.to_str()).map(str::to_lowercase) else { continue };
        if !REGISTERED_NAMES.contains(&name.as_str()) {
            continue;
        }
        let key = file.to_string_lossy().to_lowercase();
        if seen.iter().any(|held: &PathBuf| held.to_string_lossy().to_lowercase() == key) {
            continue;
        }
        seen.push(file);
    }
    seen
}

/// The path of a browser: the installed places first, then what the registry names. None is no
/// error upstream — it is told and the start is refused later.
pub fn find_browser() -> Option<(String, PathBuf)> {
    for (name, file) in install_candidates() {
        if file.exists() {
            return Some((name, file));
        }
    }
    if cfg!(windows) {
        for file in registered_browsers() {
            if file.exists() {
                return Some(("a browser from the registry".to_owned(), file));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// The sign-in window — upstream openSignIn.
// ---------------------------------------------------------------------------

/// How the browser run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The browser ended after the person had used it: the cookies can be read now.
    Closed,
    /// It ended within AT_ONCE or never started: a running browser holds the folder, or it cannot start.
    AtOnce,
    /// `stop` was called.
    Stopped,
}

/// The folder gets the app's mark before a browser puts anything into it.
pub fn mark_folder(dir: &Path) -> Result<(), OmniError> {
    std::fs::create_dir_all(dir).map_err(|err| OmniError::Response(format!("sign-in folder: {err}")))?;
    std::fs::write(dir.join(FOLDER_MARK), "").map_err(|err| OmniError::Response(format!("sign-in folder mark: {err}")))?;
    Ok(())
}

/// A switch both runs of the browser are given so portable-launcher browsers hold the process.
const PORTABLE_HOLD: &str = "--portable";

fn browser_args(profile_dir: &Path, headless_read: bool) -> Vec<String> {
    let mut args = Vec::new();
    if headless_read {
        args.push("--headless=new".to_owned());
        args.push("--remote-debugging-port=0".to_owned());
        args.push("--no-startup-window".to_owned());
    }
    args.push(format!("--user-data-dir={}", profile_dir.display()));
    args.push("--no-first-run".to_owned());
    args.push("--no-default-browser-check".to_owned());
    if cfg!(windows) {
        args.push(PORTABLE_HOLD.to_owned());
    }
    if !headless_read {
        args.push(SIGN_IN_URL.to_owned());
    }
    args
}

/// Opens the sign-in window; the answer is the handle the caller awaits and can stop.
/// Upstream starts the browser detached so quitting the app does not end it — Rust does not
/// kill children on exit by default on Windows, which is the same truth.
pub fn open_sign_in(browser: &Path, profile_dir: &Path) -> Result<SignInRun, OmniError> {
    mark_folder(profile_dir)?;
    let child = tokio::process::Command::new(browser)
        .args(browser_args(profile_dir, false))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(false)
        .spawn()
        .map_err(|_| OmniError::Unsupported("sign-in: the browser could not be started"))?;
    Ok(SignInRun {
        child: std::sync::Arc::new(tokio::sync::Mutex::new(Some(child))),
        started: Instant::now(),
        stopping: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    })
}

pub struct SignInRun {
    child: std::sync::Arc<tokio::sync::Mutex<Option<tokio::process::Child>>>,
    started: Instant,
    stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl SignInRun {
    /// Waits for the browser to end and classifies the end exactly as upstream.
    pub async fn wait(&self) -> Outcome {
        let child = self.child.lock().await.take();
        let Some(mut child) = child else { return Outcome::AtOnce };
        let ended = child.wait().await;
        if ended.is_err() {
            return Outcome::AtOnce;
        }
        if self.stopping.load(std::sync::atomic::Ordering::SeqCst) {
            Outcome::Stopped
        } else if self.started.elapsed() < AT_ONCE {
            Outcome::AtOnce
        } else {
            Outcome::Closed
        }
    }

    /// Ends the browser: on Windows upstream's stop is immediate and unsaved work is lost —
    /// so it is for cancelling and for a sign-in whose time ran out. `tokio`'s kill is that.
    pub async fn stop(&self) {
        self.stopping.store(true, std::sync::atomic::Ordering::SeqCst);
        let mut guard = self.child.lock().await;
        if let Some(child) = guard.as_mut() {
            let _ = child.start_kill();
        }
    }
}

// ---------------------------------------------------------------------------
// The headless cookie read — upstream readCookies, pipe→websocket as documented above.
// ---------------------------------------------------------------------------

/// Reads the YouTube cookies of the profile: starts the browser headless with debugging on an
/// ephemeral port, asks for all cookies over CDP, asks it to close and waits for its end.
pub async fn read_cookies(browser: &Path, profile_dir: &Path) -> Result<Vec<Value>, ReadFailure> {
    let child = tokio::process::Command::new(browser)
        .args(browser_args(profile_dir, true))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(_) => return Err(ReadFailure::NotStarted),
    };
    let limit = Instant::now() + READ_LIMIT;

    // The DevToolsActivePort file appears once the debugging socket listens: the port on the
    // first line, the browser target's websocket path on the second.
    let active_port = profile_dir.join("DevToolsActivePort");
    let mut target: Option<(u16, String)> = None;
    while Instant::now() < limit {
        if let Ok(text) = std::fs::read_to_string(&active_port) {
            let mut lines = text.lines();
            if let (Some(port), Some(path)) = (lines.next().and_then(|line| line.trim().parse::<u16>().ok()), lines.next()) {
                target = Some((port, path.trim().to_owned()));
                break;
            }
        }
        // A browser that ended without writing the file is 'exited' upstream.
        if child.try_wait().ok().flatten().is_some() {
            return Err(ReadFailure::Exited);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let Some((port, ws_path)) = target else {
        let _ = child.kill().await;
        return Err(if child.try_wait().ok().flatten().is_some() { ReadFailure::Exited } else { ReadFailure::Timeout });
    };

    let url = format!("ws://127.0.0.1:{port}{ws_path}");
    use futures_util::{SinkExt, StreamExt};
    let connected = tokio_tungstenite::connect_async(&url).await;
    let answer = match connected {
        Ok((mut socket, _)) => {
            let ask = serde_json::json!({ "id": 1, "method": "Storage.getCookies" }).to_string();
            let mut cookies = None;
            if socket.send(tokio_tungstenite::tungstenite::Message::Text(ask.into())).await.is_ok() {
                while Instant::now() < limit {
                    let next = tokio::time::timeout(Duration::from_millis(500), socket.next()).await;
                    let Ok(Some(Ok(message))) = next else {
                        if child.try_wait().ok().flatten().is_some() {
                            break;
                        }
                        continue;
                    };
                    let text = match message {
                        tokio_tungstenite::tungstenite::Message::Text(text) => text,
                        _ => continue,
                    };
                    let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
                        break;
                    };
                    if parsed.get("id").and_then(Value::as_u64) != Some(1) {
                        continue;
                    }
                    match parsed.pointer("/result/cookies").and_then(Value::as_array) {
                        Some(list) => cookies = Some(list.clone()),
                        None => {}
                    };
                    break;
                }
            }
            if cookies.is_some() {
                let close = serde_json::json!({ "id": 2, "method": "Browser.close" }).to_string();
                let _ = socket.send(tokio_tungstenite::tungstenite::Message::Text(close.into())).await;
            }
            cookies
        }
        Err(_) => None,
    };

    match answer {
        Some(cookies) => {
            // The browser is given a moment to close itself; what does not is ended by force.
            let graceful = tokio::time::timeout(STOP_GRACE, child.wait()).await;
            if graceful.is_err() {
                let _ = child.kill().await;
            }
            Ok(cookies)
        }
        None => {
            let _ = child.kill().await;
            if Instant::now() >= limit {
                Err(ReadFailure::Timeout)
            } else if child.try_wait().ok().flatten().is_some() {
                Err(ReadFailure::Exited)
            } else {
                Err(ReadFailure::Protocol)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Profile hygiene — upstream removeProfile/endLeftBrowsers, Windows.
// ---------------------------------------------------------------------------

/// Whether the folder is the app's own sign-in folder: it holds the mark, or the "Local State"
/// a browser writes on its first run, or it is empty, or it is not there at all.
fn holds_only_a_profile(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Ok(entries) => {
            let names: Vec<String> = entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
            names.is_empty() || names.iter().any(|name| name == FOLDER_MARK || name == "Local State")
        }
        Err(_) => true,
    }
}

/// Removes the profile folder and with it the Google session the browser keeps there. false
/// when it is still there afterwards. The same refusals as upstream: nothing is deleted whose
/// path is not a profile folder of the app's own.
pub async fn remove_profile(profile_dir: &Path) -> bool {
    let own = profile_dir.is_absolute()
        && profile_dir.parent().is_some_and(|parent| parent != profile_dir)
        && !profile_dir.components().any(|part| part.as_os_str() == "..")
        && holds_only_a_profile(profile_dir);
    if !own {
        return false;
    }
    let started = Instant::now();
    loop {
        // One pass: everything in it, then the folder. A held file fails the pass and the pass
        // is tried again inside the limit, as upstream's.
        let pass = std::fs::remove_dir_all(profile_dir);
        if pass.is_ok() || !profile_dir.exists() {
            return true;
        }
        if started.elapsed() + REMOVE_AGAIN > REMOVE_LIMIT {
            return false;
        }
        tokio::time::sleep(REMOVE_AGAIN).await;
    }
}

/// Windows: ends the processes whose command line holds the folder — the browsers an earlier
/// run of the app left on it. Upstream lists them through PowerShell CIM and kills by id;
/// nothing whose command line only comes close is ended.
const LIST_ON_WINDOWS: &str = concat!(
    "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-CimInstance Win32_Process",
    " | Where-Object { $_.CommandLine -and $_.CommandLine.Contains($env:FOLIA_SIGN_IN_FOLDER) }",
    " | ForEach-Object { [string]$_.ProcessId + [char]32 + $_.CommandLine }"
);

pub async fn end_left_browsers(profile_dir: &Path) -> bool {
    if !cfg!(windows) {
        return true;
    }
    let system_root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let powershell = system_root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let output = std::process::Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", LIST_ON_WINDOWS])
        .env("FOLIA_SIGN_IN_FOLDER", profile_dir)
        .output();
    let Ok(output) = output else { return false };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut all_ended = true;
    for line in stdout.lines() {
        let Some(pid) = line.split(' ').next().and_then(|text| text.parse::<u32>().ok()) else { continue };
        if pid == std::process::id() {
            continue;
        }
        // taskkill by id; a process already gone answers failure, which is as good as ended.
        let killed = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/F", "/T"]).output();
        match killed {
            Ok(out) if out.status.success() => {}
            _ => all_ended = false,
        }
    }
    all_ended
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, value: &str, domain: &str, path: &str) -> (String, String, String, String) {
        (name.to_owned(), value.to_owned(), domain.to_owned(), path.to_owned())
    }

    #[test]
    fn header_prefers_the_accounts_own_domain() {
        let cookies = vec![
            cookie("SAPISID", "weaker", "www.youtube.com", "/"),
            cookie("SAPISID", "stronger", ".youtube.com", "/"),
            cookie("OTHER", "x", ".youtube.com", "/"),
        ];
        let header = cookie_header_of(&cookies);
        assert!(header.contains("SAPISID=stronger"));
        assert!(header.contains("OTHER=x"));
        assert!(is_signed_in(&cookies));
    }

    #[test]
    fn path_scope_is_upstream_exact() {
        assert!(sent_with_requests(".youtube.com", "/"));
        assert!(!sent_with_requests(".youtube.com", "/youtubei/deeper"));
        assert!(!sent_with_requests("music.youtube.com", "/"));
        assert!(sent_with_requests("www.youtube.com", "/"));
    }

    #[test]
    fn registry_command_parsing() {
        assert_eq!(
            command_executable("\"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe\" --single-argument"),
            Some(PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"))
        );
        assert_eq!(command_executable("C:\\incomplete\\noexe --flag"), None);
    }

    /// Live smoke test of the read chain on the real machine: a headless browser on a fresh
    /// profile folder is asked for its cookies over CDP. Run explicitly:
    /// `cargo test -p folia-omni ytm_browser_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn ytm_browser_smoke_read_chain() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let Some((name, browser)) = find_browser() else {
                eprintln!("no browser found — nothing to smoke test");
                return;
            };
            eprintln!("browser: {name} ({})", browser.display());
            let dir = std::env::temp_dir().join("folia-ytm-smoke");
            let _ = std::fs::remove_dir_all(&dir);
            mark_folder(&dir).unwrap();
            let result = read_cookies(&browser, &dir).await;
            match &result {
                Ok(cookies) => eprintln!("read ok: {} cookies in a fresh profile", cookies.len()),
                Err(failure) => panic!("read failed: {}", failure.code()),
            }
            assert!(result.is_ok());
            assert!(remove_profile(&dir).await, "profile removal");
            eprintln!("smoke test passed");
        });
    }

    #[test]
    fn sapisidhash_shape() {
        let hash = sapisid_hash("value", "https://music.youtube.com", 1700000000000);
        assert!(hash.starts_with("SAPISIDHASH 1700000000000_"));
        assert_eq!(hash.len(), "SAPISIDHASH 1700000000000_".len() + 40);
    }
}
