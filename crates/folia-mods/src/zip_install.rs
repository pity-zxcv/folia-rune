// Installing a mod zip into the user mods folder: bounded inflation, path sanitising, staged verification and rollback.

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use zip::ZipArchive;

use crate::builtin_sources::builtin_source_row;
use crate::digest::compute_signed_digest;
use crate::manifest::{Manifest, validate_manifest};
use crate::signature::{SignatureStatus, TrustedKey, verify_signature};

pub const INSTALL_MAX_ARCHIVE_BYTES: u64 = 96 * 1024 * 1024;
pub const INSTALL_MAX_ENTRIES: usize = 2000;
pub const INSTALL_MAX_TOTAL_BYTES: u64 = 96 * 1024 * 1024;
pub const INSTALL_MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const STAGING_DIRECTORY: &str = ".staging";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketExpectation {
    pub id: String,
    pub version: Option<String>,
    pub digest: Option<String>,
    pub beta: bool,
    /// Awesome-Folia GitHub release: only id/version are held to the catalog;
    /// the package itself may be unsigned, subject to the reserved-id and
    /// signed-copy protections below.
    pub unsigned: bool,
}

impl MarketExpectation {
    pub fn signed(id: &str, version: Option<&str>, digest: &str, beta: bool) -> Self {
        Self {
            id: id.to_owned(),
            version: version.map(str::to_owned),
            digest: Some(digest.to_owned()),
            beta,
            unsigned: false,
        }
    }

    pub fn unsigned_release(id: &str, version: Option<&str>) -> Self {
        Self { id: id.to_owned(), version: version.map(str::to_owned), digest: None, beta: false, unsigned: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallSuccess {
    pub id: String,
    pub target: PathBuf,
}

pub struct ZipInstallOptions<'a> {
    pub user_mods_dir: &'a Path,
    pub mod_system_enabled: bool,
    pub community_enabled: bool,
    pub keys: &'a [TrustedKey],
    pub revoked_digests: &'a [String],
    pub expect: Option<&'a MarketExpectation>,
}

struct ZipEntry {
    segments: Vec<String>,
    bytes: Vec<u8>,
}

fn signature_of_installed(target: &Path, keys: &[TrustedKey], revoked_digests: &[String]) -> Option<SignatureStatus> {
    let text = fs::read_to_string(target.join("mod.json")).ok()?;
    let validation = validate_manifest(&text);
    let manifest = validation.manifest.as_ref()?;
    Some(verify_signature(target, manifest, keys, revoked_digests).status)
}

/// Installs one zip. The error strings intentionally keep the original machine-readable `install-*` / `market-*` codes.
pub fn install_mod_from_zip(zip_path: &Path, options: &ZipInstallOptions<'_>) -> Result<InstallSuccess, String> {
    if !options.mod_system_enabled {
        return Err("mod-system-disabled".to_owned());
    }
    if zip_path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("zip"))
    {
        return Err("install-not-zip".to_owned());
    }
    let entries = read_zip_entries(zip_path)?;
    let (root_depth, manifest_index) = resolve_archive_root(&entries)?;
    let manifest_text =
        String::from_utf8(entries[manifest_index].bytes.clone()).map_err(|_| "install-invalid-manifest".to_owned())?;
    let validation = validate_manifest(&manifest_text);
    let Some(manifest) = validation.manifest else {
        return Err(format!("install-invalid-manifest:{}", validation.errors.join("; ")));
    };

    let mod_id = manifest.id.clone();
    let target = options.user_mods_dir.join(&mod_id);
    let staging_root = options.user_mods_dir.join(STAGING_DIRECTORY);
    let suffix = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_nanos()).unwrap_or(0);
    let staging_dir = staging_root.join(format!("{mod_id}-{}-{suffix}", std::process::id()));
    let backup_dir = staging_root.join(format!("{mod_id}-backup-{}-{suffix}", std::process::id()));
    let mut backup_taken = false;

    let result =
        install_staged(&entries, root_depth, &manifest, &staging_dir, &target, &backup_dir, &mut backup_taken, options);
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging_dir);
        if backup_taken {
            let _ = fs::remove_dir_all(&target);
            let _ = fs::rename(&backup_dir, &target);
        }
        let _ = fs::remove_dir_all(&backup_dir);
    }
    result?;
    Ok(InstallSuccess { id: mod_id, target })
}

