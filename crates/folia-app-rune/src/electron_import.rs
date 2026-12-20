//! Electron Folia profile cutover hook.
//!
//! Two entry points keep the importer crate itself pure and testable:
//! - [`first_launch`] runs once on a fresh Rust profile before the settings are loaded;
//! - [`run_cli_if_requested`] is the debug/CLI path `--import-electron-profile <dir>`.
//! - [`after_library_scan`] applies the marker's deferred local/offset/playlist matching after a
//!   completed library scan.
//!
//! Optional `--electron-root <folder-name>=<absolute-path>` arguments supply the absolute path
//! of an Electron File System Access root when the current Electron profile does not expose it.
//! Secrets pass only to the OS keyring; stdout/stderr print the report, which never contains values.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use folia_store::AppDirs;

pub const IMPORT_FLAG: &str = "--import-electron-profile";
pub const ROOT_FLAG: &str = "--electron-root";
pub const PROFILE_ENV: &str = "FOLIA_ELECTRON_PROFILE";

fn app_name() -> &'static str {
    if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }
}

/// Import the default Electron profile on a fresh Rust profile. Returns true when this call
/// completed an import and wrote the marker. Any failure is logged and leaves the app starting
/// with the normal defaults; it never blocks launch.
fn electron_dir_from_env() -> Option<PathBuf> {
    std::env::var_os(PROFILE_ENV)
        .map(PathBuf::from)
        .or_else(folia_importer::default_electron_profile_dir)
}

fn first_launch_in(
    electron_dir: Option<PathBuf>,
    config_dir: &Path,
    data_dir: &Path,
    sink: &dyn folia_importer::sessions::SessionSink,
) -> bool {
    let Some(electron_dir) = electron_dir.filter(|path| path.is_dir() && folia_importer::looks_like_electron_profile(path)) else {
        return false;
    };
    match folia_importer::import_first_launch_with_sink(&electron_dir, config_dir, data_dir, sink) {
        Ok(outcome) if outcome.marker_written => {
            tracing::info!(
                imported = outcome.report.imported_count(),
                skipped = outcome.report.skipped_count(),
                "Electron Folia profile imported on first launch"
            );
            true
        }
        Ok(outcome) => {
            tracing::debug!(
                marker = outcome.skipped_by_marker,
                existing_config = outcome.skipped_by_existing_config,
                "Electron Folia profile import not applied"
            );
            false
        }
        Err(error) => {
            tracing::warn!(%error, "Electron Folia profile import failed");
            false
        }
    }
}

/// Import the default Electron profile on a fresh Rust profile. Returns true when this call
/// completed an import and wrote the marker. Any failure is logged and leaves the app starting
/// with the normal defaults; it never blocks launch.
pub(crate) fn first_launch(config_dir: &Path, data_dir: &Path, keyring_service: &str) -> bool {
    let sink = folia_importer::sessions::KeyringSessionSink::new(keyring_service);
    first_launch_in(electron_dir_from_env(), config_dir, data_dir, &sink)
}

/// Apply deferred post-scan import work after a library scan thread finishes. The production
/// thread has the database path; the config directory is the matching app profile directory.
pub(crate) fn after_library_scan(db_path: &Path) -> bool {
    let Ok(dirs) = AppDirs::new(app_name()) else { return false };
    if !db_path.starts_with(&dirs.data) {
        return false;
    }
    let Some(data_dir) = db_path.parent() else { return false };
    after_library_scan_in(&dirs.config, data_dir)
}

/// Testable seam for [`after_library_scan`]: resolves pending import marker entries against the
/// library in `data_dir/library.db` and logs counts plus unresolved entry labels (never values or
/// secrets). The full unresolved list is available to a future UI through
/// `folia_importer::pending_import_summary`.
pub(crate) fn after_library_scan_in(config_dir: &Path, data_dir: &Path) -> bool {
    match folia_importer::apply_deferred_import(config_dir, data_dir) {
        Ok(outcome) if outcome.ran => {
            if outcome.remaining > 0 {
                let summary = folia_importer::pending_import_summary(config_dir);
                let labels: Vec<String> = summary
                    .entries
                    .iter()
                    .take(50)
                    .map(|entry| format!("{}:{}", entry.area, entry.key))
                    .collect();
                let labels = labels.join(", ");
                let truncated = summary.entries.len() > 50;
                tracing::info!(
                    resolved = outcome.resolved,
                    remaining = outcome.remaining,
                    expired = outcome.expired,
                    pending_entries = %labels,
                    pending_truncated = truncated,
                    "Electron import deferred post-scan matching made progress"
                );
            } else {
                tracing::info!(
                    resolved = outcome.resolved,
                    expired = outcome.expired,
                    "Electron import deferred post-scan matching complete"
                );
            }
            true
        }
        Ok(_) => false,
        Err(error) => {
            tracing::warn!(%error, "Electron import deferred post-scan matching failed");
            false
        }
    }
}

