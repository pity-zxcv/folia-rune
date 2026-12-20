//! Replication of upstream `test/unit/localLibrary/localSongFieldPlan.test.ts`
//! scenarios against the rust port.

use folia_core::local_song_field_plan::*;

const ALL_ON: FieldPlanSettings = FieldPlanSettings::ALL_ON;
const ALL_OFF: FieldPlanSettings = FieldPlanSettings::ALL_OFF;

fn online() -> OnlineMetadata {
    OnlineMetadata {
        title: Some("Online Title".to_owned()),
        artist_names: vec!["Online Artist".to_owned()],
        album_name: Some("Online Album".to_owned()),
        cover_url: Some("https://example.test/cover.jpg".to_owned()),
        match_mode: "strict".to_owned(),
        file_signature: Some("sig-1".to_owned()),
    }
}

fn song() -> FieldPlanSong {
    FieldPlanSong {
        title: "Tag Title".to_owned(),
        title_origin: "import".to_owned(),
        imported_metadata: ImportedMetadata {
            title: "Tag Title".to_owned(),
            title_source: "embedded".to_owned(),
            artist_names: vec!["Tag Artist".to_owned()],
            artist_source: Some("embedded".to_owned()),
            album_name: "Tag Album".to_owned(),
        },
        online_metadata: Some(online()),
        file_signature: Some("sig-1".to_owned()),
        embedded_metadata_version: Some(EMBEDDED_METADATA_VERSION),
        ..Default::default()
    }
}

fn from_file_name() -> FieldPlanSong {
    FieldPlanSong {
        title: "Title".to_owned(),
        imported_metadata: ImportedMetadata {
            title: "Title".to_owned(),
            title_source: "filename".to_owned(),
            artist_names: vec!["Artist".to_owned()],
            artist_source: Some("filename".to_owned()),
            album_name: String::new(),
        },
        ..song()
    }
}

fn assignment() -> FieldPlanAssignment {
    FieldPlanAssignment { artist_origin: Some("import"), album_origin: Some("import") }
}

fn plan_of(song: &FieldPlanSong, assignment: &FieldPlanAssignment, settings: FieldPlanSettings) -> Vec<&'static str> {
    let plan = resolve_local_song_field_plan(song, Some(assignment), settings);
    vec![plan.title.as_str(), plan.artists.as_str(), plan.album.as_str(), plan.cover.as_str()]
}

#[test]
fn never_lets_online_over_a_tag() {
    let mut s = song();
    s.local_cover_asset_id = Some("sha256:a".to_owned());
    assert_eq!(plan_of(&s, &assignment(), ALL_ON), vec!["import", "import", "import", "import"]);
}

#[test]
fn fills_filename_and_missing_from_online() {
    assert_eq!(plan_of(&from_file_name(), &assignment(), ALL_ON), vec!["online", "online", "online", "online"]);
}

#[test]
fn keeps_filename_values_and_gaps_when_switches_off() {
    assert_eq!(plan_of(&from_file_name(), &assignment(), ALL_OFF), vec!["filename", "filename", "empty", "empty"]);
    let partial = FieldPlanSettings { auto_match_album: false, ..ALL_ON };
    assert_eq!(resolve_local_song_field_plan(&from_file_name(), Some(&assignment()), partial).album, FieldSource::Empty);
}

#[test]
fn keeps_manual_fields() {
    let mut s = from_file_name();
    s.title_origin = "manual-match".to_owned();
    let assignment = FieldPlanAssignment { artist_origin: Some("split"), album_origin: Some("manual") };
    let plan = resolve_local_song_field_plan(&s, Some(&assignment), ALL_ON);
    assert_eq!(plan.title, FieldSource::Manual);
    assert_eq!(plan.artists, FieldSource::Manual);
    assert_eq!(plan.album, FieldSource::Manual);
}

#[test]
fn no_online_for_own_data_or_manual_pick() {
    let mut excluded = from_file_name();
    excluded.no_auto_match = true;
    assert_eq!(plan_of(&excluded, &assignment(), ALL_ON), vec!["filename", "filename", "empty", "empty"]);
    let mut declined = from_file_name();
    declined.online_metadata = Some(OnlineMetadata { match_mode: "manual".to_owned(), ..online() });
    let plan = resolve_local_song_field_plan(&declined, Some(&assignment()), ALL_ON);
    assert_eq!(plan.title, FieldSource::Filename);
    assert_eq!(plan.artists, FieldSource::Filename);
    assert_eq!(plan.album, FieldSource::Empty);
    assert_eq!(plan.cover, FieldSource::Manual);
}

