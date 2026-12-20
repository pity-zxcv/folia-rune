//! Downloaded mpv runtime installer.
//!
//! The network/filesystem work follows upstream `mpvRuntimeInstaller.cjs`:
//! original URL then HTTPS mirror templates, byte-count and sha256 verification
//! before extraction, safe archive entry validation, atomic version-directory
//! handoff, a runnable `--version` probe, and retention of the newest two
//! installed runtimes.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use ring::digest::{Context, SHA256};

use crate::runtime::parse_mpv_version;
use crate::runtime_manifest::{
    RuntimeBuild, RuntimeInstallTarget, asset_name_of, download_sources_for, embedded_manifest,
    executable_path_for, resolve_install_target, runtime_root_for, safe_entry_segments,
    ArchiveEntry,
};
use crate::runtime::compare_mpv_versions;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
const RESPOND_TIMEOUT: Duration = Duration::from_secs(45);
const FAILOVER_RESPOND_TIMEOUT: Duration = Duration::from_secs(15);
const FAILOVER_STALL_TIMEOUT: Duration = Duration::from_secs(20);
const FAILOVER_SLOW_AFTER: Duration = Duration::from_secs(10);
const FAILOVER_MIN_BYTES_PER_SECOND: u64 = 256 * 1024;
const KEEP_VERSIONS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HifiInstallProgress {
    pub phase: String,
    pub version: Option<String>,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HifiInstallResult {
    pub ok: bool,
    pub error_code: Option<String>,
    pub version: Option<String>,
    pub executable_path: Option<PathBuf>,
}

fn progress_slot() -> &'static RwLock<Option<HifiInstallProgress>> {
    static PROGRESS: OnceLock<RwLock<Option<HifiInstallProgress>>> = OnceLock::new();
    PROGRESS.get_or_init(|| RwLock::new(None))
}

fn current_cancel() -> &'static Mutex<Option<Arc<AtomicBool>>> {
    static CURRENT: OnceLock<Mutex<Option<Arc<AtomicBool>>>> = OnceLock::new();
    CURRENT.get_or_init(|| Mutex::new(None))
}

pub fn install_progress() -> Option<HifiInstallProgress> {
    progress_slot().read().expect("install progress lock").clone()
}

pub fn installing_now() -> bool {
    current_cancel().lock().expect("install lock").is_some()
}

pub fn cancel_install() -> bool {
    let guard = current_cancel().lock().expect("install lock");
    if let Some(cancel) = guard.as_ref() {
        cancel.store(true, Ordering::SeqCst);
        true
    } else {
        false
    }
}

fn report(progress: HifiInstallProgress) {
    *progress_slot().write().expect("install progress lock") = Some(progress);
}

fn remove_quietly(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

fn cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::SeqCst)
}

fn hex_digest(context: Context) -> String {
    context.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256_file(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut context = Context::new(&SHA256);
    let mut buffer = [0_u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        context.update(&buffer[..read]);
    }
    Ok(hex_digest(context))
}

async fn download_one(
    url: &str,
    build: &RuntimeBuild,
    part_path: &Path,
    cancel: &AtomicBool,
    version: &str,
    failover: bool,
) -> Result<(), String> {
    if cancelled(cancel) {
        return Err("INSTALL_CANCELLED".to_owned());
    }
    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::new();
    let response_timeout = if failover { FAILOVER_RESPOND_TIMEOUT } else { RESPOND_TIMEOUT };
    let response = tokio::time::timeout(response_timeout, client.get(url).send())
        .await
        .map_err(|_| "INSTALL_FAILED".to_owned())?
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err("INSTALL_FAILED".to_owned());
    }
    let mut file = fs::File::create(part_path).map_err(|error| error.to_string())?;
    let mut stream = response.bytes_stream();
    let mut context = Context::new(&SHA256);
    let mut received = 0_u64;
    let mut last_emit = Instant::now() - PROGRESS_INTERVAL;
    let started = Instant::now();
    let emit = |received: u64| {
        report(HifiInstallProgress {
            phase: "downloading".to_owned(),
            version: Some(version.to_owned()),
            received_bytes: received,
            total_bytes: build.bytes,
            error_code: None,
        });
    };
    emit(0);
    loop {
        if cancelled(cancel) {
            return Err("INSTALL_CANCELLED".to_owned());
        }
        let next = stream.next();
        let chunk = if failover {
            match tokio::time::timeout(FAILOVER_STALL_TIMEOUT, next).await {
                Ok(chunk) => chunk,
                Err(_) => return Err("INSTALL_FAILED".to_owned()),
            }
        } else {
            next.await
        };
        let Some(chunk) = chunk else { break };
        let chunk = chunk.map_err(|error| error.to_string())?;
        received = received.saturating_add(chunk.len() as u64);
        if received > build.bytes {
            return Err("INSTALL_CHECKSUM_MISMATCH".to_owned());
        }
        context.update(&chunk);
        file.write_all(&chunk).map_err(|error| error.to_string())?;
        if last_emit.elapsed() >= PROGRESS_INTERVAL {
            emit(received);
            last_emit = Instant::now();
        }
        if failover && started.elapsed() >= FAILOVER_SLOW_AFTER
            && (received as f64 / started.elapsed().as_secs_f64().max(0.001)) < FAILOVER_MIN_BYTES_PER_SECOND as f64
        {
            return Err("INSTALL_FAILED".to_owned());
        }
    }
    file.flush().map_err(|error| error.to_string())?;
    drop(file);
    emit(received);
    report(HifiInstallProgress {
        phase: "verifying".to_owned(),
        version: Some(version.to_owned()),
        received_bytes: received,
        total_bytes: build.bytes,
        error_code: None,
    });
    if received != build.bytes || hex_digest(context) != build.sha256 {
        return Err("INSTALL_CHECKSUM_MISMATCH".to_owned());
    }
    Ok(())
}

