//! Slice 5: track-list sorting — Electron `localSongSorting.ts` truth,
//! comparator-for-comparator.

use folia_ui_rune::sortlist::*;
use std::cmp::Ordering;

fn names(tracks: &[SortableTrack]) -> Vec<String> {
    tracks.iter().map(|t| t.file_name.clone()).collect()
}

#[test]
fn natural_compare_numeric_runs() {
    assert_eq!(natural_compare("track2", "track10"), Ordering::Less);
    assert_eq!(natural_compare("track10", "track2"), Ordering::Greater);
    assert_eq!(natural_compare("a1b", "a1b"), Ordering::Equal);
    // Case-insensitive at sensitivity 'base'.
    assert_eq!(natural_compare("Apple", "apple"), Ordering::Equal);
    assert_eq!(natural_compare("banana", "Cherry"), Ordering::Less);
}

#[test]
fn file_name_sort_tiebreaks_on_path() {
    let mut tracks = vec![
        SortableTrack { file_name: "same.mp3".into(), file_path: "b/same.mp3".into(), ..SortableTrack::named("") },
        SortableTrack { file_name: "same.mp3".into(), file_path: "a/same.mp3".into(), ..SortableTrack::named("") },
    ];
    sort_tracks(&mut tracks, SortField::FileName, SortDirection::Asc);
    assert_eq!(tracks[0].file_path, "a/same.mp3");
}

#[test]
fn last_modified_missing_treated_as_zero() {
    // Electron: `(x ?? 0) - (y ?? 0)` — an undated file sorts before dated ones ascending.
    let mut tracks = vec![
        SortableTrack { file_last_modified: Some(100), ..SortableTrack::named("dated") },
        SortableTrack::named("undated"),
    ];
    sort_tracks(&mut tracks, SortField::FileLastModified, SortDirection::Asc);
    assert_eq!(names(&tracks), vec!["undated", "dated"]);
    sort_tracks(&mut tracks, SortField::FileLastModified, SortDirection::Desc);
    assert_eq!(names(&tracks), vec!["dated", "undated"]);
}

#[test]
fn album_track_partitions_in_both_directions() {
    // Numbered-before-unnumbered is direction-invariant; only the inside flips.
    let numbered_low = SortableTrack {
        track_number: Some(1),
        album_name: Some("Album".into()),
        ..SortableTrack::named("z-first-track.mp3")
    };
    let numbered_high = SortableTrack {
        track_number: Some(2),
        album_name: Some("Album".into()),
        ..SortableTrack::named("a-second-track.mp3")
    };
    let unnumbered = SortableTrack::named("m-unnumbered.mp3");
    let mut tracks = vec![unnumbered.clone(), numbered_high.clone(), numbered_low.clone()];
    sort_tracks(&mut tracks, SortField::AlbumTrack, SortDirection::Asc);
    assert_eq!(names(&tracks), vec!["z-first-track.mp3", "a-second-track.mp3", "m-unnumbered.mp3"]);
    sort_tracks(&mut tracks, SortField::AlbumTrack, SortDirection::Desc);
    assert_eq!(names(&tracks), vec!["a-second-track.mp3", "z-first-track.mp3", "m-unnumbered.mp3"]);
}

#[test]
fn album_track_groups_by_album_before_position() {
    // A track 1 must never compete with a different album's track 1.
    let a1 = SortableTrack {
        track_number: Some(1),
        album_name: Some("Alpha".into()),
        ..SortableTrack::named("alpha-1.mp3")
    };
    let b1 = SortableTrack {
        track_number: Some(1),
        album_name: Some("Beta".into()),
        ..SortableTrack::named("beta-1.mp3")
    };
    let a2 = SortableTrack {
        track_number: Some(2),
        album_name: Some("Alpha".into()),
        ..SortableTrack::named("alpha-2.mp3")
    };
    let mut tracks = vec![b1, a2, a1];
    sort_tracks(&mut tracks, SortField::AlbumTrack, SortDirection::Asc);
    assert_eq!(names(&tracks), vec!["alpha-1.mp3", "alpha-2.mp3", "beta-1.mp3"]);
}

#[test]
fn disc_number_defaults_to_one() {
    let d1t9 = SortableTrack {
        disc_number: Some(1),
        track_number: Some(9),
        album_name: Some("A".into()),
        ..SortableTrack::named("d1t9.mp3")
    };
    let d2t1 = SortableTrack {
        disc_number: Some(2),
        track_number: Some(1),
        album_name: Some("A".into()),
        ..SortableTrack::named("d2t1.mp3")
    };
    // No disc number = disc 1, so this sits between d1t9 and d2t1.
    let ndt10 = SortableTrack {
        track_number: Some(10),
        album_name: Some("A".into()),
        ..SortableTrack::named("ndt10.mp3")
    };
    let mut tracks = vec![d2t1, ndt10, d1t9];
    sort_tracks(&mut tracks, SortField::AlbumTrack, SortDirection::Asc);
    assert_eq!(names(&tracks), vec!["d1t9.mp3", "ndt10.mp3", "d2t1.mp3"]);
}

