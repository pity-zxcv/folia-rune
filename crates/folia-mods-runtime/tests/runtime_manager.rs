#![allow(clippy::unwrap_used)]
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use folia_mods::{Discovery, LoadPlan, ModTier, validate_manifest};
use folia_mods_runtime::{ModRuntimeManager, NullHost, RuntimeConfig, RuntimeRegistries};

fn discovery(key: &str, root: PathBuf) -> Discovery {
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{key}: {:?}", validation.errors);
    Discovery {
        key: key.to_owned(),
        dir_path: root,
        manifest: validation.manifest,
        validation_errors: Vec::new(),
        warnings: Vec::new(),
        tier: ModTier::Repo,
    }
}

#[test]
fn manager_starts_sources_first_and_stops_in_reverse_activation_order() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut discoveries = BTreeMap::new();
    for (key, path) in [
        ("sample-beta-hello", base.join("../folia-mods/fixtures/sample-beta-hello")),
        ("more-progress-buttons", base.join("../folia-mods/fixtures/more-progress-buttons")),
        ("sample-source-full", base.join("fixtures/sample-source-full")),
    ] {
        discoveries.insert(key.to_owned(), discovery(key, path));
    }
    let plan = LoadPlan {
        order: vec!["sample-beta-hello".to_owned(), "more-progress-buttons".to_owned(), "sample-source-full".to_owned()],
        failures: BTreeMap::new(),
    };
    let registries = RuntimeRegistries::default();
    let config = RuntimeConfig::new(Arc::new(NullHost), registries.clone());
    let mut manager = ModRuntimeManager::new(config);
    let report = manager.start_plan(&discoveries, &plan);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(report.started.len(), 3);
    assert_eq!(manager.active_ids().first().map(String::as_str), Some("sample-source-full"));
    assert!(registries.source("folium.sample-source-full.fixture").is_some());
    assert!(!registries.entries("progressButtons").is_empty());
    let errors = manager.shutdown();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(manager.active_ids().is_empty());
    assert!(registries.sources().is_empty());
    assert!(registries.entries("progressButtons").is_empty());
}
