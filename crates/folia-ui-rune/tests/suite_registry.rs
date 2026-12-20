//! Replicates upstream `test/unit/library/core/librarySuites.test.ts`,
//! `libraryStage.test.ts`, `suiteChrome.test.ts` and the pure half of
//! `librarySuiteStore.test.ts` against `folia_ui_rune::suite_registry`.

use folia_ui_rune::suite_registry::*;
use folia_ui_rune::bravais::resolve_library_layer_presentation;
use folia_ui_rune::bravais::LibrarySuiteId as LegacySuiteId;

fn grid_like() -> SuiteManifest {
    let mut surfaces = std::collections::BTreeMap::new();
    surfaces.insert(LibrarySurfaceId::Home, SurfaceDeclaration::default());
    surfaces.insert(
        LibrarySurfaceId::Collection,
        SurfaceDeclaration {
            actions: vec!["play".into(), "play-scope".into(), "resync-folder".into()],
            extra_actions: vec!["toggle-info-panel".into()],
        },
    );
    surfaces.insert(
        LibrarySurfaceId::Artist,
        SurfaceDeclaration {
            actions: vec!["play".into()],
            extra_actions: vec![],
        },
    );
    surfaces.insert(
        LibrarySurfaceId::Account,
        SurfaceDeclaration {
            actions: LIBRARY_ACCOUNT_ACTION_IDS.iter().map(|s| s.to_string()).collect(),
            extra_actions: vec![],
        },
    );
    SuiteManifest {
        id: "grid".into(),
        label_key: "grid".into(),
        surfaces,
        chrome_actions: vec![],
        has_stage: false,
        available: true,
    }
}

fn list_like() -> SuiteManifest {
    let mut m = SuiteManifest::new("list");
    m.label_key = "list".into();
    m.surfaces.insert(
        LibrarySurfaceId::Collection,
        SurfaceDeclaration {
            actions: vec!["play".into(), "play-scope".into()],
            extra_actions: vec![],
        },
    );
    m
}

fn with_surfaces(mut m: SuiteManifest, surface: LibrarySurfaceId, actions: &[&str]) -> SuiteManifest {
    m.surfaces.insert(
        surface,
        SurfaceDeclaration {
            actions: actions.iter().map(|s| s.to_string()).collect(),
            extra_actions: vec![],
        },
    );
    m
}

#[test]
fn resolves_surface_to_selected_suite_and_falls_back() {
    let index = build_library_suite_index(&[list_like(), grid_like()]).unwrap();
    let collection = index.resolve(LibrarySurfaceId::Collection, "list");
    assert_eq!(collection.renderer_suite_id, "list");
    assert!(!collection.is_fallback);
    assert_eq!(collection.actions, vec!["play", "play-scope"]);
    assert!(collection.extra_actions.is_empty());

    for surface in [LibrarySurfaceId::Home, LibrarySurfaceId::Artist, LibrarySurfaceId::Account] {
        let resolved = index.resolve(surface, "list");
        assert_eq!(resolved.renderer_suite_id, "grid");
        assert!(resolved.is_fallback);
        // Fallback uses the default suite's own declaration values.
        assert_eq!(resolved.actions, index.resolve(surface, "grid").actions);
    }
    assert_eq!(index.resolve(LibrarySurfaceId::Collection, "unknown").renderer_suite_id, "grid");
}

#[test]
fn answers_with_same_object_every_time() {
    let index = build_library_suite_index(&[grid_like(), list_like()]).unwrap();
    let first = index.resolve(LibrarySurfaceId::Collection, "grid") as *const _;
    let second = index.resolve(LibrarySurfaceId::Collection, "grid") as *const _;
    assert_eq!(first, second);
    assert_eq!(
        index.resolve(LibrarySurfaceId::Collection, "grid").extra_actions,
        vec!["toggle-info-panel"]
    );
}