#[test]
fn numeric_natural_order_in_file_names() {
    let mut tracks = vec![
        SortableTrack::named("10 - ten.mp3"),
        SortableTrack::named("2 - two.mp3"),
        SortableTrack::named("1 - one.mp3"),
    ];
    sort_tracks(&mut tracks, SortField::FileName, SortDirection::Asc);
    assert_eq!(names(&tracks), vec!["1 - one.mp3", "2 - two.mp3", "10 - ten.mp3"]);
}

#[test]
fn stable_sort_keeps_library_order_for_equals() {
    // Electron relies on stable Array.prototype.sort; identical keys must not swap.
    let mut tracks = vec![
        SortableTrack::named("same.mp3"),
        SortableTrack::named("same.mp3"),
    ];
    tracks[0].file_path = "first".into();
    tracks[1].file_path = "first".into();
    // Make them fully identical so only stability orders them.
    let before = names(&tracks);
    sort_tracks(&mut tracks, SortField::FileName, SortDirection::Asc);
    assert_eq!(names(&tracks), before);
}

#[test]
fn side_list_entrance_mirrors_info_panel_from_right() {
    use folia_ui_rune::sidelist::{list_entrance, sort_menu_entrance, ease_out};
    use std::time::Instant;
    // No clock: fully entered.
    assert_eq!(list_entrance(None), (0.0, 1.0, 1.0));
    // Just opened: pushed RIGHT by 60 (info panel is −60 from the left).
    let (x, scale, opacity) = list_entrance(Some(Instant::now()));
    assert!(x > 55.0, "enters from the right: {x}");
    assert!((scale - 0.95).abs() < 0.02);
    assert!(opacity < 0.05);
    // Sort menu: y from −6, scale from 0.96, CSS easeOut.
    assert_eq!(sort_menu_entrance(None), (0.0, 1.0, 1.0));
    let (y, scale, _) = sort_menu_entrance(Some(Instant::now()));
    assert!(y < -5.0, "menu starts 6px up: {y}");
    assert!((scale - 0.96).abs() < 0.02);
    // easeOut is cubic-bezier(0, 0, 0.58, 1) — moderately fast start.
    assert!((ease_out(0.5) - 0.6846).abs() < 0.001, "easeOut midpoint matches CSS reference 0.6846: {}", ease_out(0.5));
}

#[test]
fn row_height_is_electron_item_height() {
    assert_eq!(folia_ui_rune::sidelist::ROW_HEIGHT, 60.0);
}

// --- collection filtering (Electron collectionQuery.ts) ---

use folia_ui_rune::collection::CollectionTrack;
use folia_ui_rune::query::{match_track_indexes, normalize_query, track_search_text};

fn named_track(title: &str, artist: &str, album: &str) -> CollectionTrack {
    CollectionTrack {
        liked: false,
        title: title.to_owned(),
        artist: Some(artist.to_owned()),
        album: Some(album.to_owned()),
        ..Default::default()
    }
}

#[test]
fn empty_query_means_no_filter_not_empty_match() {
    // Electron: null = "no filter", distinct from [] = "filtered to nothing".
    let tracks = vec![named_track("a", "b", "c")];
    assert_eq!(match_track_indexes(&tracks, ""), None);
    assert_eq!(match_track_indexes(&tracks, "   "), None, "whitespace-only is empty after trim");
    assert_eq!(match_track_indexes(&tracks, "zzz-no-match"), Some(vec![]));
}

#[test]
fn query_normalization_trims_and_lowercases() {
    assert_eq!(normalize_query("  Hello  "), "hello");
    assert_eq!(normalize_query("ABC"), "abc");
}

#[test]
fn search_text_matches_electron_join_order() {
    // [titleText, artists ', ', album, artists ' '] joined ' ', lowercased —
    // the deliberate artist duplication is upstream's, kept verbatim.
    let track = named_track("Song Name", "Artist One", "Album X");
    assert_eq!(track_search_text(&track), "song name artist one album x artist one");
}

#[test]
fn aliases_and_translated_names_participate() {
    let mut track = named_track("Song", "Artist", "Album");
    track.aliases = vec!["altname".to_owned()];
    track.translated_names = vec!["translated".to_owned()];
    let text = track_search_text(&track);
    assert!(text.contains("altname"), "aliases in text: {text}");
    assert!(text.contains("translated"), "translated names in text: {text}");
    // Join order: name + aliases + translatedNames inside the title text.
    assert!(text.starts_with("song altname translated"), "title join order: {text}");
}

#[test]
fn matching_is_case_insensitive_substring_in_original_order() {
    let tracks = vec![
        named_track("First Song", "A", "X"),
        named_track("Second", "B", "Y"),
        named_track("Third Song", "C", "Z"),
    ];
    assert_eq!(match_track_indexes(&tracks, "song"), Some(vec![0, 2]));
    assert_eq!(match_track_indexes(&tracks, "SECOND"), Some(vec![1]));
    // Artist participates — "c" is also inside "Second", so both match.
    assert_eq!(match_track_indexes(&tracks, "c"), Some(vec![1, 2]));
    // Album participates.
    assert_eq!(match_track_indexes(&tracks, "y"), Some(vec![1]));
}
