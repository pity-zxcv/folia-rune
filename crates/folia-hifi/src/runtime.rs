// mpv executable discovery and version parsing, mirroring the upstream runtime detector without downloading runtimes yet.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeSource {
    Manual,
    Downloaded,
    Environment,
    Path,
    System,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeDownloadInfo {
    pub supported: bool,
    pub version: Option<String>,
    pub installed_version: Option<String>,
    pub update_available: bool,
    pub installing: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub available: bool,
    pub supported: bool,
    pub dop_capable: bool,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub raw_version_line: Option<String>,
    pub source: Option<RuntimeSource>,
    pub error_code: Option<String>,
    pub manual_path_rejected: bool,
    pub download: RuntimeDownloadInfo,
}

/// Parses the first non-empty `mpv --version` line.
pub fn parse_mpv_version(stdout: &str) -> Option<(String, String)> {
    let raw = stdout.trim_start_matches('\u{feff}').lines().map(str::trim).find(|line| !line.is_empty())?;
    let rest = raw.strip_prefix("mpv ")?;
    let rest = rest.strip_prefix('v').unwrap_or(rest);
    let version: String = rest.chars().take_while(|character| !character.is_whitespace()).collect();
    if version.is_empty() { None } else { Some((version, raw.to_owned())) }
}

fn version_key(version: &str) -> Option<(u64, u64, u64, u64)> {
    let version = version.trim().trim_start_matches('v');
    let mut split = version.split(['-', '+']);
    let core = split.next()?;
    let mut numbers = core.split('.');
    let major = numbers.next()?.parse().ok()?;
    let minor = numbers.next()?.parse().ok()?;
    let patch = numbers.next()?.parse().ok()?;
    let suffix = split.next().unwrap_or("");
    let commits = suffix
        .split('-')
        .next()
        .and_then(|part| part.parse::<u64>().ok())
        .filter(|_| suffix.contains("-g"))
        .unwrap_or(0);
    Some((major, minor, patch, commits))
}

