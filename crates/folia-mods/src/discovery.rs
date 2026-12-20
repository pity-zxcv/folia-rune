// Mod discovery on disk. This reads manifests and metadata only; it never runs mod code.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::digest::{DigestError, compute_trust_digest};
use crate::manifest::{Manifest, validate_manifest};
use crate::signature::{TrustedKey, Verification, verify_signature};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModTier {
    Repo,
    User,
    Resources,
    Builtin,
    /// A confirmed user-folder copy running in the place of a built-in mod. Discovery never
    /// produces this tier; the load planner rewrites the copy it substitutes.
    Override,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanDirectory {
    pub path: PathBuf,
    pub tier: ModTier,
}

impl ScanDirectory {
    pub fn new(path: impl Into<PathBuf>, tier: ModTier) -> Self {
        Self { path: path.into(), tier }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    /// The map key: a valid mod id, the folder name for a broken mod, or `<folder>-duplicate-<id>`.
    pub key: String,
    /// The actual mod root after applying the zip-style single-child-folder rule.
    pub dir_path: PathBuf,
    pub manifest: Option<Manifest>,
    pub validation_errors: Vec<String>,
    pub warnings: Vec<String>,
    pub tier: ModTier,
}

impl Discovery {
    pub fn usable(&self) -> bool {
        self.manifest.is_some() && self.validation_errors.is_empty()
    }
}

/// The trust facts that sit above discovery: the approval digest and the official signature label.
/// Built-in mods are trusted by location in the original design and intentionally do not get one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModTrust {
    pub trust_digest: Result<String, DigestError>,
    pub signature: Verification,
}

/// Scans folders in the order given. A duplicate id never replaces the first copy; the later copy is
/// reported under its own duplicate key, matching the original loader's fail-visible behavior.
pub fn discover_mods(directories: &[ScanDirectory]) -> BTreeMap<String, Discovery> {
    let mut discovered = BTreeMap::new();
    let mut seen_ids = BTreeSet::new();
    for directory in directories {
        let entries = match fs::read_dir(&directory.path) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                continue;
            }
            let mod_directory = resolve_mod_root(&entry.path());
            let manifest_path = mod_directory.join("mod.json");
            let text = match fs::read_to_string(&manifest_path) {
                Ok(text) => text,
                Err(error) => {
                    discovered.entry(name.clone()).or_insert_with(|| Discovery {
                        key: name.clone(),
                        dir_path: mod_directory.clone(),
                        manifest: None,
                        validation_errors: vec![format!("cannot read mod.json: {error}")],
                        warnings: Vec::new(),
                        tier: directory.tier,
                    });
                    continue;
                }
            };
            let validation = validate_manifest(&text);
            let Some(manifest) = validation.manifest else {
                discovered.insert(
                    name.clone(),
                    Discovery {
                        key: name,
                        dir_path: mod_directory,
                        manifest: None,
                        validation_errors: validation.errors,
                        warnings: validation.warnings,
                        tier: directory.tier,
                    },
                );
                continue;
            };
            if seen_ids.contains(&manifest.id) {
                let key = format!("{name}-duplicate-{}", manifest.id);
                discovered.insert(
                    key.clone(),
                    Discovery {
                        key,
                        dir_path: mod_directory,
                        manifest: Some(manifest.clone()),
                        validation_errors: vec![format!("duplicate mod id \"{}\"", manifest.id)],
                        warnings: validation.warnings,
                        tier: directory.tier,
                    },
                );
                continue;
            }
            seen_ids.insert(manifest.id.clone());
            let key = manifest.id.clone();
            discovered.insert(
                key.clone(),
                Discovery {
                    key,
                    dir_path: mod_directory,
                    manifest: Some(manifest),
                    validation_errors: Vec::new(),
                    warnings: validation.warnings,
                    tier: directory.tier,
                },
            );
        }
    }
    discovered
}

