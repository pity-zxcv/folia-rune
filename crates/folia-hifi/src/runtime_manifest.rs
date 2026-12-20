//! Manifest-driven mpv runtime install planning.
//!
//! The JSON asset is copied verbatim from upstream `shared/mpvRuntimeManifest.json`;
//! the selection and archive-safety rules here mirror `electron/hifi/mpvRuntime.cjs`
//! and `mpvRuntimeInstaller.cjs` so detection and installation consume one truth.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::runtime::compare_mpv_versions;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RuntimeManifest {
    pub schema: u32,
    #[serde(default)]
    pub mirrors: Vec<String>,
    pub recommended: String,
    #[serde(default)]
    pub versions: Vec<RuntimeManifestVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RuntimeManifestVersion {
    pub version: String,
    #[serde(default)]
    pub release_page: Option<String>,
    #[serde(rename = "releasePage", default)]
    pub release_page_upstream: Option<String>,
    #[serde(default)]
    pub builds: BTreeMap<String, RuntimeBuild>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RuntimeBuild {
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
    pub archive: String,
    #[serde(default)]
    pub tarball: Option<String>,
    pub executable: String,
    #[serde(rename = "minOsVersion", default)]
    pub min_os_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeInstallTarget {
    pub version: String,
    pub build: RuntimeBuild,
}

pub fn embedded_manifest() -> RuntimeManifest {
    serde_json::from_str(include_str!("mpv_runtime_manifest.json")).expect("embedded mpv runtime manifest is valid")
}

pub fn runtime_root_for(user_data: &Path) -> PathBuf {
    user_data.join("hifi-runtime").join("mpv")
}

pub fn executable_path_for(version_dir: &Path, build: &RuntimeBuild) -> PathBuf {
    build.executable.split('/').fold(version_dir.to_path_buf(), |path, segment| path.join(segment))
}

/// Upstream `meetsMinimumVersion`: dotted numeric versions compare by segment;
/// missing or unparsable versions never block a build.
pub fn meets_minimum_version(actual: Option<&str>, minimum: Option<&str>) -> bool {
    let Some(minimum) = minimum.filter(|minimum| !minimum.is_empty()) else { return true };
    let Some(actual) = actual else { return true };
    let actual = actual.trim();
    if actual.is_empty() || !actual.split('.').all(|part| part.chars().all(|ch| ch.is_ascii_digit()) && !part.is_empty()) {
        return true;
    }
    let have: Vec<u64> = actual.split('.').filter_map(|part| part.parse().ok()).collect();
    let want: Vec<u64> = minimum.split('.').filter_map(|part| part.parse().ok()).collect();
    for index in 0..have.len().max(want.len()) {
        let left = have.get(index).copied().unwrap_or(0);
        let right = want.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    true
}

fn build_key(platform: &str, arch: &str) -> String {
    let platform = match platform {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    };
    let arch = match arch {
        "x86_64" => "x64",
        other => other,
    };
    format!("{platform}-{arch}")
}

fn usable_build(build: &RuntimeBuild) -> bool {
    build.url.starts_with("https://")
        && build.bytes > 0
        && build.sha256.len() == 64
        && build.sha256.chars().all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
        && !build.archive.is_empty()
        && !build.executable.is_empty()
}

/// Upstream `resolveInstallTarget`: prefer the recommended version's build for
/// this platform/architecture, falling back to the newest installable version
/// not newer than recommended when the host OS minimum rules the first out.
pub fn resolve_install_target(
    manifest: &RuntimeManifest,
    platform: &str,
    arch: &str,
    system_version: Option<&str>,
) -> Option<RuntimeInstallTarget> {
    let key = build_key(platform, arch);
    let mut candidates: Vec<&RuntimeManifestVersion> = manifest
        .versions
        .iter()
        .filter(|entry| compare_mpv_versions(&entry.version, &manifest.recommended) != std::cmp::Ordering::Greater)
        .collect();
    candidates.sort_by(|a, b| compare_mpv_versions(&b.version, &a.version));
    for entry in candidates {
        if let Some(build) = entry.builds.get(&key)
            && usable_build(build)
            && meets_minimum_version(system_version, build.min_os_version.as_deref())
        {
            return Some(RuntimeInstallTarget { version: entry.version.clone(), build: build.clone() });
        }
    }
    None
}

/// Original URL first, then each valid `{url}` HTTPS mirror template, deduped.
pub fn download_sources_for(manifest: &RuntimeManifest, build: &RuntimeBuild) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for url in std::iter::once(build.url.clone()).chain(
        manifest
            .mirrors
            .iter()
            .filter(|template| template.starts_with("https://") && template.contains("{url}"))
            .map(|template| template.replace("{url}", &build.url)),
    ) {
        if seen.insert(url.clone()) {
            out.push(url);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveEntry {
    /// Upstream's `null`: a directory entry, skipped because directories are
    /// created with their files.
    Directory,
    /// Upstream's `undefined`: unsafe or empty archive path; the whole archive
    /// is rejected by the installer.
    Unsafe,
    File(Vec<String>),
}

pub fn safe_entry_segments(name: &str) -> ArchiveEntry {
    if name.starts_with('/') {
        return ArchiveEntry::Unsafe;
    }
    let segments: Vec<&str> = name.split('/').filter(|segment| !segment.is_empty() && *segment != ".").collect();
    if segments.iter().any(|segment| *segment == ".." || segment.contains('\\') || segment.contains(':')) {
        return ArchiveEntry::Unsafe;
    }
    if name.ends_with('/') || segments.is_empty() {
        ArchiveEntry::Directory
    } else {
        ArchiveEntry::File(segments.into_iter().map(str::to_owned).collect())
    }
}

pub fn asset_name_of(url: &str) -> String {
    let name = url::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.path_segments()?.next_back().map(str::to_owned))
        .and_then(|encoded| urlencoding_decode(&encoded).ok())
        .unwrap_or_default();
    if !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')) {
        name
    } else {
        "mpv-runtime.zip".to_owned()
    }
}

fn urlencoding_decode(input: &str) -> Result<String, ()> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(());
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).map_err(|_| ())?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| ())?);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b'+');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledRuntimeVersion {
    pub version: String,
    pub executable_path: PathBuf,
}

/// Manifest-listed versions whose executable exists, newest first. File
/// existence is only discovery evidence here; detection probes `--version` as
/// upstream does.
pub fn list_installed_versions(manifest: &RuntimeManifest, platform: &str, arch: &str, root: &Path) -> Vec<InstalledRuntimeVersion> {
    let key = build_key(platform, arch);
    let mut present: Vec<InstalledRuntimeVersion> = manifest
        .versions
        .iter()
        .filter_map(|entry| {
            let build = entry.builds.get(&key)?;
            let executable_path = executable_path_for(&root.join(&entry.version), build);
            executable_path.is_file().then(|| InstalledRuntimeVersion { version: entry.version.clone(), executable_path })
        })
        .collect();
    present.sort_by(|a, b| compare_mpv_versions(&b.version, &a.version));
    present
}