pub fn compare_mpv_versions(left: &str, right: &str) -> std::cmp::Ordering {
    match (version_key(left), version_key(right)) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

pub fn is_supported_mpv_version(version: &str) -> bool {
    version_key(version).is_some()
        && compare_mpv_versions(version, crate::args::MIN_MPV_VERSION) != std::cmp::Ordering::Less
}

pub fn is_dop_capable(platform: &str, version: &str) -> bool {
    (platform == "windows" || platform == "win32")
        && version_key(version).is_some()
        && compare_mpv_versions(version, crate::args::DOP_AFTER_VERSION) == std::cmp::Ordering::Greater
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeProbe {
    pub path: PathBuf,
    pub source: RuntimeSource,
    pub version: String,
    pub raw_version_line: String,
}

fn executable_file(candidate: &Path, platform: &str) -> bool {
    if !candidate.is_file() {
        return false;
    }
    if platform == "windows" || platform == "win32" {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        candidate.metadata().is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn probe_version(candidate: &Path) -> Option<(String, String)> {
    let output = Command::new(candidate).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_mpv_version(&String::from_utf8_lossy(&output.stdout))
}

fn probe(candidate: &Path, source: RuntimeSource) -> Option<RuntimeProbe> {
    let platform = std::env::consts::OS;
    if !executable_file(candidate, platform) {
        return None;
    }
    let probed = probe_version(candidate).or_else(|| {
        // Windows' official mpv.exe is a GUI-subsystem binary whose stdout can
        // be empty on a pipe; upstream then asks the adjacent mpv.com wrapper.
        if (platform != "windows" && platform != "win32")
            || candidate.file_name().and_then(|name| name.to_str()).is_none_or(|name| !name.eq_ignore_ascii_case("mpv.exe"))
        {
            return None;
        }
        let wrapper = candidate.with_file_name("mpv.com");
        executable_file(&wrapper, platform).then(|| probe_version(&wrapper)).flatten()
    })?;
    let (version, raw) = probed;
    Some(RuntimeProbe { path: candidate.to_path_buf(), source, version, raw_version_line: raw })
}

/// The upstream detector's choice once candidate probes are known: manual
/// first, then downloaded/env/PATH/common automatic entries, skipping every
/// too-old mpv while a supported one exists. A rejected manual path keeps its
/// error code even when a fallback is found — upstream's status surface says
/// both things at once.
pub fn select_runtime_status(
    manual_given: bool,
    manual_probe: Option<RuntimeProbe>,
    automatic_probes: Vec<RuntimeProbe>,
    platform: &str,
) -> RuntimeStatus {
    let mut manual_path_rejected = false;
    let mut manual_too_old = false;
    let mut found = None;
    let mut too_old = None;

    if manual_given {
        if let Some(probed) = manual_probe {
            if is_supported_mpv_version(&probed.version) {
                found = Some(probed);
            } else {
                manual_path_rejected = true;
                manual_too_old = true;
                too_old = Some(probed);
            }
        } else {
            manual_path_rejected = true;
        }
    }

    if found.is_none() {
        for probed in automatic_probes {
            if is_supported_mpv_version(&probed.version) {
                found = Some(probed);
                break;
            }
            if too_old.is_none() {
                too_old = Some(probed);
            }
        }
    }

    let reported = found.clone().or(too_old);
    let error_code = if found.is_none() {
        Some(if reported.is_some() { "MPV_TOO_OLD" } else { "MPV_NOT_FOUND" }.to_owned())
    } else if manual_path_rejected {
        Some(if manual_too_old { "MPV_TOO_OLD" } else { "MPV_NOT_FOUND" }.to_owned())
    } else {
        None
    };
    RuntimeStatus {
        available: found.is_some(),
        supported: found.is_some(),
        dop_capable: found.as_ref().is_some_and(|probe| is_dop_capable(platform, &probe.version)),
        path: reported.as_ref().map(|probe| probe.path.clone()),
        version: reported.as_ref().map(|probe| probe.version.clone()),
        raw_version_line: reported.as_ref().map(|probe| probe.raw_version_line.clone()),
        source: reported.as_ref().map(|probe| probe.source),
        error_code,
        manual_path_rejected,
        download: RuntimeDownloadInfo::default(),
    }
}

fn env_value(name: &str, platform: &str) -> Option<String> {
    if let Ok(value) = env::var(name) {
        return Some(value);
    }
    if platform == "windows" || platform == "win32" {
        env::vars().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value)
    } else {
        None
    }
}

fn path_candidates(binary: &str, platform: &str) -> Vec<PathBuf> {
    let Some(paths) = env_value("PATH", platform) else { return Vec::new() };
    let separator = if platform == "windows" || platform == "win32" { ';' } else { ':' };
    paths
        .split(separator)
        .map(|entry| entry.trim().trim_matches('"'))
        .filter(|entry| !entry.is_empty() && Path::new(entry).is_absolute())
        .map(|entry| Path::new(entry).join(binary))
        .collect()
}

fn system_candidates(platform: &str) -> Vec<PathBuf> {
    let home = env_value("HOME", platform).or_else(|| env_value("USERPROFILE", platform)).map(PathBuf::from);
    if platform == "windows" || platform == "win32" {
        let scoop = env_value("SCOOP", platform).map(PathBuf::from).or_else(|| home.as_ref().map(|home| home.join("scoop")));
        let mut out = Vec::new();
        if let Some(scoop) = scoop {
            out.push(scoop.join("shims").join("mpv.exe"));
            out.push(scoop.join("apps").join("mpv").join("current").join("mpv.exe"));
        }
        out.push(Path::new(&env_value("ProgramData", platform).unwrap_or_else(|| r"C:\ProgramData".to_owned())).join("chocolatey").join("bin").join("mpv.exe"));
        out.push(Path::new(&env_value("ProgramFiles", platform).unwrap_or_else(|| r"C:\Program Files".to_owned())).join("mpv").join("mpv.exe"));
        out
    } else if platform == "macos" || platform == "darwin" {
        let mut out = vec![
            PathBuf::from("/opt/homebrew/bin/mpv"),
            PathBuf::from("/usr/local/bin/mpv"),
            PathBuf::from("/Applications/mpv.app/Contents/MacOS/mpv"),
        ];
        if let Some(home) = home {
            out.push(home.join("Applications").join("mpv.app").join("Contents").join("MacOS").join("mpv"));
        }
        out
    } else {
        vec![PathBuf::from("/usr/bin/mpv"), PathBuf::from("/usr/local/bin/mpv"), PathBuf::from("/snap/bin/mpv")]
    }
}

fn runtime_user_data_root() -> &'static RwLock<Option<PathBuf>> {
    static ROOT: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();
    ROOT.get_or_init(|| RwLock::new(None))
}

/// The host process' Electron-userData equivalent. The rune host sets this at
/// startup; tests that do not set it simply see no downloaded runtime.
pub fn set_runtime_user_data_path(path: PathBuf) {
    *runtime_user_data_root().write().expect("runtime root lock") = Some(path);
}

fn downloaded_entries(platform: &str) -> Vec<crate::runtime_manifest::InstalledRuntimeVersion> {
    let Some(user_data) = runtime_user_data_root().read().expect("runtime root lock").clone() else { return Vec::new() };
    let manifest = crate::runtime_manifest::embedded_manifest();
    crate::runtime_manifest::list_installed_versions(
        &manifest,
        platform,
        std::env::consts::ARCH,
        &crate::runtime_manifest::runtime_root_for(&user_data),
    )
}

fn installing_now() -> bool {
    crate::runtime_install::installing_now()
}

fn macos_system_version(platform: &str) -> Option<String> {
    if platform != "macos" && platform != "darwin" {
        return None;
    }
    let output = Command::new("sw_vers").arg("-productVersion").output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned()).filter(|version| !version.is_empty())
}

/// Upstream `downloadInfo`: target support/version, newest downloaded copy
/// whose executable probes successfully, update availability and live install
/// state. Probe evidence is deliberately separate from file existence.
pub fn download_info(platform: &str, installed_version: Option<String>) -> RuntimeDownloadInfo {
    let manifest = crate::runtime_manifest::embedded_manifest();
    let target = crate::runtime_manifest::resolve_install_target(
        &manifest,
        platform,
        std::env::consts::ARCH,
        macos_system_version(platform).as_deref(),
    );
    RuntimeDownloadInfo {
        supported: target.is_some(),
        version: target.as_ref().map(|target| target.version.clone()),
        update_available: target.as_ref().is_some_and(|target| {
            installed_version.as_deref().is_some_and(|installed| compare_mpv_versions(&target.version, installed) == std::cmp::Ordering::Greater)
        }),
        installed_version,
        installing: installing_now(),
    }
}

/// Detects manual, downloaded, environment, PATH and common system installations
/// in upstream priority order. `downloaded_candidates` is empty until the
/// runtime installer writes its manifest-managed copies.
pub fn detect_mpv_with_downloaded(manual_path: Option<&Path>, platform: &str, downloaded_candidates: &[PathBuf]) -> RuntimeStatus {
    let manual_text = manual_path.map(|path| path.to_string_lossy().trim().to_owned()).unwrap_or_default();
    let manual_given = !manual_text.is_empty();
    let manual_path = (!manual_text.is_empty()).then_some(PathBuf::from(&manual_text));
    let manual_probe = manual_path
        .as_ref()
        .filter(|path| path.is_absolute())
        .and_then(|path| probe(path, RuntimeSource::Manual));
    let binary = if platform == "windows" || platform == "win32" { "mpv.exe" } else { "mpv" };
    let mut candidates: Vec<(PathBuf, RuntimeSource)> = downloaded_candidates
        .iter()
        .map(|path| (path.clone(), RuntimeSource::Downloaded))
        .collect();
    if let Some(path) = env_value("FOLIA_MPV_PATH", platform).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()).map(PathBuf::from)
        && path.is_absolute()
    {
        candidates.push((path, RuntimeSource::System));
    }
    candidates.extend(path_candidates(binary, platform).into_iter().map(|path| (path, RuntimeSource::System)));
    candidates.extend(system_candidates(platform).into_iter().map(|path| (path, RuntimeSource::System)));
    let automatic = candidates.into_iter().filter_map(|(path, source)| probe(&path, source)).collect();
    select_runtime_status(manual_given, manual_probe, automatic, platform)
}