/// Same root rule as zip installation: `mod.json` in the entry itself, or in exactly one child directory.
pub fn resolve_mod_root(entry_directory: &Path) -> PathBuf {
    if entry_directory.join("mod.json").is_file() {
        return entry_directory.into();
    }
    let Ok(entries) = fs::read_dir(entry_directory) else { return entry_directory.into() };
    let candidates: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false))
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .filter(|path| path.join("mod.json").is_file())
        .collect();
    if candidates.len() == 1 {
        candidates.into_iter().next().unwrap_or_else(|| entry_directory.into())
    } else {
        entry_directory.into()
    }
}

/// Computes the two independent trust facts for a non-builtin valid discovery. The signature state is a
/// label only; callers must still bind enablement to `trust_digest` and user approval.
pub fn assess_discovery(discovery: &Discovery, keys: &[TrustedKey], revoked_digests: &[String]) -> Option<ModTrust> {
    if discovery.tier == ModTier::Builtin {
        return None;
    }
    let manifest = discovery.manifest.as_ref()?;
    if !discovery.validation_errors.is_empty() {
        return None;
    }
    let trust_digest = compute_trust_digest(&discovery.dir_path);
    let signature = verify_signature(&discovery.dir_path, manifest, keys, revoked_digests);
    Some(ModTrust { trust_digest, signature })
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::signature::{SignatureStatus, builtin_trusted_keys};

    type TestResult = Result<(), Box<dyn Error>>;

    fn temp_root(name: &str) -> Result<PathBuf, Box<dyn Error>> {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root = std::env::temp_dir().join(format!("folia-mods-discovery-{name}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&root)?;
        Ok(root)
    }

    fn write_mod(root: &Path, folder: &str, id: &str) -> Result<(), Box<dyn Error>> {
        let dir = root.join(folder);
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("mod.json"),
            format!(r#"{{"folium":1,"id":"{id}","name":"{id}","version":"1.0.0","client":"client.mjs"}}"#),
        )?;
        fs::write(dir.join("client.mjs"), "export {};\n")?;
        Ok(())
    }

    #[test]
    fn discovers_valid_broken_nested_and_duplicate_mods_without_replacement() -> TestResult {
        let root = temp_root("scan")?;
        write_mod(&root, "good", "good")?;
        write_mod(&root, "copy", "good")?;
        fs::create_dir_all(root.join("broken"))?;
        fs::write(root.join("broken/mod.json"), "not json")?;
        fs::create_dir_all(root.join("wrapped/inner"))?;
        fs::write(
            root.join("wrapped/inner/mod.json"),
            r#"{"folium":1,"id":"wrapped","name":"wrapped","version":"1.0.0","client":"client.mjs"}"#,
        )?;

        let found = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        assert!(found.get("good").is_some_and(Discovery::usable));
        assert!(found.get("wrapped").is_some_and(Discovery::usable));
        assert_eq!(found.get("wrapped").map(|discovery| discovery.dir_path.clone()), Some(root.join("wrapped/inner")));
        assert!(found.get("broken").is_some_and(|discovery| !discovery.validation_errors.is_empty()));
        assert!(
            found
                .values()
                .any(|discovery| discovery.validation_errors.iter().any(|error| error.contains("duplicate mod id")))
        );
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn assessment_uses_the_existing_signed_fixture() -> TestResult {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/sample-beta-hello");
        let text = fs::read_to_string(fixture.join("mod.json"))?;
        let manifest = crate::manifest::parse_manifest(&text)?;
        let discovery = Discovery {
            key: manifest.id.clone(),
            dir_path: fixture,
            manifest: Some(manifest),
            validation_errors: Vec::new(),
            warnings: Vec::new(),
            tier: ModTier::Repo,
        };
        let trust = assess_discovery(&discovery, builtin_trusted_keys(), &[]).ok_or("trust missing")?;
        assert!(trust.trust_digest.is_ok());
        assert_eq!(trust.signature.status, SignatureStatus::Beta);
        Ok(())
    }
}