#[test]
fn lists_default_first_and_drops_unavailable() {
    let mut a = list_like();
    a.id = "b".into();
    let mut b = list_like();
    b.id = "a".into();
    let mut off = list_like();
    off.id = "off".into();
    off.available = false;
    let index = build_library_suite_index(&[a, b, grid_like(), off]).unwrap();
    assert_eq!(index.suites(), &["grid", "a", "b"]);
    assert!(!index.has("off"));
    assert_eq!(index.resolve(LibrarySurfaceId::Collection, "off").renderer_suite_id, "grid");
    assert_eq!(index.default_suite_id(), DEFAULT_LIBRARY_SUITE_ID);
}

#[test]
fn refuses_broken_manifests_at_startup() {
    assert!(build_library_suite_index(&[grid_like(), grid_like()])
        .unwrap_err()
        .0
        .contains("Duplicate"));
    assert!(build_library_suite_index(&[list_like()])
        .unwrap_err()
        .0
        .contains("Default suite \"grid\" is missing"));

    let mut partial = grid_like();
    let collection_only = partial.surfaces.remove(&LibrarySurfaceId::Collection);
    partial.surfaces.clear();
    partial.surfaces.insert(LibrarySurfaceId::Collection, collection_only.unwrap());
    let error = build_library_suite_index(&[partial]).unwrap_err().0;
    assert!(error.contains("must implement every surface; missing home, artist, account"), "{}", error);

    let bad_action = with_surfaces(list_like(), LibrarySurfaceId::Collection, &["teleport"]);
    assert!(build_library_suite_index(&[grid_like(), bad_action])
        .unwrap_err()
        .0
        .contains("unknown action \"teleport\""));
}

#[test]
fn checks_artist_declarations_against_artist_action_list() {
    let ok = with_surfaces(
        list_like(),
        LibrarySurfaceId::Artist,
        &["play-scope", "open-album", "open-artist", "resume-sync"],
    );
    assert!(build_library_suite_index(&[grid_like(), ok]).is_ok());

    let bad = with_surfaces(list_like(), LibrarySurfaceId::Artist, &["sort"]);
    let error = build_library_suite_index(&[grid_like(), bad]).unwrap_err().0;
    assert!(error.contains("unknown action \"sort\" on artist"), "{}", error);

    let ok2 = with_surfaces(list_like(), LibrarySurfaceId::Collection, &["open-album", "open-artist"]);
    assert!(build_library_suite_index(&[grid_like(), ok2]).is_ok());

    let bad2 = with_surfaces(list_like(), LibrarySurfaceId::Collection, &["directory-filter"]);
    let error2 = build_library_suite_index(&[grid_like(), bad2]).unwrap_err().0;
    assert!(error2.contains("unknown action \"directory-filter\" on collection"), "{}", error2);

    let unique: std::collections::HashSet<_> = LIBRARY_ARTIST_ACTION_IDS.iter().collect();
    assert_eq!(unique.len(), LIBRARY_ARTIST_ACTION_IDS.len());
}

fn account_surface(actions: &[&str]) -> SuiteManifest {
    with_surfaces(list_like(), LibrarySurfaceId::Account, actions)
}

#[test]
fn account_falls_back_as_a_whole_when_suite_has_none() {
    let index = build_library_suite_index(&[grid_like(), list_like()]).unwrap();
    let account = index.resolve(LibrarySurfaceId::Account, "list");
    assert!(account.is_fallback);
    assert_eq!(account.renderer_suite_id, "grid");
    assert_eq!(account.actions, index.resolve(LibrarySurfaceId::Account, "grid").actions);
    let expected: Vec<String> = LIBRARY_ACCOUNT_ACTION_IDS.iter().map(|s| s.to_string()).collect();
    assert_eq!(account.actions, expected);
}