#[expect(clippy::too_many_arguments)]
fn install_staged(
    entries: &[ZipEntry],
    root_depth: usize,
    manifest: &Manifest,
    staging_dir: &Path,
    target: &Path,
    backup_dir: &Path,
    backup_taken: &mut bool,
    options: &ZipInstallOptions<'_>,
) -> Result<(), String> {
    fs::create_dir_all(staging_dir).map_err(|_| "install-write-failed".to_owned())?;
    for entry in entries {
        if entry.segments.len() <= root_depth {
            continue;
        }
        let relative = entry.segments[root_depth..].iter().collect::<PathBuf>();
        let destination = staging_dir.join(relative);
        if !destination.starts_with(staging_dir) {
            return Err("install-unsafe-path".to_owned());
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| "install-write-failed".to_owned())?;
        }
        fs::write(&destination, &entry.bytes).map_err(|_| "install-write-failed".to_owned())?;
    }

    if manifest.main.as_ref().is_some_and(|main| !staging_dir.join(main).is_file()) {
        return Err("install-main-missing".to_owned());
    }
    if manifest.client.as_ref().is_some_and(|client| !staging_dir.join(client).is_file()) {
        return Err("install-client-missing".to_owned());
    }
    let signature = verify_signature(staging_dir, manifest, options.keys, options.revoked_digests);
    if !options.community_enabled && !(signature.status == SignatureStatus::Verified && manifest.is_source_mod()) {
        return Err("install-community-off".to_owned());
    }
    if let Some(expect) = options.expect {
        if manifest.id != expect.id {
            return Err("market-id-mismatch".to_owned());
        }
        if expect.version.as_deref().is_some_and(|version| version != manifest.version) {
            return Err("market-version-mismatch".to_owned());
        }
        if expect.unsigned {
            if builtin_source_row(&manifest.id).is_some() {
                return Err("market-release-reserved".to_owned());
            }
            let installed_signature = signature_of_installed(target, options.keys, options.revoked_digests);
            if matches!(installed_signature, Some(SignatureStatus::Verified | SignatureStatus::Beta)) {
                return Err("market-release-replaces-signed".to_owned());
            }
        } else {
            let wanted = if expect.beta { SignatureStatus::Beta } else { SignatureStatus::Verified };
            if signature.status != wanted {
                return Err(match signature.status {
                    SignatureStatus::Invalid => {
                        format!("market-signature-invalid:{}", signature.reason.unwrap_or("invalid"))
                    }
                    status => format!("market-signature:{status:?}").to_ascii_lowercase(),
                });
            }
            if compute_signed_digest(staging_dir).map_err(|_| "install-corrupt-zip".to_owned())?
                != expect.digest.as_deref().unwrap_or_default()
            {
                return Err("market-digest-mismatch".to_owned());
            }
        }
    }

    if target.exists() {
        fs::rename(target, backup_dir).map_err(|_| "install-write-failed".to_owned())?;
        *backup_taken = true;
    }
    if let Err(error) = fs::rename(staging_dir, target) {
        if *backup_taken {
            let _ = fs::rename(backup_dir, target);
            *backup_taken = false;
        }
        return Err(format!("install-write-failed:{error}"));
    }
    if *backup_taken {
        let _ = fs::remove_dir_all(backup_dir);
        *backup_taken = false;
    }
    Ok(())
}

fn read_zip_entries(zip_path: &Path) -> Result<Vec<ZipEntry>, String> {
    let bytes = fs::read(zip_path).map_err(|_| "install-corrupt-zip".to_owned())?;
    if bytes.len() as u64 > INSTALL_MAX_ARCHIVE_BYTES {
        return Err("install-too-large".to_owned());
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| "install-corrupt-zip".to_owned())?;
    if archive.len() > INSTALL_MAX_ENTRIES {
        return Err("install-too-many-files".to_owned());
    }
    let mut entries = Vec::new();
    let mut total = 0_u64;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|_| "install-corrupt-zip".to_owned())?;
        if file.is_dir() {
            continue;
        }
        if file.size() > INSTALL_MAX_FILE_BYTES || total.saturating_add(file.size()) > INSTALL_MAX_TOTAL_BYTES {
            return Err("install-too-large".to_owned());
        }
        let segments = sanitize_entry_path(file.name())?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|_| "install-corrupt-zip".to_owned())?;
        if bytes.len() as u64 != file.size() {
            return Err("install-corrupt-zip".to_owned());
        }
        total = total.saturating_add(bytes.len() as u64);
        if total > INSTALL_MAX_TOTAL_BYTES {
            return Err("install-too-large".to_owned());
        }
        entries.push(ZipEntry { segments, bytes });
    }
    if entries.is_empty() {
        return Err("install-empty-zip".to_owned());
    }
    Ok(entries)
}