fn extract_zip(zip_path: &Path, tmp_dir: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let file = fs::File::open(zip_path).map_err(|error| error.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    for index in 0..archive.len() {
        if cancelled(cancel) {
            return Err("INSTALL_CANCELLED".to_owned());
        }
        let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
        let name = entry.name().to_owned();
        let segments = match safe_entry_segments(&name) {
            ArchiveEntry::Unsafe => return Err("INSTALL_FAILED".to_owned()),
            ArchiveEntry::Directory => continue,
            ArchiveEntry::File(segments) => segments,
        };
        if name.to_ascii_lowercase().ends_with(".pdb") {
            continue;
        }
        let destination = segments.iter().fold(tmp_dir.to_path_buf(), |path, segment| path.join(segment));
        if !destination.starts_with(tmp_dir) {
            return Err("INSTALL_FAILED".to_owned());
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut output = fs::File::create(&destination).map_err(|error| error.to_string())?;
        std::io::copy(&mut entry, &mut output).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn extract_archive(build: &RuntimeBuild, zip_path: &Path, tmp_dir: &Path, cancel: &AtomicBool, platform: &str) -> Result<(), String> {
    fs::create_dir_all(tmp_dir).map_err(|error| error.to_string())?;
    if (platform == "macos" || platform == "darwin") && (build.archive == "zip" || build.archive == "zip+tar.gz") {
        let status = std::process::Command::new("ditto")
            .args(["-x", "-k"])
            .arg(zip_path)
            .arg(tmp_dir)
            .status()
            .map_err(|error| error.to_string())?;
        if !status.success() {
            return Err("INSTALL_FAILED".to_owned());
        }
        if build.archive == "zip+tar.gz" {
            let tarball_name = build.tarball.as_deref().filter(|name| {
                !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
            }).ok_or_else(|| "INSTALL_FAILED".to_owned())?;
            let tarball = tmp_dir.join(tarball_name);
            let status = std::process::Command::new("tar")
                .arg("-xzf")
                .arg(&tarball)
                .arg("-C")
                .arg(tmp_dir)
                .status()
                .map_err(|error| error.to_string())?;
            if !status.success() {
                return Err("INSTALL_FAILED".to_owned());
            }
            let _ = fs::remove_file(tarball);
        }
        return Ok(());
    }
    if (platform == "windows" || platform == "win32") && build.archive == "zip" {
        return extract_zip(zip_path, tmp_dir, cancel);
    }
    Err("INSTALL_FAILED".to_owned())
}

fn probe_version_output(path: &Path) -> bool {
    std::process::Command::new(path)
        .arg("--version")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| parse_mpv_version(&String::from_utf8_lossy(&output.stdout)))
        .is_some()
}

fn executable_runs(path: &Path) -> bool {
    if probe_version_output(path) {
        return true;
    }
    // The official Windows mpv.exe is a GUI-subsystem executable. As upstream,
    // probe the adjacent mpv.com console wrapper while still installing and
    // launching mpv.exe itself.
    if cfg!(windows) && path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.eq_ignore_ascii_case("mpv.exe")) {
        let wrapper = path.with_file_name("mpv.com");
        return wrapper.is_file() && probe_version_output(&wrapper);
    }
    false
}

fn prune_leftovers(root: &Path, active: &[PathBuf]) {
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if active.iter().any(|active| active == &path) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let leftover = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                name.ends_with(".tmp")
            } else {
                name.ends_with(".part") || name.ends_with(".zip")
            };
            if leftover {
                remove_quietly(&path);
            }
        }
    }
}