#[test]
fn migrating_local_cover_counts_as_there() {
    let mut s = from_file_name();
    s.local_cover_needs_asset_migration = true;
    assert_eq!(resolve_local_song_field_plan(&s, Some(&assignment()), ALL_ON).cover, FieldSource::Import);
}

#[test]
fn legacy_record_without_artist_source_reads_as_tagged() {
    let mut legacy = from_file_name();
    legacy.imported_metadata.artist_source = None;
    assert_eq!(resolve_local_song_field_plan(&legacy, Some(&assignment()), ALL_ON).artists, FieldSource::Import);
    let mut no_artist = from_file_name();
    no_artist.imported_metadata.artist_source = None;
    no_artist.imported_metadata.artist_names = Vec::new();
    assert_eq!(resolve_local_song_field_plan(&no_artist, Some(&assignment()), ALL_ON).artists, FieldSource::Online);
}

#[test]
fn fills_only_from_strict_not_loose_or_migrated() {
    for mode in ["auto", "legacy"] {
        let mut s = from_file_name();
        s.online_metadata = Some(OnlineMetadata { match_mode: mode.to_owned(), ..online() });
        assert_eq!(plan_of(&s, &assignment(), ALL_ON), vec!["filename", "filename", "empty", "empty"], "{mode}");
    }
    let mut s = from_file_name();
    s.online_metadata = Some(OnlineMetadata { match_mode: "auto".to_owned(), ..online() });
    assert_eq!(local_song_fields_to_fill(&s, Some(&assignment()), ALL_ON), vec!["title", "artists", "album", "cover"]);
}

#[test]
fn strict_match_for_another_file_fills_nothing() {
    let mut replaced = from_file_name();
    replaced.file_signature = Some("sig-2".to_owned());
    assert_eq!(plan_of(&replaced, &assignment(), ALL_ON), vec!["filename", "filename", "empty", "empty"]);
    assert_eq!(local_song_fields_to_fill(&replaced, Some(&assignment()), ALL_ON), vec!["title", "artists", "album", "cover"]);
}

#[test]
fn legacy_online_cover_kept_like_picked() {
    let mut migrated = from_file_name();
    migrated.online_metadata = Some(OnlineMetadata { match_mode: "legacy".to_owned(), ..online() });
    migrated.use_online_cover = true;
    assert_eq!(resolve_local_song_field_plan(&migrated, Some(&assignment()), ALL_OFF).cover, FieldSource::Manual);
    migrated.use_online_cover = false;
    assert_eq!(resolve_local_song_field_plan(&migrated, Some(&assignment()), ALL_OFF).cover, FieldSource::Empty);
}

#[test]
fn unread_tags_list_nothing() {
    let mut quick = from_file_name();
    quick.online_metadata = None;
    quick.embedded_metadata_version = None;
    assert!(local_song_fields_to_fill(&quick, Some(&assignment()), ALL_ON).is_empty());
}

#[test]
fn previous_release_record_planned_without_re_read() {
    let mut previous = from_file_name();
    previous.online_metadata = None;
    previous.embedded_metadata_version = Some(7);
    previous.imported_metadata.artist_source = None;
    assert_eq!(local_song_fields_to_fill(&previous, Some(&assignment()), ALL_ON), vec!["title", "album", "cover"]);
    previous.embedded_metadata_version = Some(6);
    assert!(local_song_fields_to_fill(&previous, Some(&assignment()), ALL_ON).is_empty());
}

#[test]
fn fields_to_fill_count_stored_matches() {
    let mut unmatched = from_file_name();
    unmatched.online_metadata = None;
    assert_eq!(local_song_fields_to_fill(&unmatched, Some(&assignment()), ALL_ON), vec!["title", "artists", "album", "cover"]);
    let album_only = FieldPlanSettings { auto_match_album: true, ..ALL_OFF };
    assert_eq!(local_song_fields_to_fill(&unmatched, Some(&assignment()), album_only), vec!["album"]);
    // stored strict match fills everything: nothing to fill
    assert!(local_song_fields_to_fill(&from_file_name(), Some(&assignment()), ALL_ON).is_empty());
    let mut covered = song();
    covered.online_metadata = None;
    covered.local_cover_asset_id = Some("sha256:a".to_owned());
    assert!(local_song_fields_to_fill(&covered, Some(&assignment()), ALL_ON).is_empty());
}