fn sanitize_entry_path(name: &str) -> Result<Vec<String>, String> {
    let segments: Vec<String> =
        name.split('/').filter(|segment| !segment.is_empty() && *segment != ".").map(str::to_owned).collect();
    if segments.is_empty()
        || segments.iter().any(|segment| segment == ".." || segment.contains('\\') || segment.contains(':'))
        || Path::new(&segments.join("/")).is_absolute()
    {
        return Err("install-unsafe-path".to_owned());
    }
    Ok(segments)
}

fn resolve_archive_root(entries: &[ZipEntry]) -> Result<(usize, usize), String> {
    let manifests: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.segments.last().is_some_and(|segment| segment == "mod.json"))
        .map(|(index, _)| index)
        .collect();
    let mut root_depth = 0;
    if !manifests.iter().any(|index| entries[*index].segments.len() == 1) {
        let roots: std::collections::BTreeSet<&str> =
            manifests.iter().filter_map(|index| entries[*index].segments.first()).map(String::as_str).collect();
        if roots.len() != 1 {
            return Err("install-no-manifest".to_owned());
        }
        root_depth = 1;
    }
    manifests
        .iter()
        .copied()
        .find(|index| entries[*index].segments.len() == root_depth + 1)
        .map(|index| (root_depth, index))
        .ok_or_else(|| "install-no-manifest".to_owned())
}

