//! Fixture comparison — bravaisTileForm, bravaisProjection, bravaisArtistModel,
//! bravaisAlbumWall, and bravaisAlbumModel.

use std::collections::HashSet;
use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisModelsFixture.json")).expect("fixture json")
}

fn close(a: f64, b: f64, ctx: &str) {
    assert!((a - b).abs() < 1e-7, "{ctx}: {a} vs {b}");
}

fn parse_kind(s: &str) -> BravaisItemKind {
    match s {
        "track" => BravaisItemKind::Track,
        "album" => BravaisItemKind::Album,
        "playlist" => BravaisItemKind::Playlist,
        "artist" => BravaisItemKind::Artist,
        "folder" => BravaisItemKind::Folder,
        "tag" => BravaisItemKind::Tag,
        "feed" => BravaisItemKind::Feed,
        other => panic!("unknown kind {other}"),
    }
}

fn parse_form(s: &str) -> BravaisTileForm {
    match s {
        "poster" => BravaisTileForm::Poster,
        "stack" => BravaisTileForm::Stack,
        "portrait" => BravaisTileForm::Portrait,
        other => panic!("unknown form {other}"),
    }
}

#[test]
fn tile_form_and_projection_match() {
    let f = fixture();

    for row in f["tileFormCases"].as_array().unwrap() {
        let got = resolve_bravais_tile_form(
            parse_kind(row["kind"].as_str().unwrap()),
            row["direct"].as_bool().unwrap(),
        );
        assert_eq!(got.as_str(), row["result"].as_str().unwrap());
    }

    for row in f["trackCountCases"].as_array().unwrap() {
        let got = resolve_collection_track_count(
            parse_form(row["form"].as_str().unwrap()),
            row["trackCount"].as_f64(),
        );
        assert_eq!(got, row["result"].as_u64());
    }

    for row in f["badgeCases"].as_array().unwrap() {
        let got = format_collection_badge(
            row["kindLabel"].as_str().unwrap(),
            row["trackCount"].as_u64(),
        );
        assert_eq!(got, row["result"].as_str().unwrap());
    }

    for row in f["durationCases"].as_array().unwrap() {
        let got = format_bravais_duration(row["ms"].as_f64().unwrap());
        assert_eq!(got, row["result"].as_str().unwrap());
    }

    for row in f["entryBadgeCases"].as_array().unwrap() {
        let got = format_entry_badge(
            row["index"].as_u64().unwrap() as usize,
            row["total"].as_u64().unwrap() as usize,
        );
        assert_eq!(got, row["result"].as_str().unwrap());
    }

    for row in f["homeKindCases"].as_array().unwrap() {
        let got = home_card_kind(row["type"].as_str());
        assert_eq!(got.as_str(), row["result"].as_str().unwrap());
    }

    for row in f["homeCardCases"].as_array().unwrap() {
        let c = &row["card"];
        let input = BravaisHomeCardInput {
            id: c["id"].as_str().unwrap().to_string(),
            card_type: c["type"].as_str().map(str::to_string),
            name: c["name"].as_str().unwrap().to_string(),
            description: c["description"].as_str().map(str::to_string),
            track_count: c["trackCount"].as_f64(),
            cover_url: c["coverUrl"].as_str().map(str::to_string),
        };
        assert_eq!(
            home_card_item_key(input.card_type.as_deref(), &input.id),
            row["key"].as_str().unwrap()
        );
        let got = project_home_card_item(
            &input,
            |k| format!("K:{}", k.as_str()),
            |n| format!("{n} tracks"),
            None,
            row["direct"].as_bool().unwrap(),
        );
        let w = &row["result"];
        assert_eq!(got.key, w["key"].as_str().unwrap());
        assert_eq!(got.kind.as_str(), w["kind"].as_str().unwrap());
        assert_eq!(got.title, w["title"].as_str().unwrap());
        assert_eq!(got.subtitle, w["subtitle"].as_str().unwrap());
        assert_eq!(got.cover_url.as_deref(), w["coverUrl"].as_str());
        assert_eq!(got.badge.as_deref(), w["badge"].as_str());
        assert_eq!(got.track_count_label.as_deref(), w["trackCountLabel"].as_str());
    }

    let sample_tracks = vec![
        BravaisTrackInput {
            name: "Song One".to_string(),
            listen_count: Some(42),
            description: BravaisTrackDescription {
                artists: vec!["Alice".to_string(), "Bob".to_string()],
                album: "Alb".to_string(),
                cover_url: Some("c1.jpg".to_string()),
                duration_ms: 185000.0,
                playback_key: "pk:1".to_string(),
                unavailable: false,
                note: None,
                hint: None,
            },
        },
        BravaisTrackInput {
            name: "Song Two".to_string(),
            listen_count: None,
            description: BravaisTrackDescription {
                artists: vec![],
                album: "Alb2".to_string(),
                cover_url: None,
                duration_ms: 0.0,
                playback_key: "pk:2".to_string(),
                unavailable: true,
                note: Some("local".to_string()),
                hint: Some("moved".to_string()),
            },
        },
        BravaisTrackInput {
            name: "Song Three".to_string(),
            listen_count: None,
            description: BravaisTrackDescription {
                artists: vec![],
                album: String::new(),
                cover_url: None,
                duration_ms: 60000.0,
                playback_key: "pk:3".to_string(),
                unavailable: false,
                note: None,
                hint: None,
            },
        },
    ];
    let listen_fmt = |n: u64| format!("{n} plays");
    let got_tracks = project_collection_tracks(
        &sample_tracks,
        |i| if i == 2 { None } else { Some(format!("entry:{i}")) },
        "Unknown Artist",
        Some(&listen_fmt),
    );
    let want_tracks = f["projectedTracks"].as_array().unwrap();
    assert_eq!(got_tracks.len(), want_tracks.len());
    for (g, w) in got_tracks.iter().zip(want_tracks.iter()) {
        assert_eq!(g.key, w["key"].as_str().unwrap());
        assert_eq!(g.title, w["title"].as_str().unwrap());
        assert_eq!(g.subtitle, w["subtitle"].as_str().unwrap());
        assert_eq!(g.badge.as_deref(), w["badge"].as_str());
        assert_eq!(g.duration_label.as_deref(), w["durationLabel"].as_str());
        assert_eq!(g.unavailable, w["unavailable"].as_bool().unwrap_or(false));
        assert_eq!(g.subtitle_hint.as_deref(), w["subtitleHint"].as_str());
    }
    assert_eq!(find_now_playing_key(&got_tracks, Some("pk:2")).as_deref(), f["nowPlayingHit"].as_str());
    assert_eq!(find_now_playing_key(&got_tracks, Some("pk:999")), None);
    let queued: HashSet<String> = ["pk:1", "pk:999"].into_iter().map(str::to_string).collect();
    let got_queued = collect_queued_keys(&got_tracks, &queued);
    let want_queued: Vec<String> = f["queuedKeys"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(got_queued, want_queued);
}

#[test]
fn artist_model_matches() {
    let f = fixture();

    let songs = vec![
        BravaisArtistSongInput {
            entry_key: "song:local:s1".to_string(),
            name: "Hit 1".to_string(),
            description: BravaisTrackDescription {
                artists: vec!["Singer".to_string()],
                album: "First".to_string(),
                cover_url: Some("s1.jpg".to_string()),
                duration_ms: 210000.0,
                playback_key: "pk:s1".to_string(),
                unavailable: false,
                note: None,
                hint: None,
            },
        },
        BravaisArtistSongInput {
            entry_key: "song:local:s1".to_string(),
            name: "Hit 1 Dup".to_string(),
            description: BravaisTrackDescription {
                artists: vec!["Singer".to_string()],
                album: "First".to_string(),
                cover_url: Some("s1.jpg".to_string()),
                duration_ms: 210000.0,
                playback_key: "pk:s1".to_string(),
                unavailable: false,
                note: None,
                hint: None,
            },
        },
        BravaisArtistSongInput {
            entry_key: "song:local:s2".to_string(),
            name: "Hit 2".to_string(),
            description: BravaisTrackDescription {
                artists: vec![],
                album: String::new(),
                cover_url: None,
                duration_ms: 0.0,
                playback_key: "pk:s2".to_string(),
                unavailable: true,
                note: None,
                hint: None,
            },
        },
    ];
    let albums = vec![
        BravaisArtistAlbumInput {
            id: "al1".to_string(),
            name: "First".to_string(),
            published_at: Some(1592179200000.0), // 2020-06-15T00:00:00Z
            track_count: Some(11.0),
            cover_url: Some("http://example.com/a.jpg".to_string()),
        },
        BravaisArtistAlbumInput {
            id: "al2".to_string(),
            name: "Local".to_string(),
            published_at: Some(0.0),
            track_count: Some(0.0),
            cover_url: Some("http://127.0.0.1:8080/b.jpg".to_string()),
        },
    ];
    let got_items = project_artist_items(&songs, &albums, "Unknown", "Album", |n| format!("{n} songs"));
    let want_items = f["artistItems"].as_array().unwrap();
    assert_eq!(got_items.len(), want_items.len());
    for (g, w) in got_items.iter().zip(want_items.iter()) {
        assert_eq!(g.kind.as_str(), w["kind"].as_str().unwrap());
        assert_eq!(g.title, w["title"].as_str().unwrap());
        assert_eq!(g.subtitle, w["subtitle"].as_str().unwrap());
        assert_eq!(g.cover_url.as_deref(), w["coverUrl"].as_str());
        assert_eq!(g.badge.as_deref(), w["badge"].as_str());
        assert_eq!(g.track_count_label.as_deref(), w["trackCountLabel"].as_str());
        assert_eq!(g.duration_label.as_deref(), w["durationLabel"].as_str());
        assert_eq!(g.unavailable, w["unavailable"].as_bool().unwrap_or(false));
    }
    assert!(got_items[1].key.ends_with("#1"), "duplicate song key gets #1");

    for row in f["wallPeriodCases"].as_array().unwrap() {
        let sync = match row["albumSync"]["state"].as_str().unwrap() {
            "none" => ArtistAlbumSyncState::None,
            "syncing" => ArtistAlbumSyncState::Syncing,
            "interrupted" => match row["albumSync"]["reason"].as_str() {
                Some("failed") => ArtistAlbumSyncState::InterruptedFailed,
                _ => ArtistAlbumSyncState::InterruptedPaused,
            },
            other => panic!("unknown sync {other}"),
        };
        let got = resolve_artist_wall_period(
            row["topSongCount"].as_u64().unwrap() as usize,
            row["albumCount"].as_u64().unwrap() as usize,
            row["albumTotal"].as_f64(),
            sync,
        );
        assert_eq!(got, row["result"].as_u64().unwrap() as usize);
    }

    for row in f["statusCases"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let snap = if row["snapshot"].is_null() {
            None
        } else {
            let s = &row["snapshot"];
            let st = match s["status"].as_str().unwrap() {
                "idle" => ArtistSnapshotStatus::Idle,
                "loading" => ArtistSnapshotStatus::Loading,
                "ready" => ArtistSnapshotStatus::Ready,
                "error" => ArtistSnapshotStatus::Error,
                other => panic!("unknown status {other}"),
            };
            let sync = match s["albumSync"]["state"].as_str().unwrap() {
                "none" => ArtistAlbumSyncState::None,
                "syncing" => ArtistAlbumSyncState::Syncing,
                "interrupted" => match s["albumSync"]["reason"].as_str() {
                    Some("failed") => ArtistAlbumSyncState::InterruptedFailed,
                    _ => ArtistAlbumSyncState::InterruptedPaused,
                },
                other => panic!("unknown sync {other}"),
            };
            Some(ArtistStatusSnapshotInput {
                status: st,
                error: s["error"].as_str().map(str::to_string),
                has_detail: !s["detail"].is_null(),
                top_song_count: s["topSongs"].as_array().unwrap().len(),
                album_count: s["albums"].as_array().unwrap().len(),
                album_sync: sync,
            })
        };
        let got = project_artist_status(
            snap.as_ref(),
            row["albumTotal"].as_u64().map(|v| v as usize),
            row["shownAlbumCount"].as_u64().unwrap() as usize,
            row["isFilterActive"].as_bool().unwrap(),
            row["hasReload"].as_bool().unwrap(),
            row["hasRetryAlbums"].as_bool().unwrap(),
            "Loading...",
            |e| format!("Err:{e}"),
            "Empty",
            "No match",
            "Retry",
            "Clear",
            |l, t| match t {
                Some(tot) => format!("Sync:{l}/{tot}"),
                None => format!("Sync:{l}/?"),
            },
            |l| format!("Int:{l}"),
        );
        let w = &row["result"];
        assert_eq!(got.loading, w["loading"].as_bool().unwrap(), "{label} loading");
        if w["status"].is_null() {
            assert_eq!(got.status, None, "{label} status");
        } else {
            let gs = got.status.unwrap();
            assert_eq!(gs.tone.as_str(), w["status"]["tone"].as_str().unwrap(), "{label} tone");
            assert_eq!(gs.text, w["status"]["text"].as_str().unwrap(), "{label} text");
            assert_eq!(gs.action.as_ref().map(|a| a.id.as_str()), w["status"]["actionId"].as_str(), "{label} actionId");
            assert_eq!(gs.action.as_ref().map(|a| a.label.as_str()), w["status"]["actionLabel"].as_str(), "{label} actionLabel");
        }
        if w["sync"].is_null() {
            assert_eq!(got.sync, None, "{label} sync");
        } else {
            let gsy = got.sync.unwrap();
            assert_eq!(gsy.state, w["sync"]["state"].as_str().unwrap(), "{label} sync state");
            assert_eq!(gsy.label, w["sync"]["label"].as_str().unwrap(), "{label} sync label");
            assert_eq!(gsy.has_resume, w["sync"]["hasResume"].as_bool().unwrap(), "{label} sync resume");
        }
    }
}

#[test]
fn album_wall_and_album_model_match() {
    let f = fixture();
    close(BRAVAIS_ALBUM_MOSAIC_PX, f["mosaicPx"].as_f64().unwrap(), "mosaicPx");

    for row in f["assignCases"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let items: Vec<BravaisItem> = row["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| BravaisItem {
                key: i["key"].as_str().unwrap().to_string(),
                kind: BravaisItemKind::Track,
                title: i["title"].as_str().unwrap().to_string(),
                subtitle: String::new(),
                subtitle_hint: None,
                cover_url: i["coverUrl"].as_str().map(str::to_string),
                cover_art: None,
                badge: None,
                badge_is_index: false,
                track_count_label: None,
                playback_key: None,
                album: None,
                artists: Vec::new(),
                duration_label: None,
                unavailable: false,
                direct: false,
                hideable: false,
                hidden: false,
                selected: false,
                dimmed: false,
                special: None,
            })
            .collect();
        let got = assign_album_cover_art(&items, row["albumCoverUrl"].as_str());
        let want = row["result"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{label}");
        for (g, w) in got.iter().zip(want.iter()) {
            assert_eq!(g.cover_url.as_deref(), w["coverUrl"].as_str(), "{label} coverUrl");
            match (&g.cover_art, w["coverArt"].is_null()) {
                (None, true) => {}
                (Some(BravaisCoverArt::Mosaic { url }), false) => {
                    assert_eq!(w["coverArt"]["mode"].as_str().unwrap(), "mosaic", "{label}");
                    assert_eq!(url, w["coverArt"]["url"].as_str().unwrap(), "{label}");
                }
                (Some(BravaisCoverArt::Shard { url }), false) => {
                    assert_eq!(w["coverArt"]["mode"].as_str().unwrap(), "shard", "{label}");
                    assert_eq!(url, w["coverArt"]["url"].as_str().unwrap(), "{label}");
                }
                other => panic!("{label} coverArt mismatch: {other:?} vs {}", w["coverArt"]),
            }
        }
    }

    for row in f["spotsCases"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let side = row["side"].as_u64().unwrap() as usize;
        let pixels: Vec<u8> = row["pixels"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
        let got = find_cover_spots(&pixels, side, 6);
        let want = row["result"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "spots {label}");
        for (g, w) in got.iter().zip(want.iter()) {
            close(g.x, w["x"].as_f64().unwrap(), label);
            close(g.y, w["y"].as_f64().unwrap(), label);
        }
    }

    for row in f["mosaicCases"].as_array().unwrap() {
        let got = bravais_mosaic_placement(
            row["rect"]["x"].as_f64().unwrap(),
            row["rect"]["y"].as_f64().unwrap(),
            row["block"]["column"].as_i64().unwrap() as i32,
            row["block"]["row"].as_i64().unwrap() as i32,
        );
        let w = &row["result"];
        close(got.size, w["size"].as_f64().unwrap(), "mosaic size");
        close(got.x, w["x"].as_f64().unwrap(), "mosaic x");
        close(got.y, w["y"].as_f64().unwrap(), "mosaic y");
    }

    for row in f["shardCases"].as_array().unwrap() {
        let spots: Vec<BravaisCoverSpot> = row["spots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| BravaisCoverSpot {
                x: s["x"].as_f64().unwrap(),
                y: s["y"].as_f64().unwrap(),
            })
            .collect();
        let got = bravais_shard_placement(
            &spots,
            row["seed"].as_str().unwrap(),
            row["rect"]["width"].as_f64().unwrap(),
            row["rect"]["height"].as_f64().unwrap(),
        );
        let w = &row["result"];
        close(got.size, w["size"].as_f64().unwrap(), "shard size");
        close(got.x, w["x"].as_f64().unwrap(), "shard x");
        close(got.y, w["y"].as_f64().unwrap(), "shard y");
    }

    for row in f["albumDurCases"].as_array().unwrap() {
        let got = format_album_duration(row["seconds"].as_f64());
        assert_eq!(got, row["result"].as_str().unwrap());
    }

    for row in f["seamAlbumCases"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let c = &row["collection"];
        let d = &row["detail"];
        let artists: Vec<CollectionArtistSummary> = c["artists"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|a| CollectionArtistSummary {
                        id: a["id"].as_str().map(str::to_string),
                        entity_id: a["entityId"].as_str().map(str::to_string),
                        name: a["name"].as_str().unwrap_or("").to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let input = BravaisSeamAlbumInput {
            collection_type: c["type"].as_str().unwrap().to_string(),
            source: c["source"].as_str().unwrap().to_string(),
            cover_url: d["coverUrl"].as_str().or_else(|| c["coverUrl"].as_str()).map(str::to_string),
            album_artist: d["albumArtist"].as_str().or_else(|| c["albumArtist"].as_str()).map(str::to_string),
            artists,
            album_year: d["albumYear"].as_f64().or_else(|| c["albumYear"].as_f64()),
            published_at: d["publishedAt"].as_f64().or_else(|| c["publishedAt"].as_f64()),
            album_publish_time: d["albumPublishTime"].as_f64().or_else(|| c["albumPublishTime"].as_f64()),
            album_duration: d["albumDuration"].as_f64().or_else(|| c["albumDuration"].as_f64()),
            album_genre: d["albumGenre"].as_str().or_else(|| c["albumGenre"].as_str()).map(str::to_string),
            track_count: row["trackCount"].as_u64().unwrap() as usize,
        };
        let got = project_bravais_seam_album(&input, "Album", |n| format!("{n} tracks"), |_| None);
        let w = &row["result"];
        if w.is_null() {
            assert_eq!(got, None, "{label}");
        } else {
            let g = got.unwrap();
            assert_eq!(g.cover_url.as_deref(), w["coverUrl"].as_str(), "{label} coverUrl");
            assert_eq!(g.kicker, w["kicker"].as_str().unwrap(), "{label} kicker");
            let wf: Vec<String> = w["facts"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
            assert_eq!(g.facts, wf, "{label} facts");
            let wa = w["artists"].as_array().unwrap();
            assert_eq!(g.artists.len(), wa.len(), "{label} artists len");
            for (ga, waa) in g.artists.iter().zip(wa.iter()) {
                assert_eq!(ga.name, waa["name"].as_str().unwrap(), "{label} artist name");
                assert_eq!(ga.target_id.as_deref(), waa["targetId"].as_str(), "{label} artist targetId");
            }
        }
    }
}