#[test]
fn account_surface_without_optional_actions_still_counts_as_own() {
    let required: Vec<&str> = LIBRARY_ACCOUNT_REQUIRED_ACTION_IDS.to_vec();
    let index = build_library_suite_index(&[grid_like(), account_surface(&required)]).unwrap();
    let account = index.resolve(LibrarySurfaceId::Account, "list");
    assert!(!account.is_fallback);
    assert_eq!(account.renderer_suite_id, "list");
    assert_eq!(account.actions, vec!["account-login", "account-login-method", "account-switch-confirm"]);
    assert!(!account.actions.contains(&"account-login-diagnostics".to_string()));
    assert!(!account.actions.contains(&"account-backend-restart".to_string()));
}

#[test]
fn refuses_account_surface_missing_required_actions() {
    assert_eq!(
        LIBRARY_ACCOUNT_REQUIRED_ACTION_IDS,
        ["account-login", "account-login-method", "account-switch-confirm"]
    );
    let error = build_library_suite_index(&[
        grid_like(),
        account_surface(&["account-login", "account-switch-confirm"]),
    ])
    .unwrap_err()
    .0;
    assert!(error.contains("account surface without the required action(s) account-login-method"), "{}", error);

    let error2 = build_library_suite_index(&[
        grid_like(),
        account_surface(&["account-select", "account-logout"]),
    ])
    .unwrap_err()
    .0;
    assert!(
        error2.contains("required action(s) account-login, account-login-method, account-switch-confirm"),
        "{}",
        error2
    );

    // The default suite is bound by the same rule.
    let mut grid = grid_like();
    grid.surfaces.insert(
        LibrarySurfaceId::Account,
        SurfaceDeclaration {
            actions: vec!["account-login".into()],
            extra_actions: vec![],
        },
    );
    assert!(build_library_suite_index(&[grid])
        .unwrap_err()
        .0
        .contains("Suite \"grid\" declares the account surface without"));
}

#[test]
fn checks_account_declarations_against_account_action_list() {
    let mut actions: Vec<&str> = LIBRARY_ACCOUNT_REQUIRED_ACTION_IDS.to_vec();
    actions.push("play");
    let error = build_library_suite_index(&[grid_like(), account_surface(&actions)])
        .unwrap_err()
        .0;
    assert!(error.contains("unknown action \"play\" on account"), "{}", error);

    let bad = with_surfaces(list_like(), LibrarySurfaceId::Collection, &["account-login"]);
    let error2 = build_library_suite_index(&[grid_like(), bad]).unwrap_err().0;
    assert!(error2.contains("unknown action \"account-login\" on collection"), "{}", error2);

    let unique: std::collections::HashSet<_> = LIBRARY_ACCOUNT_ACTION_IDS.iter().collect();
    assert_eq!(unique.len(), 7);
}

#[test]
fn intersect_keeps_only_declared_in_core_order() {
    let declared: Vec<String> = ["play-scope", "reload", "sort"].iter().map(|s| s.to_string()).collect();
    let available = ["sort", "play-scope", "enqueue-scope", "remove-entry"];
    assert_eq!(
        intersect_declared_actions(&declared, &available),
        vec!["sort", "play-scope"]
    );
}

#[test]
fn mutation_capability_map_covers_every_capability() {
    // Every mapped action is a known collection action; the list is unique.
    for (action, _) in LIBRARY_ACTION_MUTATION_CAPABILITY {
        assert!(LIBRARY_ACTION_IDS.contains(&action), "{}", action);
    }
    let unique: std::collections::HashSet<_> = LIBRARY_ACTION_IDS.iter().collect();
    assert_eq!(unique.len(), LIBRARY_ACTION_IDS.len());
    // All 17 non-renderer capabilities are mapped.
    assert_eq!(LIBRARY_ACTION_MUTATION_CAPABILITY.len(), 17);
}