pub fn prune_staging_directory(user_mods_dir: &Path) {
    let _ = fs::remove_dir_all(user_mods_dir.join(STAGING_DIRECTORY));
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    use walkdir::WalkDir;
    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::signature::builtin_trusted_keys;

    type TestResult = Result<(), Box<dyn Error>>;

    fn temp_dir(name: &str) -> Result<PathBuf, Box<dyn Error>> {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let dir = std::env::temp_dir().join(format!("folia-mods-zip-{name}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn write_zip(path: &Path, entries: &[(&str, &str)]) -> Result<(), Box<dyn Error>> {
        let file = fs::File::create(path)?;
        let mut writer = zip::ZipWriter::new(file);
        for (name, text) in entries {
            writer.start_file(*name, SimpleFileOptions::default())?;
            writer.write_all(text.as_bytes())?;
        }
        writer.finish()?;
        Ok(())
    }

    fn options<'a>(root: &'a Path, community: bool) -> ZipInstallOptions<'a> {
        ZipInstallOptions {
            user_mods_dir: root,
            mod_system_enabled: true,
            community_enabled: community,
            keys: builtin_trusted_keys(),
            revoked_digests: &[],
            expect: None,
        }
    }

    #[test]
    fn installs_a_valid_wrapped_zip_and_replaces_an_old_copy() -> TestResult {
        let root = temp_dir("install")?;
        let zip_path = root.join("mod.zip");
        write_zip(
            &zip_path,
            &[
                (
                    "wrapped/mod.json",
                    r#"{"folium":1,"id":"zip-mod","name":"zip-mod","version":"1.0.0","client":"client.mjs"}"#,
                ),
                ("wrapped/client.mjs", "export {};\n"),
            ],
        )?;
        let user_mods = root.join("user-mods");
        let installed = install_mod_from_zip(&zip_path, &options(&user_mods, true))
            .map_err(|error| format!("install failed: {error}"))?;
        assert_eq!(installed.id, "zip-mod");
        assert!(user_mods.join("zip-mod/client.mjs").is_file());

        write_zip(
            &zip_path,
            &[
                (
                    "wrapped/mod.json",
                    r#"{"folium":1,"id":"zip-mod","name":"zip-mod","version":"1.0.1","client":"client.mjs"}"#,
                ),
                ("wrapped/client.mjs", "export const version = 2;\n"),
            ],
        )?;
        install_mod_from_zip(&zip_path, &options(&user_mods, true))
            .map_err(|error| format!("replace failed: {error}"))?;
        assert_eq!(fs::read_to_string(user_mods.join("zip-mod/client.mjs"))?, "export const version = 2;\n");
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn rejects_missing_entries_bad_paths_and_unsigned_mods_when_community_is_off() -> TestResult {
        let root = temp_dir("reject")?;
        let zip_path = root.join("mod.zip");
        let user_mods = root.join("user-mods");
        write_zip(
            &zip_path,
            &[("mod.json", r#"{"folium":1,"id":"zip-mod","name":"zip-mod","version":"1.0.0","client":"client.mjs"}"#)],
        )?;
        assert_eq!(
            install_mod_from_zip(&zip_path, &options(&user_mods, true)).err().as_deref(),
            Some("install-client-missing")
        );
        write_zip(
            &zip_path,
            &[
                ("mod.json", r#"{"folium":1,"id":"zip-mod","name":"zip-mod","version":"1.0.0","client":"client.mjs"}"#),
                ("client.mjs", "export {};"),
                ("../evil", "x"),
            ],
        )?;
        assert_eq!(
            install_mod_from_zip(&zip_path, &options(&user_mods, true)).err().as_deref(),
            Some("install-unsafe-path")
        );
        write_zip(
            &zip_path,
            &[
                ("mod.json", r#"{"folium":1,"id":"zip-mod","name":"zip-mod","version":"1.0.0","client":"client.mjs"}"#),
                ("client.mjs", "export {};"),
            ],
        )?;
        assert_eq!(
            install_mod_from_zip(&zip_path, &options(&user_mods, false)).err().as_deref(),
            Some("install-community-off")
        );
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    fn copy_signed_fixture(name: &str, target: &Path) -> Result<(), Box<dyn Error>> {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name);
        for entry in WalkDir::new(&source) {
            let entry = entry?;
            let relative = entry.path().strip_prefix(&source)?;
            let destination = target.join(relative);
            if entry.file_type().is_dir() {
                fs::create_dir_all(destination)?;
            } else if entry.file_type().is_file() {
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(entry.path(), destination)?;
            }
        }
        Ok(())
    }

    #[test]
    fn unsigned_market_releases_keep_the_upstream_reservations() -> TestResult {
        let root = temp_dir("unsigned-release")?;
        let zip_path = root.join("mod.zip");
        let user_mods = root.join("user-mods");
        write_zip(
            &zip_path,
            &[
                (
                    "mod.json",
                    r#"{"folium":1,"id":"community-release","name":"community-release","version":"1.2.0","client":"client.mjs"}"#,
                ),
                ("client.mjs", "export {};"),
            ],
        )?;
        let mut install_options = options(&user_mods, true);
        let expectation = MarketExpectation::unsigned_release("community-release", Some("1.2.0"));
        install_options.expect = Some(&expectation);
        install_mod_from_zip(&zip_path, &install_options).map_err(|error| format!("unsigned install failed: {error}"))?;
        assert!(user_mods.join("community-release/client.mjs").is_file());

        write_zip(
            &zip_path,
            &[
                (
                    "mod.json",
                    r#"{"folium":1,"id":"netease","name":"netease","version":"1.2.0","client":"client.mjs"}"#,
                ),
                ("client.mjs", "export {};"),
            ],
        )?;
        let reserved_expectation = MarketExpectation::unsigned_release("netease", Some("1.2.0"));
        install_options.expect = Some(&reserved_expectation);
        assert_eq!(
            install_mod_from_zip(&zip_path, &install_options).err().as_deref(),
            Some("market-release-reserved")
        );

        let signed_mod_id = "more-progress-buttons";
        let signed_target = user_mods.join(signed_mod_id);
        copy_signed_fixture(signed_mod_id, &signed_target)?;
        write_zip(
            &zip_path,
            &[
                (
                    "mod.json",
                    r#"{"folium":1,"id":"more-progress-buttons","name":"more-progress-buttons","version":"1.0.1","client":"client.mjs"}"#,
                ),
                ("client.mjs", "export {};"),
            ],
        )?;
        let replacement_expectation = MarketExpectation::unsigned_release(signed_mod_id, Some("1.0.1"));
        install_options.expect = Some(&replacement_expectation);
        assert_eq!(
            install_mod_from_zip(&zip_path, &install_options).err().as_deref(),
            Some("market-release-replaces-signed")
        );
        assert!(signed_target.join("folium.sig.json").is_file());
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
}