#[test]
fn excluded_songs_list_nothing() {
    for excluded in {
        let mut pure = from_file_name();
        pure.online_metadata = None;
        pure.marked_pure_music = true;
        let mut noauto = from_file_name();
        noauto.online_metadata = None;
        noauto.no_auto_match = true;
        [pure, noauto]
    } {
        assert!(local_song_fields_to_fill(&excluded, Some(&assignment()), ALL_ON).is_empty());
    }
}

#[test]
fn targets_write_online_as_auto_match_and_file_as_import() {
    let filled = from_file_name();
    let manual_album = FieldPlanAssignment { artist_origin: Some("import"), album_origin: Some("manual") };
    let targets = build_local_song_field_targets(&filled, resolve_local_song_field_plan(&filled, Some(&manual_album), ALL_ON));
    assert_eq!(targets.title, Some(("Online Title".to_owned(), "auto-match")));
    assert_eq!(targets.artists, Some((vec!["Online Artist".to_owned()], "auto-match")));
    assert_eq!(targets.album, None); // manual: left out
    assert_eq!(targets.use_online_cover, Some(true));
    let restored = build_local_song_field_targets_for(&filled, resolve_local_song_field_plan(&filled, Some(&assignment()), ALL_OFF), &["title", "album"]);
    assert_eq!(restored.title, Some(("Title".to_owned(), "import")));
    assert_eq!(restored.album, Some((None, "import")));
    assert_eq!(restored.artists, None);
    assert_eq!(restored.use_online_cover, None);
}

#[test]
fn restorable_rules() {
    // strict match filled fields: restorable (fields to take back + match to forget)
    assert!(is_local_song_restorable_to_file(&from_file_name(), Some(&assignment())));
    // a fully manual song with no match: nothing to do
    let mut manual = song();
    manual.online_metadata = None;
    manual.title_origin = "manual-match".to_owned();
    let manual_assignment = FieldPlanAssignment { artist_origin: Some("manual"), album_origin: Some("manual") };
    assert!(!is_local_song_restorable_to_file(&manual, Some(&manual_assignment)));
    // legacy match in use (online cover shown): not forgotten
    let mut legacy_in_use = song();
    legacy_in_use.online_metadata = Some(OnlineMetadata { match_mode: "legacy".to_owned(), ..online() });
    legacy_in_use.use_online_cover = true;
    assert!(!has_auto_match_to_forget(&legacy_in_use, Some(&assignment())));
    legacy_in_use.use_online_cover = false;
    legacy_in_use.local_cover_asset_id = Some("sha256:a".to_owned());
    assert!(has_auto_match_to_forget(&legacy_in_use, Some(&assignment())));
}

#[test]
fn keep_filling_targets_only_adds() {
    let filled = from_file_name();
    let targets = build_local_song_field_targets(&filled, resolve_local_song_field_plan(&filled, Some(&assignment()), ALL_ON));
    let filling = keep_filling_targets(&targets);
    assert!(filling.title.is_some());
    assert_eq!(filling.use_online_cover, Some(true));
    // an import-origin target is not a fill
    let restored = build_local_song_field_targets(&filled, resolve_local_song_field_plan(&filled, Some(&assignment()), ALL_OFF));
    let filling = keep_filling_targets(&restored);
    assert!(filling.title.is_none() || filling.title.as_ref().is_some_and(|(_, origin)| *origin == "auto-match"));
}

#[test]
fn changed_targets_comparison() {
    let filled = from_file_name();
    let plan = resolve_local_song_field_plan(&filled, Some(&assignment()), ALL_ON);
    let targets = build_local_song_field_targets(&filled, plan);
    // nothing applied yet: everything changed
    let changed = changed_field_targets(&filled, Some(&assignment()), &targets, false);
    assert!(changed.contains(&"title"));
    assert!(changed.contains(&"artists"));
    assert!(changed.contains(&"cover"));
    // no assignment: artists/album always resolve as changed
    assert!(changed_field_targets(&filled, None, &targets, false).contains(&"artists"));
}