fn prune(root: &Path, installed_version: &str, active: &[PathBuf]) {
    let Ok(entries) = fs::read_dir(root) else { return };
    let mut versions: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.ends_with(".tmp") && crate::runtime::is_supported_mpv_version(name))
        .collect();
    versions.sort_by(|a, b| compare_mpv_versions(b, a));
    let mut keep = vec![installed_version.to_owned()];
    for version in &versions {
        if keep.len() >= KEEP_VERSIONS {
            break;
        }
        if !keep.contains(version) {
            keep.push(version.clone());
        }
    }
    for version in versions {
        if !keep.contains(&version) {
            remove_quietly(&root.join(version));
        }
    }
    prune_leftovers(root, active);
}

fn rename_with_retry(from: &Path, to: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let mut delay = Duration::from_millis(100);
    let mut waited = Duration::ZERO;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) => {
                if !(cfg!(windows) && waited + delay <= Duration::from_secs(8) && !cancelled(cancel)) {
                    return Err(error.to_string());
                }
                std::thread::sleep(delay);
                waited += delay;
                delay = (delay * 2).min(Duration::from_secs(1));
            }
        }
    }
}

async fn run_install(
    target: RuntimeInstallTarget,
    user_data: &Path,
    cancel: Arc<AtomicBool>,
    platform: &str,
) -> HifiInstallResult {
    let version = target.version.clone();
    let build = target.build.clone();
    let root = runtime_root_for(user_data);
    let zip_path = root.join(asset_name_of(&build.url));
    let part_path = PathBuf::from(format!("{}.part", zip_path.to_string_lossy()));
    let tmp_dir = root.join(format!("{version}.tmp"));
    let final_dir = root.join(&version);
    let executable_path = executable_path_for(&final_dir, &build);
    let emit_error = |phase: &str, error_code: &str, received: u64| {
        report(HifiInstallProgress {
            phase: phase.to_owned(),
            version: Some(version.clone()),
            received_bytes: received,
            total_bytes: build.bytes,
            error_code: Some(error_code.to_owned()),
        });
    };
    let finish = |result: HifiInstallResult| result;

    if executable_runs(&executable_path) {
        report(HifiInstallProgress { phase: "done".into(), version: Some(version.clone()), received_bytes: build.bytes, total_bytes: build.bytes, error_code: None });
        return finish(HifiInstallResult { ok: true, error_code: None, version: Some(version), executable_path: Some(executable_path) });
    }
    if fs::create_dir_all(&root).is_err() {
        emit_error("error", "INSTALL_FAILED", 0);
        return finish(HifiInstallResult { ok: false, error_code: Some("INSTALL_FAILED".into()), version: Some(version), executable_path: None });
    }
    prune_leftovers(&root, &[part_path.clone(), zip_path.clone(), tmp_dir.clone()]);
    remove_quietly(&part_path);
    remove_quietly(&tmp_dir);

    let mut received = if zip_path.is_file()
        && zip_path.metadata().is_ok_and(|metadata| metadata.len() == build.bytes)
        && sha256_file(&zip_path).is_ok_and(|digest| digest == build.sha256)
    {
        build.bytes
    } else {
        remove_quietly(&zip_path);
        let manifest = embedded_manifest();
        let mut last_error = "INSTALL_FAILED".to_owned();
        let sources = download_sources_for(&manifest, &build);
        for (index, url) in sources.iter().enumerate() {
            match download_one(url, &build, &part_path, &cancel, &version, index + 1 < sources.len()).await {
                Ok(()) => {
                    if fs::rename(&part_path, &zip_path).is_ok() {
                        last_error.clear();
                        break;
                    }
                    last_error = "INSTALL_FAILED".to_owned();
                }
                Err(error) => {
                    last_error = error;
                    if last_error == "INSTALL_CANCELLED" {
                        break;
                    }
                    remove_quietly(&part_path);
                }
            }
        }
        if last_error.is_empty() {
            build.bytes
        } else {
            remove_quietly(&part_path);
            remove_quietly(&tmp_dir);
            let code = if cancelled(&cancel) { "INSTALL_CANCELLED" } else { last_error.as_str() };
            emit_error(if code == "INSTALL_CANCELLED" { "cancelled" } else { "error" }, code, 0);
            return finish(HifiInstallResult { ok: false, error_code: Some(code.to_owned()), version: Some(version), executable_path: None });
        }
    };

    if cancelled(&cancel) {
        received = 0;
    }
    if cancelled(&cancel) {
        remove_quietly(&part_path);
        remove_quietly(&tmp_dir);
        remove_quietly(&zip_path);
        emit_error("cancelled", "INSTALL_CANCELLED", received);
        return finish(HifiInstallResult { ok: false, error_code: Some("INSTALL_CANCELLED".into()), version: Some(version), executable_path: None });
    }

    report(HifiInstallProgress { phase: "extracting".into(), version: Some(version.clone()), received_bytes: build.bytes, total_bytes: build.bytes, error_code: None });
    let extract_result = extract_archive(&build, &zip_path, &tmp_dir, &cancel, platform);
    if extract_result.is_err() || cancelled(&cancel) {
        remove_quietly(&part_path);
        remove_quietly(&tmp_dir);
        remove_quietly(&zip_path);
        let code = if cancelled(&cancel) { "INSTALL_CANCELLED" } else { "INSTALL_FAILED" };
        emit_error(if code == "INSTALL_CANCELLED" { "cancelled" } else { "error" }, code, build.bytes);
        return finish(HifiInstallResult { ok: false, error_code: Some(code.to_owned()), version: Some(version), executable_path: None });
    }

    let staged_executable = executable_path_for(&tmp_dir, &build);
    if !staged_executable.is_file() {
        remove_quietly(&tmp_dir);
        remove_quietly(&zip_path);
        emit_error("error", "INSTALL_FAILED", build.bytes);
        return finish(HifiInstallResult { ok: false, error_code: Some("INSTALL_FAILED".into()), version: Some(version), executable_path: None });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = fs::metadata(&staged_executable) {
            let mut permissions = metadata.permissions();
            permissions.set_mode(0o755);
            let _ = fs::set_permissions(&staged_executable, permissions);
        }
    }

    remove_quietly(&final_dir);
    if rename_with_retry(&tmp_dir, &final_dir, &cancel).is_err() {
        remove_quietly(&tmp_dir);
        emit_error("error", "INSTALL_FAILED", build.bytes);
        return finish(HifiInstallResult { ok: false, error_code: Some("INSTALL_FAILED".into()), version: Some(version), executable_path: None });
    }
    remove_quietly(&zip_path);
    if !executable_runs(&executable_path) {
        prune(&root, &version, &[]);
        emit_error("error", "INSTALL_FAILED", build.bytes);
        return finish(HifiInstallResult { ok: false, error_code: Some("INSTALL_FAILED".into()), version: Some(version), executable_path: None });
    }
    prune(&root, &version, &[]);
    report(HifiInstallProgress { phase: "done".into(), version: Some(version.clone()), received_bytes: build.bytes, total_bytes: build.bytes, error_code: None });
    finish(HifiInstallResult { ok: true, error_code: None, version: Some(version), executable_path: Some(executable_path) })
}

/// Install the manifest's target for this machine. A concurrent second call is
/// rejected rather than starting a competing download; upstream returns the
/// in-flight promise, and the host-level job already represents that single
/// operation to callers.
pub async fn install_runtime(user_data: PathBuf, platform: &str) -> HifiInstallResult {
    if installing_now() {
        return HifiInstallResult { ok: false, error_code: Some("INSTALL_FAILED".into()), version: None, executable_path: None };
    }
    let manifest = embedded_manifest();
    let system_version = if platform == "macos" || platform == "darwin" {
        std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .filter(|version| !version.is_empty())
    } else {
        None
    };
    let target = resolve_install_target(&manifest, platform, std::env::consts::ARCH, system_version.as_deref());
    let Some(target) = target else {
        return HifiInstallResult { ok: false, error_code: Some("UNSUPPORTED_PLATFORM".into()), version: None, executable_path: None };
    };
    let cancel = Arc::new(AtomicBool::new(false));
    *current_cancel().lock().expect("install lock") = Some(cancel.clone());
    let result = run_install(target, &user_data, cancel, platform).await;
    *current_cancel().lock().expect("install lock") = None;
    result
}