#[test]
fn mutation_actions_need_declaration_and_support() {
    let capabilities = MutationCapabilities {
        remove_entry: true,
        subscribe: true,
        rename: true,
        ..Default::default()
    };
    let declared: Vec<String> = ["play", "remove-entry", "rename", "export-playlist"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        resolve_declared_mutation_actions(&declared, &capabilities),
        vec!["remove-entry", "rename"]
    );
}

#[test]
fn initial_choice_is_apart_from_fallback_suite() {
    assert_eq!(DEFAULT_LIBRARY_SUITE_ID, "grid");
    assert_eq!(resolve_library_suite_initial_choice(None), "bravais");
    assert_eq!(resolve_library_suite_initial_choice(Some("")), "bravais");
    assert_eq!(resolve_library_suite_initial_choice(Some("  ")), "bravais");
    assert_eq!(resolve_library_suite_initial_choice(Some(" tui ")), "tui");
}

#[test]
fn unavailable_initial_choice_and_unknown_ids_resolve_to_default() {
    let index = build_library_suite_index(&[grid_like(), list_like()]).unwrap();
    assert_eq!(index.resolve_id("list"), "list");
    assert_eq!(index.resolve_id("grid"), "grid");
    assert_eq!(index.resolve_id("bravais"), "grid");
    assert_eq!(index.resolve_id("nope"), "grid");

    let mut unavailable = list_like();
    unavailable.available = false;
    assert_eq!(
        build_library_suite_index(&[grid_like(), unavailable]).unwrap().resolve_id("list"),
        "grid"
    );
}

#[test]
fn choice_available_only_with_more_than_one_suite() {
    assert!(!is_library_suite_choice_available(
        build_library_suite_index(&[grid_like()]).unwrap().suites().len()
    ));
    let mut unavailable = list_like();
    unavailable.available = false;
    assert!(!is_library_suite_choice_available(
        build_library_suite_index(&[grid_like(), unavailable]).unwrap().suites().len()
    ));
    assert!(is_library_suite_choice_available(
        build_library_suite_index(&[grid_like(), list_like()]).unwrap().suites().len()
    ));
}

#[test]
fn stage_resolves_for_effective_suite_only() {
    let mut staged = list_like();
    staged.has_stage = true;
    let index = build_library_suite_index(&[grid_like(), staged]).unwrap();
    assert_eq!(index.resolve_stage("list"), Some("list"));
    assert_eq!(index.resolve_stage("list"), Some("list"));
    assert_eq!(index.resolve_stage("grid"), None);
    assert_eq!(index.resolve_stage("nope"), None);
}

#[test]
fn stage_is_never_borrowed() {
    let index = build_library_suite_index(&[grid_like(), list_like()]).unwrap();
    assert_eq!(index.resolve_stage("list"), None);

    let mut staged_off = list_like();
    staged_off.has_stage = true;
    staged_off.available = false;
    assert_eq!(
        build_library_suite_index(&[grid_like(), staged_off]).unwrap().resolve_stage("list"),
        None
    );

    // A default-suite stage serves unknown-id fallbacks but is never lent to
    // a selected suite that declared none.
    let mut grid = grid_like();
    grid.has_stage = true;
    let index = build_library_suite_index(&[grid, list_like()]).unwrap();
    assert_eq!(index.resolve_stage("nope"), Some("grid"));
    assert_eq!(index.resolve_stage("list"), None);
}

#[test]
fn surface_resolution_unchanged_when_suite_brings_stage() {
    let mut staged = list_like();
    staged.has_stage = true;
    let index = build_library_suite_index(&[grid_like(), staged]).unwrap();
    assert_eq!(index.resolve(LibrarySurfaceId::Collection, "list").renderer_suite_id, "list");
    assert!(index.resolve(LibrarySurfaceId::Artist, "list").is_fallback);
    assert_eq!(index.resolve(LibrarySurfaceId::Artist, "list").renderer_suite_id, "grid");
}

// --- libraryStage.test.ts (layer presentation; lives in bravais.rs) ---