struct CliRequest {
    profile: PathBuf,
    root_folders: BTreeMap<String, PathBuf>,
}

fn parse_root(value: &OsString) -> Result<(String, PathBuf), String> {
    let text = value.to_string_lossy();
    let Some((name, path)) = text.split_once('=') else {
        return Err(format!("{ROOT_FLAG} expects <folder-name>=<absolute-path>"));
    };
    let name = name.trim();
    if name.is_empty() {
        return Err(format!("{ROOT_FLAG} folder name cannot be empty"));
    }
    let path = PathBuf::from(path.trim());
    if !path.is_absolute() {
        return Err(format!("{ROOT_FLAG} path must be absolute: {name}"));
    }
    Ok((name.to_owned(), path))
}

fn parse_cli(args: impl IntoIterator<Item = OsString>) -> Result<Option<CliRequest>, String> {
    let args: Vec<OsString> = args.into_iter().collect();
    let flag_eq = format!("{IMPORT_FLAG}=");
    let mut profile: Option<PathBuf> = None;
    let mut root_folders = BTreeMap::new();
    let mut index = 0usize;
    while index < args.len() {
        let text = args[index].to_string_lossy();
        if text == IMPORT_FLAG || text.starts_with(&flag_eq) {
            if text == IMPORT_FLAG {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err(format!("{IMPORT_FLAG} requires a profile directory"));
                };
                profile = Some(PathBuf::from(value));
            } else {
                let value = &text[flag_eq.len()..];
                if value.is_empty() {
                    return Err(format!("{IMPORT_FLAG} requires a profile directory"));
                }
                profile = Some(PathBuf::from(value));
            }
        } else if text == ROOT_FLAG {
            index += 1;
            let Some(value) = args.get(index) else {
                return Err(format!("{ROOT_FLAG} requires <folder-name>=<absolute-path>"));
            };
            let (name, path) = parse_root(value)?;
            root_folders.insert(name, path);
        } else if let Some(value) = text.strip_prefix(&format!("{ROOT_FLAG}=")) {
            let (name, path) = parse_root(&OsString::from(value))?;
            root_folders.insert(name, path);
        }
        index += 1;
    }
    Ok(profile.map(|profile| CliRequest { profile, root_folders }))
}

/// Returns `None` for a normal launch; `Some(Ok(()))` after a CLI import; `Some(Err(message))`
/// when the requested CLI import cannot run.
pub fn run_cli_if_requested() -> Option<Result<(), String>> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let has_flag = args.iter().any(|arg| {
        let text = arg.to_string_lossy();
        text == IMPORT_FLAG || text.starts_with(&format!("{IMPORT_FLAG}="))
    });
    if !has_flag {
        return None;
    }
    Some(run_cli(args))
}

