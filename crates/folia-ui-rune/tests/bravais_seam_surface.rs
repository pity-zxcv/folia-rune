use folia_ui_rune::bravais_seam_surface::*;

fn all_offers(action: &str) -> bool {
    matches!(
        action,
        "rename"
            | "add-to-playlist"
            | "collect-scope"
            | "save-to-folia"
            | "refresh-from-origin"
            | "resync-folder"
            | "resync-all-folders"
            | "organize-song-info"
            | "reorder-playlist"
            | "export-playlist"
            | "edit-entity"
            | "set-cover"
            | "delete-collection"
            | "reload"
            | "match-song"
            | "remove-entry"
    )
}

fn no_offers(_: &str) -> bool {
    false
}

fn menu_input<'a>(
    offers: &'a dyn Fn(&str) -> bool,
    declares: &'a dyn Fn(&str) -> bool,
) -> CollectionMenuInput<'a> {
    CollectionMenuInput {
        offers,
        declares,
        pending: false,
        can_collect: true,
        delete_mode_offered: true,
        delete_mode_active: false,
        no_playable_tracks: false,
        no_context_tracks: false,
        no_display_tracks: false,
        is_local_folder: false,
        is_album: false,
    }
}

#[test]
fn collection_menu_order_matches_upstream_push_order() {
    let input = menu_input(&all_offers, &all_offers);
    let ids: Vec<_> = collection_seam_menu(&input).into_iter().map(|it| it.id).collect();
    assert_eq!(
        ids,
        vec![
            "rename",
            "add-to-playlist",
            "collect-scratchpad",
            "save-to-folia",
            "refresh-from-origin",
            "resync-folder",
            "resync-all-folders",
            "organize-song-info",
            "reorder-playlist",
            "delete-mode",
            "export-playlist",
            "edit-entity",
            "set-cover",
            "delete-collection",
        ]
    );
}

#[test]
fn collection_menu_gating_and_flags() {
    let input = menu_input(&no_offers, &all_offers);
    let items = collection_seam_menu(&input);
    // Only collect-scratchpad (declares + capability) and delete-mode survive.
    let ids: Vec<_> = items.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, vec!["collect-scratchpad", "delete-mode"]);

    let mut input = menu_input(&all_offers, &all_offers);
    input.pending = true;
    input.no_playable_tracks = true;
    input.no_context_tracks = true;
    input.no_display_tracks = true;
    let items = collection_seam_menu(&input);
    let by_id = |id: &str| items.iter().find(|it| it.id == id).unwrap();
    assert!(by_id("rename").disabled);
    assert!(by_id("add-to-playlist").disabled);
    assert!(by_id("collect-scratchpad").disabled);
    assert!(by_id("delete-mode").disabled);
    assert!(by_id("delete-collection").disabled);
    // Not gated on pending.
    assert!(!by_id("save-to-folia").disabled);
    assert!(by_id("delete-collection").danger);
    assert_eq!(by_id("delete-collection").priority, None);
    // While delete mode is active the entry stays enabled and flips label.
    let mut input = menu_input(&all_offers, &all_offers);
    input.delete_mode_active = true;
    input.no_display_tracks = true;
    input.pending = true;
    let items = collection_seam_menu(&input);
    let delete_mode = items.iter().find(|it| it.id == "delete-mode").unwrap();
    assert!(!delete_mode.disabled);
    assert_eq!(delete_mode.label_key, "libraryBravaisCollection.deleteModeDone");
}

#[test]
fn collection_menu_label_variants() {
    let mut input = menu_input(&all_offers, &all_offers);
    input.is_local_folder = true;
    input.is_album = true;
    let items = collection_seam_menu(&input);
    let by_id = |id: &str| items.iter().find(|it| it.id == id).unwrap();
    assert_eq!(by_id("delete-collection").label_key, "localMusic.delete");
    assert_eq!(by_id("edit-entity").label_key, "localMusic.entityInfo:album");
}

#[test]
fn entry_menu_daily_local_and_plain() {
    let menu = collection_entry_menu(&all_offers, false, false);
    let ids: Vec<_> = menu.iter().map(|it| (it.id, it.danger)).collect();
    assert_eq!(ids, vec![("remove-entry", true), ("add-to-playlist", false)]);
    // No match-song for non-local tracks.
    let menu = collection_entry_menu(&all_offers, false, true);
    let ids: Vec<_> = menu.iter().map(|it| it.id).collect();
    assert_eq!(ids, vec!["remove-entry", "match-song", "add-to-playlist"]);
    // Daily removal is a dislike, not danger.
    let menu = collection_entry_menu(&all_offers, true, false);
    assert_eq!(menu[0].label_key, "libraryBravaisCollection.dislike");
    assert!(!menu[0].danger);
}

#[test]
fn daily_stepper_navigation() {
    let history: Vec<String> = ["2024-01-02", "2024-01-01"].iter().map(|s| s.to_string()).collect();
    // Today: can go back, not forward, can refresh.
    let stepper = daily_stepper(&history, "", false);
    assert_eq!(stepper.index, 0);
    assert!(stepper.can_previous && !stepper.can_next && stepper.can_refresh);
    assert_eq!(stepper.previous_date.as_deref(), Some("2024-01-02"));
    // Middle date: both directions, no refresh.
    let stepper = daily_stepper(&history, "2024-01-02", false);
    assert!(stepper.can_previous && stepper.can_next && !stepper.can_refresh);
    assert_eq!(stepper.next_date.as_deref(), Some(""));
    assert_eq!(stepper.previous_date.as_deref(), Some("2024-01-01"));
    // Oldest date: no further back.
    let stepper = daily_stepper(&history, "2024-01-01", false);
    assert!(!stepper.can_previous && stepper.can_next);
    // Unknown date coerces to today.
    let stepper = daily_stepper(&history, "1999-12-31", false);
    assert_eq!(stepper.index, 0);
    // Style shown: no stepping, no refresh.
    let stepper = daily_stepper(&history, "", true);
    assert!(!stepper.can_previous && !stepper.can_next && !stepper.can_refresh);
    // Empty history: only today.
    let stepper = daily_stepper(&[], "", false);
    assert!(!stepper.can_previous && !stepper.can_next && stepper.can_refresh);
}