#[test]
fn layer_presentation_matches_upstream() {
    // No open layer: home shown, no backdrop, stage or not.
    for stage in [None, Some(LegacySuiteId::Bravais)] {
        let p = resolve_library_layer_presentation(false, stage, LegacySuiteId::Grid);
        assert!(!p.show_backdrop && !p.hide_home);
        let p = resolve_library_layer_presentation(false, stage, LegacySuiteId::Bravais);
        assert!(!p.show_backdrop && !p.hide_home);
    }
    // Open layer without a stage: backdrop and hidden home.
    let p = resolve_library_layer_presentation(true, None, LegacySuiteId::Grid);
    assert!(p.show_backdrop && p.hide_home);
    // Layer belongs to the suite owning the mounted stage: stage draws everything.
    let p = resolve_library_layer_presentation(true, Some(LegacySuiteId::Bravais), LegacySuiteId::Bravais);
    assert!(!p.show_backdrop && !p.hide_home);
    // Layer falls back to grid under a stage suite: backdrop as usual.
    let p = resolve_library_layer_presentation(true, Some(LegacySuiteId::Bravais), LegacySuiteId::Grid);
    assert!(p.show_backdrop && p.hide_home);
}

// --- suiteChrome.test.ts ---

fn chrome(id: &str) -> ChromeActionMeta {
    ChromeActionMeta {
        id: id.into(),
        title: "Title".into(),
        description: "Description".into(),
        execute_shortcut: None,
    }
}

#[test]
fn chrome_command_id_is_suite_dash_action() {
    assert_eq!(library_chrome_command_id("bravais", "toggle-tilt"), "bravais-toggle-tilt");
}

#[test]
fn chrome_actions_are_validated() {
    assert!(assert_library_suite_chrome_actions("list", &[chrome("toggle-tilt")]).is_ok());

    let bad = chrome("ToggleTilt");
    let error = assert_library_suite_chrome_actions("list", &[bad]).unwrap_err().0;
    assert!(error.contains("ids must be lowercase kebab-case"), "{}", error);

    let error = assert_library_suite_chrome_actions("list", &[chrome("same"), chrome("same")])
        .unwrap_err()
        .0;
    assert!(error.contains("twice"), "{}", error);

    let mut empty_title = chrome("fine");
    empty_title.title = "  ".into();
    let error = assert_library_suite_chrome_actions("list", &[empty_title]).unwrap_err().0;
    assert!(error.contains("needs a fallback title and description"), "{}", error);

    let mut empty_shortcut = chrome("fine");
    empty_shortcut.execute_shortcut = Some(" ".into());
    let error = assert_library_suite_chrome_actions("list", &[empty_shortcut]).unwrap_err().0;
    assert!(error.contains("empty executeShortcut"), "{}", error);
}

// --- librarySuiteStore.test.ts (pure half) ---

#[test]
fn stored_choice_resolution_matches_store_semantics() {
    // No record: the initial choice (bravais built-in, or the build override).
    assert_eq!(resolve_stored_suite_choice(None, "bravais"), "bravais");
    assert_eq!(resolve_stored_suite_choice(None, "grid"), "grid");
    // A record — even one this build does not have — is kept verbatim.
    assert_eq!(resolve_stored_suite_choice(Some("some-future-suite"), "grid"), "some-future-suite");
    assert_eq!(resolve_stored_suite_choice(Some("tui"), "grid"), "tui");
    assert_eq!(LIBRARY_SUITE_STORAGE_KEY, "library_suite");
}

#[test]
fn neutral_backdrop_constants_match_upstream() {
    assert!(NEUTRAL_LIBRARY_BACKDROP_ENABLED);
    assert_eq!(NEUTRAL_LIBRARY_BACKDROP_DURATION_S, 0.18);
    assert_eq!(NEUTRAL_LIBRARY_BACKDROP_EASE, [0.16, 1.0, 0.3, 1.0]);
}