fn run_cli(args: Vec<OsString>) -> Result<(), String> {
    let request = parse_cli(args)?.ok_or_else(|| format!("{IMPORT_FLAG} requires a profile directory"))?;
    let dirs = AppDirs::new(app_name()).map_err(|error| format!("cannot locate the Rust profile directories: {error}"))?;
    let outcome = folia_importer::import_cli(&request.profile, &dirs.config, &dirs.data, request.root_folders, app_name())
        .map_err(|error| error.to_string())?;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{}", outcome.report.to_text());
    if outcome.marker_written {
        let _ = writeln!(out, "Import marker written.");
    } else if outcome.skipped_by_marker {
        let _ = writeln!(out, "Already imported: the once-only marker is present.");
    } else if outcome.skipped_by_existing_config {
        let _ = writeln!(out, "Rust config already exists; use a fresh profile or remove it to import.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_nanos()).unwrap_or(0);
        std::env::temp_dir().join(format!("folia-electron-import-{tag}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn parses_cli_flag_and_root_mapping() {
        let args = vec![
            OsString::from(IMPORT_FLAG),
            OsString::from("C:/electron-profile"),
            OsString::from(ROOT_FLAG),
            OsString::from("Music=C:/Fixture/Music"),
        ];
        let request = parse_cli(args).unwrap().unwrap();
        assert_eq!(request.profile, PathBuf::from("C:/electron-profile"));
        assert_eq!(request.root_folders.get("Music"), Some(&PathBuf::from("C:/Fixture/Music")));
    }

    #[test]
    fn ignores_normal_launch_arguments() {
        assert!(parse_cli(vec![OsString::from("--some-app-flag")]).unwrap().is_none());
    }

    #[test]
    fn rejects_relative_root_mapping() {
        let args = vec![
            OsString::from(IMPORT_FLAG),
            OsString::from("C:/electron-profile"),
            OsString::from(ROOT_FLAG),
            OsString::from("Music=relative/path"),
        ];
        assert!(parse_cli(args).is_err());
    }

    #[test]
    fn first_launch_in_imports_a_recognisable_profile_once_with_explicit_sink() {
        let root = temp_root("first-launch");
        let profile = root.join("profile");
        let config_dir = root.join("config");
        let data_dir = root.join("data");
        std::fs::create_dir_all(&profile).unwrap();
        let session = serde_json::json!({
            "SPOTIFY_SESSION_V1": "{\"tokens\":{\"access_token\":\"startup-test-access\",\"refresh_token\":\"startup-test-refresh\",\"expires_at\":1700000000000},\"user\":{\"id\":\"u1\",\"nickname\":\"Test\",\"avatar_url\":null,\"premium\":false}}"
        });
        std::fs::write(profile.join("config.json"), serde_json::to_string(&session).unwrap()).unwrap();
        let sink = folia_importer::sessions::MemorySessionSink::new();

        // Empty directories are not mistaken for an Electron profile.
        let empty = root.join("empty-profile");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(!first_launch_in(Some(empty), &config_dir, &data_dir, &sink));
        assert!(!config_dir.join(folia_importer::MARKER_FILE).exists());

        assert!(first_launch_in(Some(profile.clone()), &config_dir, &data_dir, &sink));
        assert!(config_dir.join(folia_importer::MARKER_FILE).exists());
        assert!(config_dir.join("general.toml").exists());
        assert!(sink.entries().contains_key("spotify"));
        let marker_text = std::fs::read_to_string(config_dir.join(folia_importer::MARKER_FILE)).unwrap();
        assert!(!marker_text.contains("startup-test-access"));
        assert!(!marker_text.contains("startup-test-refresh"));

        // The marker makes the next launch a no-op.
        assert!(!first_launch_in(Some(profile), &config_dir, &data_dir, &sink));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn after_library_scan_runs_deferred_marker_matching() {
        let root = temp_root("deferred");
        let config_dir = root.join("config");
        let data_dir = root.join("data");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        let db_path = data_dir.join("library.db");
        let mut library = folia_library::Library::open(&db_path).unwrap();
        let conn = library.conn_mut_for_tests();
        conn.execute(
            "INSERT INTO tracks (path, title, artist, album, duration, size, mtime) VALUES (?1, ?2, ?3, ?4, ?5, 1, 1)",
            ("/synthetic/song.wav", "Deferred Song", "Deferred Artist", "Deferred Album", 120.0_f64),
        )
        .unwrap();
        let track_id = conn.last_insert_rowid();
        drop(library);
        let marker = serde_json::json!({
            "version": 2,
            "completed_at_unix": 1,
            "imported": 1,
            "skipped": 0,
            "deferred_runs": 0,
            "deferred_resolved": 0,
            "pending": {
                "local_songs": [{
                    "electron_id": "uuid-one",
                    "title": "Deferred Song",
                    "artists": ["Deferred Artist"],
                    "album": "Deferred Album",
                    "duration_ms": 120000.0,
                    "relative_after_root": "song.wav",
                    "relative_path": "Root/song.wav"
                }],
                "lyric_offsets": [{"electron_key": "uuid-one", "seconds": 0.25}],
                "recent_plays": [],
                "scratchpad": [],
                "playlists": {"append": [], "create": []}
            }
        });
        std::fs::write(config_dir.join(folia_importer::MARKER_FILE), serde_json::to_string(&marker).unwrap()).unwrap();

        assert!(after_library_scan_in(&config_dir, &data_dir));
        let offsets: folia_store::LyricOffsets = folia_store::Store::at(&config_dir).load_or_default();
        assert_eq!(offsets.get(&format!("local:{track_id}")), Some(0.25));
        let marker_text = std::fs::read_to_string(config_dir.join(folia_importer::MARKER_FILE)).unwrap();
        let updated: serde_json::Value = serde_json::from_str(&marker_text).unwrap();
        assert!(updated.get("pending").is_none());
        assert_eq!(updated["deferred_runs"], 1);
        assert_eq!(updated["deferred_resolved"], 1);
        // A second pass has no pending work and is a no-op.
        assert!(!after_library_scan_in(&config_dir, &data_dir));
        let _ = std::fs::remove_dir_all(&root);
    }
}