/// Detects manual, environment, PATH and common system installations in upstream priority order.
pub fn detect_mpv(manual_path: Option<&Path>, platform: &str) -> RuntimeStatus {
    let installed = downloaded_entries(platform);
    let paths: Vec<PathBuf> = installed.iter().map(|entry| entry.executable_path.clone()).collect();
    let mut status = detect_mpv_with_downloaded(manual_path, platform, &paths);
    let installed_version = installed.iter().find(|entry| probe(&entry.executable_path, RuntimeSource::Downloaded).is_some()).map(|entry| entry.version.clone());
    status.download = download_info(platform, installed_version);
    status
}

/// Test hook: candidate order is explicit and no PATH or filesystem probing is implied.
pub fn detect_in_candidates(candidates: &[(PathBuf, RuntimeSource)], platform: &str) -> RuntimeStatus {
    let automatic = candidates.iter().filter_map(|(path, source)| probe(path, *source)).collect();
    select_runtime_status(false, None, automatic, platform)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release_and_git_versions() {
        assert_eq!(parse_mpv_version("mpv v0.41.0 Copyright\n").unwrap().0, "0.41.0");
        assert_eq!(parse_mpv_version("mpv 0.41.0-123-gabcdef0 Copyright\n").unwrap().0, "0.41.0-123-gabcdef0");
        assert!(parse_mpv_version("not mpv").is_none());
    }

    #[test]
    fn version_support_and_dop_follow_upstream_thresholds() {
        assert!(is_supported_mpv_version("0.39.0"));
        assert!(!is_supported_mpv_version("0.38.9"));
        assert!(is_dop_capable("windows", "0.41.1"));
        assert!(!is_dop_capable("windows", "0.41.0"));
        assert!(!is_dop_capable("linux", "0.42.0"));
    }
}