#[test]
fn delete_folder_message_picks_subfolder_by_separator() {
    assert_eq!(delete_folder_message_key("C:\\Music\\rock"), "localMusic.deleteSubfolderMessage");
    assert_eq!(delete_folder_message_key("C:/Music/rock"), "localMusic.deleteSubfolderMessage");
    assert_eq!(delete_folder_message_key("rock"), "localMusic.deleteRootFolderMessage");
}

#[test]
fn artist_stats_and_aliases() {
    assert_eq!(artist_stats_pieces(120, 9), (true, true));
    assert_eq!(artist_stats_pieces(120, 0), (true, false));
    assert_eq!(artist_stats_pieces(0, 9), (false, true));
    assert_eq!(artist_stats_pieces(0, 0), (false, true));
    assert_eq!(artist_stats_album_count(Some(30), 5), 30);
    assert_eq!(artist_stats_album_count(None, 5), 5);
    assert_eq!(artist_album_total(Some(0)), None);
    assert_eq!(artist_album_total(Some(4)), Some(4));
    let aliases: Vec<String> = vec!["  A ".into(), "".into(), "  ".into(), "B".into()];
    assert_eq!(artist_aliases(&aliases).as_deref(), Some("A / B"));
    assert_eq!(artist_aliases(&[]), None);
}

#[test]
fn artist_menu_and_meta() {
    let items = artist_seam_menu(&all_offers, false, true);
    let ids: Vec<_> = items.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, vec!["reload", "edit-entity"]);
    assert!(items[0].disabled && items[0].busy);
    let items = artist_seam_menu(&no_offers, true, false);
    assert!(items.is_empty());
    assert_eq!(artist_meta(true), ArtistMeta::MatchLabel);
    assert_eq!(artist_meta(false), ArtistMeta::Stats);
}

#[test]
fn online_sections_rules() {
    let pages = vec![
        HomeTabPage { key: "online-playlists".into(), label: "Playlists".into(), disabled_reason: None },
        HomeTabPage { key: "online-explore".into(), label: "Explore".into(), disabled_reason: Some("login".into()) },
    ];
    let sections = online_sections(Some(&pages), false, false, "online-explore").unwrap();
    assert_eq!(sections.len(), 2);
    assert!(!sections[0].active && sections[1].active);
    assert!(sections[1].disabled && sections[1].title.as_deref() == Some("login"));
    // Extra tab open: nothing active.
    let sections = online_sections(Some(&pages), false, true, "online-explore").unwrap();
    assert!(sections.iter().all(|s| !s.active));
    // No sources or a single page: no sections.
    assert_eq!(online_sections(Some(&pages), true, false, "x"), None);
    assert_eq!(online_sections(Some(&pages[..1]), false, false, "x"), None);
    assert_eq!(online_sections(None, false, false, "x"), None);
}

#[test]
fn home_app_tools_order_and_gates() {
    let input = AppToolsInput {
        has_lattice: true,
        has_back_to_player: true,
        has_current_song: true,
        has_stage: true,
        stage_active: true,
        has_settings: true,
        update_available: true,
    };
    let tools = home_app_tools(&input);
    let ids: Vec<_> = tools.iter().map(|t| t.id).collect();
    assert_eq!(ids, vec!["queue", "player", "stage", "settings"]);
    assert!(tools[2].active);
    assert_eq!(tools[2].short_label_key, Some("libraryBravaisHome.stageShort"));
    assert_eq!(tools[3].badge_key, Some("options.updateAvailable"));
    // No current song: player entry disappears even when offered.
    let input = AppToolsInput { has_current_song: false, ..input };
    let ids: Vec<_> = home_app_tools(&input).iter().map(|t| t.id).collect();
    assert_eq!(ids, vec!["queue", "stage", "settings"]);
    // Nothing offered: empty.
    let input = AppToolsInput {
        has_lattice: false,
        has_back_to_player: false,
        has_current_song: false,
        has_stage: false,
        stage_active: false,
        has_settings: false,
        update_available: false,
    };
    assert!(home_app_tools(&input).is_empty());
}

#[test]
fn seam_tab_and_group_select() {
    assert_eq!(
        resolve_seam_tab_select("mod-page", ["mod-page"]),
        SeamTabSelect::Extra("mod-page".to_string())
    );
    assert_eq!(
        resolve_seam_tab_select("local", ["mod-page"]),
        SeamTabSelect::Native("local".to_string())
    );
    let groups = vec![
        ("online".to_string(), Some("online-explore".to_string())),
        ("folia".to_string(), None),
    ];
    assert_eq!(
        resolve_group_tab_select("online", &groups),
        GroupTabSelect::Select("online-explore".to_string())
    );
    assert_eq!(resolve_group_tab_select("folia", &groups), GroupTabSelect::Nothing);
    assert_eq!(
        resolve_group_tab_select("mod-page", &groups),
        GroupTabSelect::Select("mod-page".to_string())
    );
}
