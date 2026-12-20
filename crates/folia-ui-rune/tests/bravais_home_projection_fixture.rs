use std::collections::HashSet;

use folia_ui_rune::bravais::{
    BravaisHomeCardEntry, BravaisHomeCardInput, BravaisItemKind, HomeCardSpecialInput,
    HomeExtraTabInput, HomeGroupViewInput, HomeTabInput, LibraryDirectoryItemInput,
    LibraryDirectoryNode, LibraryDirectoryVisibilityMode, LibraryHomeCardSource,
    cycle_home_seam_tab, cycle_home_tab, project_directory_rows, project_home_seam_groups,
    project_home_shortcuts, project_home_wall_items, resolve_home_wall_mode,
    resolve_select_all_state,
};
use serde_json::Value;

fn fixture() -> Value {
    let raw = include_str!("bravaisHomeProjectionFixture.json");
    serde_json::from_str(raw).expect("valid fixture json")
}

fn parse_vis(s: &str) -> LibraryDirectoryVisibilityMode {
    match s {
        "browse" => LibraryDirectoryVisibilityMode::Browse,
        "manage" => LibraryDirectoryVisibilityMode::Manage,
        "manage-hidden-only" => LibraryDirectoryVisibilityMode::ManageHiddenOnly,
        other => panic!("unknown visibility mode: {other}"),
    }
}

fn parse_source(s: &str) -> LibraryHomeCardSource {
    match s {
        "online" => LibraryHomeCardSource::Online,
        "local" => LibraryHomeCardSource::Local,
        "navidrome" => LibraryHomeCardSource::Navidrome,
        other => panic!("unknown source: {other}"),
    }
}

fn kind_label(k: BravaisItemKind) -> String {
    match k {
        BravaisItemKind::Playlist => "歌单",
        BravaisItemKind::Album => "专辑",
        BravaisItemKind::Artist => "歌手",
        BravaisItemKind::Folder => "文件夹",
        BravaisItemKind::Feed => "feed",
        BravaisItemKind::Tag => "tag",
        BravaisItemKind::Track => "歌曲",
    }
    .to_string()
}

fn make_online_entries() -> Vec<BravaisHomeCardEntry> {
    vec![
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "liked-1".into(),
                name: "我喜欢的音乐".into(),
                card_type: Some("playlist".into()),
                cover_url: None,
                track_count: Some(200.0),
                description: Some("user".into()),
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "liked-1".into(),
                card_type: Some("playlist".into()),
                is_liked: true,
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "cloud-1".into(),
                name: "我的云盘".into(),
                card_type: Some("cloud".into()),
                cover_url: None,
                track_count: Some(15.0),
                description: Some("cloud".into()),
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "cloud-1".into(),
                card_type: Some("cloud".into()),
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "personal_fm".into(),
                name: "私人 FM".into(),
                card_type: Some("radio".into()),
                cover_url: None,
                track_count: None,
                description: Some("FM".into()),
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "personal_fm".into(),
                card_type: Some("radio".into()),
                raw_id: Some("personal_fm".into()),
                ..Default::default()
            },
            direct: true,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "station-1".into(),
                name: "助眠电台".into(),
                card_type: Some("radio".into()),
                cover_url: None,
                track_count: None,
                description: Some("station".into()),
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "station-1".into(),
                card_type: Some("radio".into()),
                has_personal_fm: true,
                has_personal_fm_station: true,
                ..Default::default()
            },
            direct: true,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "daily_recommendations".into(),
                name: "每日推荐".into(),
                card_type: Some("daily_recommendations".into()),
                cover_url: None,
                track_count: Some(30.0),
                description: Some("daily".into()),
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "daily_recommendations".into(),
                card_type: Some("daily_recommendations".into()),
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "pl-normal".into(),
                name: "普通歌单".into(),
                card_type: Some("playlist".into()),
                cover_url: None,
                track_count: Some(12.0),
                description: Some("alice".into()),
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "pl-normal".into(),
                card_type: Some("playlist".into()),
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "alb-liked".into(),
                name: "Liked Album".into(),
                card_type: Some("album".into()),
                cover_url: None,
                track_count: Some(8.0),
                description: Some("artist".into()),
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "alb-liked".into(),
                card_type: Some("album".into()),
                is_liked: true,
                ..Default::default()
            },
            direct: false,
        },
    ]
}

fn make_local_entries() -> Vec<BravaisHomeCardEntry> {
    vec![
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "folder-__all-songs__".into(),
                name: "全部歌曲".into(),
                card_type: Some("folder".into()),
                cover_url: None,
                track_count: Some(500.0),
                description: None,
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "folder-__all-songs__".into(),
                card_type: Some("folder".into()),
                is_virtual: true,
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "local-fav".into(),
                name: "我喜欢".into(),
                card_type: Some("playlist".into()),
                cover_url: None,
                track_count: Some(42.0),
                description: None,
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "local-fav".into(),
                card_type: Some("playlist".into()),
                is_virtual: true,
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "local-pl-1".into(),
                name: "自建歌单".into(),
                card_type: Some("playlist".into()),
                cover_url: None,
                track_count: Some(10.0),
                description: None,
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "local-pl-1".into(),
                card_type: Some("playlist".into()),
                is_virtual: false,
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "unknown-alb".into(),
                name: "未知专辑".into(),
                card_type: Some("album".into()),
                cover_url: None,
                track_count: Some(3.0),
                description: None,
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "unknown-alb".into(),
                card_type: Some("album".into()),
                is_virtual: true,
                ..Default::default()
            },
            direct: false,
        },
    ]
}

fn make_navidrome_entries() -> Vec<BravaisHomeCardEntry> {
    vec![
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "__navi_random__".into(),
                name: "随机歌曲".into(),
                card_type: Some("playlist".into()),
                cover_url: None,
                track_count: Some(100.0),
                description: None,
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "__navi_random__".into(),
                card_type: Some("playlist".into()),
                is_virtual: true,
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "__navi_favorites__".into(),
                name: "收藏歌曲".into(),
                card_type: Some("playlist".into()),
                cover_url: None,
                track_count: Some(55.0),
                description: None,
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "__navi_favorites__".into(),
                card_type: Some("playlist".into()),
                is_virtual: true,
                ..Default::default()
            },
            direct: false,
        },
        BravaisHomeCardEntry {
            card: BravaisHomeCardInput {
                id: "navi-pl-1".into(),
                name: "Navi Playlist".into(),
                card_type: Some("playlist".into()),
                cover_url: None,
                track_count: Some(20.0),
                description: None,
            },
            hideable_override: None,
            special_input: HomeCardSpecialInput {
                id: "navi-pl-1".into(),
                card_type: Some("playlist".into()),
                ..Default::default()
            },
            direct: false,
        },
    ]
}

fn entries_for_source(s: LibraryHomeCardSource) -> Vec<BravaisHomeCardEntry> {
    match s {
        LibraryHomeCardSource::Online => make_online_entries(),
        LibraryHomeCardSource::Local => make_local_entries(),
        LibraryHomeCardSource::Navidrome => make_navidrome_entries(),
    }
}

#[test]
fn home_wall_mode_items_and_shortcuts_match() {
    let f = fixture();

    for case in f["wallModeCases"].as_array().unwrap() {
        let inp = &case["input"];
        let got = resolve_home_wall_mode(
            inp["section"].as_str().unwrap(),
            parse_vis(inp["visibilityMode"].as_str().unwrap()),
            inp["batch"].as_bool().unwrap(),
            inp["query"].as_str().unwrap(),
            inp["finiteOnly"].as_bool().unwrap(),
        );
        let want = &case["output"];
        assert_eq!(got.mode.as_str(), want["mode"].as_str().unwrap());
        assert_eq!(got.filter_key, want["filterKey"].as_str().unwrap());
    }

    for case in f["wallItemCases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let source = parse_source(case["source"].as_str().unwrap());
        let vis = parse_vis(case["visibilityMode"].as_str().unwrap());
        let hidden: HashSet<String> = case["hiddenIds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let selected: Option<HashSet<String>> = case["selectedIds"].as_array().map(|arr| {
            arr.iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect()
        });
        let entries = entries_for_source(source);
        let got = project_home_wall_items(
            &entries,
            &hidden,
            vis,
            selected.as_ref(),
            source,
            kind_label,
            |n| format!("{n} 首"),
        );
        let want = case["items"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{name}");
        for (g, w) in got.iter().zip(want.iter()) {
            assert_eq!(g.key, w["key"].as_str().unwrap(), "{name}");
            assert_eq!(g.title, w["title"].as_str().unwrap(), "{name}");
            assert_eq!(g.subtitle, w["subtitle"].as_str().unwrap(), "{name}");
            assert_eq!(g.hideable, w["hideable"].as_bool().unwrap_or(false), "{name} {}", g.key);
            assert_eq!(g.hidden, w["hidden"].as_bool().unwrap_or(false), "{name} {}", g.key);
            assert_eq!(g.selected, w["selected"].as_bool().unwrap_or(false), "{name} {}", g.key);
            assert_eq!(g.dimmed, w["dimmed"].as_bool().unwrap_or(false), "{name} {}", g.key);
            assert_eq!(g.direct, w["direct"].as_bool().unwrap_or(false), "{name} {}", g.key);
            assert_eq!(g.special.map(|s| s.as_str()), w["special"].as_str(), "{name} {}", g.key);
        }
    }

    for case in f["shortcutCases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let source = parse_source(case["source"].as_str().unwrap());
        let hidden: HashSet<String> = case["hiddenIds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let entries = entries_for_source(source);
        let got = project_home_shortcuts(&entries, source, &hidden);
        let want = case["output"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{name}");
        for (g, w) in got.iter().zip(want.iter()) {
            assert_eq!(g.special.as_str(), w["special"].as_str().unwrap(), "{name}");
            assert_eq!(g.label, w["label"].as_str().unwrap(), "{name}");
            assert_eq!(g.item_key, w["itemKey"].as_str().unwrap(), "{name}");
            assert_eq!(g.direct, w["direct"].as_bool().unwrap(), "{name}");
        }
    }
}

#[test]
fn directory_rows_and_tabs_match() {
    let f = fixture();

    let trees = vec![LibraryDirectoryNode {
        id: "root-music".into(),
        name: "Music".into(),
        path: r"D:\Music".into(),
        root_path: Some(r"D:\Music".into()),
        depth: 0,
        direct_track_count: 0,
        total_track_count: 25,
        ignored: false,
        children: vec![
            LibraryDirectoryNode {
                id: "node-chain-a".into(),
                name: "Lossless".into(),
                path: r"D:\Music\Lossless".into(),
                root_path: Some(r"D:\Music".into()),
                depth: 1,
                direct_track_count: 0,
                total_track_count: 15,
                ignored: false,
                children: vec![LibraryDirectoryNode {
                    id: "node-jazz".into(),
                    name: "Jazz".into(),
                    path: r"D:\Music\Lossless\Jazz".into(),
                    root_path: Some(r"D:\Music".into()),
                    depth: 2,
                    direct_track_count: 5,
                    total_track_count: 15,
                    ignored: false,
                    children: vec![LibraryDirectoryNode {
                        id: "node-jazz-live".into(),
                        name: "Live".into(),
                        path: r"D:\Music\Lossless\Jazz\Live".into(),
                        root_path: Some(r"D:\Music".into()),
                        depth: 3,
                        direct_track_count: 10,
                        total_track_count: 10,
                        ignored: false,
                        children: vec![],
                    }],
                }],
            },
            LibraryDirectoryNode {
                id: "node-rock".into(),
                name: "Rock".into(),
                path: r"D:\Music\Rock".into(),
                root_path: Some(r"D:\Music".into()),
                depth: 1,
                direct_track_count: 10,
                total_track_count: 10,
                ignored: false,
                children: vec![],
            },
            LibraryDirectoryNode {
                id: "node-ignored".into(),
                name: "TempIgnore".into(),
                path: r"D:\Music\TempIgnore".into(),
                root_path: Some(r"D:\Music".into()),
                depth: 1,
                direct_track_count: 0,
                total_track_count: 0,
                ignored: true,
                children: vec![],
            },
        ],
    }];

    let dir_display_items = vec![
        LibraryDirectoryItemInput {
            id: "folder-__all-songs__".into(),
            name: "全部歌曲".into(),
            track_count: Some(25),
            is_virtual: true,
            ..Default::default()
        },
        LibraryDirectoryItemInput {
            id: "f-jazz".into(),
            name: "Jazz".into(),
            path: Some("D:/Music/Lossless/Jazz".into()),
            track_count: Some(5),
            ..Default::default()
        },
        LibraryDirectoryItemInput {
            id: "f-jazz-live".into(),
            name: "Live".into(),
            path: Some("D:/Music/Lossless/Jazz/Live".into()),
            track_count: Some(10),
            ..Default::default()
        },
        LibraryDirectoryItemInput {
            id: "f-rock".into(),
            name: "Rock".into(),
            path: Some("D:/Music/Rock".into()),
            track_count: Some(10),
            ..Default::default()
        },
    ];

    for case in f["directoryCases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let (items, maybe_trees, query, collapsed, selected): (
            Vec<LibraryDirectoryItemInput>,
            Option<&[LibraryDirectoryNode]>,
            &str,
            HashSet<String>,
            HashSet<String>,
        ) = match name {
            "flat-albums" => (
                vec![
                    LibraryDirectoryItemInput {
                        id: "a1".into(),
                        name: "Album A".into(),
                        track_count: Some(9),
                        ..Default::default()
                    },
                    LibraryDirectoryItemInput {
                        id: "a2".into(),
                        name: "Album B".into(),
                        description: Some("Various".into()),
                        ..Default::default()
                    },
                ],
                None,
                "",
                HashSet::new(),
                HashSet::from(["a1".to_string()]),
            ),
            "tree-none-selected" => (
                dir_display_items.clone(),
                Some(&trees),
                "",
                HashSet::new(),
                HashSet::new(),
            ),
            "tree-direct-jazz" => (
                dir_display_items.clone(),
                Some(&trees),
                "",
                HashSet::new(),
                HashSet::from(["f-jazz".to_string()]),
            ),
            "tree-collapsed-and-partial" => (
                dir_display_items.clone(),
                Some(&trees),
                "",
                HashSet::from(["node-jazz".to_string()]),
                HashSet::from(["f-jazz".to_string(), "f-jazz-live".to_string()]),
            ),
            "tree-query-ignored" => (
                vec![dir_display_items[1].clone()],
                Some(&trees),
                "tempignore",
                HashSet::new(),
                HashSet::new(),
            ),
            other => panic!("unexpected case {other}"),
        };

        let (rows, targets) = project_directory_rows(
            &items,
            maybe_trees,
            query,
            &collapsed,
            &selected,
            "已忽略",
            |n| format!("仅本层 {n} 首"),
            |s, t| format!("已选 {s} / {t}"),
            |n| format!("{n} 首"),
        );

        let want_rows = case["output"]["rows"].as_array().unwrap();
        assert_eq!(rows.len(), want_rows.len(), "{name}");
        for (g, w) in rows.iter().zip(want_rows.iter()) {
            assert_eq!(g.key, w["key"].as_str().unwrap(), "{name}");
            assert_eq!(g.label, w["label"].as_str().unwrap(), "{name} {}", g.key);
            assert_eq!(g.detail, w["detail"].as_str().unwrap(), "{name} {}", g.key);
            assert_eq!(g.depth, w["depth"].as_u64().unwrap() as usize, "{name} {}", g.key);
            assert_eq!(g.selection.as_str(), w["selection"].as_str().unwrap(), "{name} {}", g.key);
            assert_eq!(g.selectable, w["selectable"].as_bool().unwrap(), "{name} {}", g.key);
            assert_eq!(g.expandable, w["expandable"].as_bool().unwrap(), "{name} {}", g.key);
            assert_eq!(g.expanded, w["expanded"].as_bool().unwrap(), "{name} {}", g.key);
            assert_eq!(g.node_id.as_deref(), w["nodeId"].as_str(), "{name} {}", g.key);
            assert_eq!(g.ignored, w["ignored"].as_bool().unwrap(), "{name} {}", g.key);
            assert_eq!(g.root_path.as_deref(), w["rootPath"].as_str(), "{name} {}", g.key);
            assert_eq!(g.ignored_path.as_deref(), w["ignoredPath"].as_str(), "{name} {}", g.key);
        }

        let want_targets = case["output"]["targets"].as_object().unwrap();
        assert_eq!(targets.len(), want_targets.len(), "{name} targets len");
        for (k, w) in want_targets {
            let g = targets.get(k).unwrap_or_else(|| panic!("{name} missing target {k}"));
            let want_ids: Vec<String> = w["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            assert_eq!(g.ids, want_ids, "{name} target {k} ids");
            assert_eq!(g.selected, w["selected"].as_bool().unwrap(), "{name} target {k} selected");
        }
    }

    for case in f["selectAllCases"].as_array().unwrap() {
        let got = resolve_select_all_state(
            case["selectedCount"].as_u64().unwrap() as usize,
            case["displayCount"].as_u64().unwrap() as usize,
        );
        assert_eq!(got.as_str(), case["output"].as_str().unwrap());
    }

    let tabs = vec![
        HomeTabInput { key: "folia".into(), disabled_reason: None },
        HomeTabInput { key: "playlist".into(), disabled_reason: Some("not logged in".into()) },
        HomeTabInput { key: "radio".into(), disabled_reason: None },
        HomeTabInput { key: "local".into(), disabled_reason: None },
        HomeTabInput { key: "navidrome".into(), disabled_reason: Some("disabled".into()) },
    ];
    for case in f["cycleTabCases"].as_array().unwrap() {
        let active = case["active"].as_str().unwrap();
        let delta = case["delta"].as_i64().unwrap() as i32;
        let got = if active == "only" {
            let only_tabs = vec![
                HomeTabInput { key: "only".into(), disabled_reason: None },
                HomeTabInput { key: "x".into(), disabled_reason: Some("no".into()) },
            ];
            cycle_home_tab(&only_tabs, active, delta)
        } else {
            cycle_home_tab(&tabs, active, delta)
        };
        assert_eq!(got.as_deref(), case["output"].as_str(), "cycle {active} {delta}");
    }

    let groups = vec![
        HomeGroupViewInput {
            key: "folia".into(),
            label: "Folia".into(),
            active: true,
            has_target: true,
            disabled_reason: None,
        },
        HomeGroupViewInput {
            key: "online".into(),
            label: "Netease".into(),
            active: false,
            has_target: false,
            disabled_reason: Some("offline".into()),
        },
        HomeGroupViewInput {
            key: "local".into(),
            label: "Local".into(),
            active: false,
            has_target: true,
            disabled_reason: None,
        },
    ];
    for case in f["seamGroupCases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let extra = match name {
            "no-extra" => vec![],
            "extra-inactive" => vec![HomeExtraTabInput {
                id: "ext-1".into(),
                label: "Plugin".into(),
                active: false,
            }],
            "extra-active" => vec![HomeExtraTabInput {
                id: "ext-1".into(),
                label: "Plugin".into(),
                active: true,
            }],
            other => panic!("unexpected {other}"),
        };
        let got = project_home_seam_groups(&groups, &extra);
        let want = case["output"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{name}");
        for (g, w) in got.iter().zip(want.iter()) {
            assert_eq!(g.key, w["key"].as_str().unwrap(), "{name}");
            assert_eq!(g.label, w["label"].as_str().unwrap(), "{name}");
            assert_eq!(g.active, w["active"].as_bool().unwrap(), "{name}");
            assert_eq!(g.disabled, w["disabled"].as_bool().unwrap(), "{name}");
            assert_eq!(g.title.as_deref(), w["title"].as_str(), "{name}");
        }
    }

    for case in f["cycleSeamTabCases"].as_array().unwrap() {
        let active = case["active"].as_str().unwrap();
        let delta = case["delta"].as_i64().unwrap() as i32;
        let extra: Vec<HomeExtraTabInput> = case["extraTabs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| HomeExtraTabInput {
                id: e["id"].as_str().unwrap().to_string(),
                label: String::new(),
                active: e["active"].as_bool().unwrap(),
            })
            .collect();
        let got = cycle_home_seam_tab(&tabs, active, &extra, delta);
        assert_eq!(got.as_deref(), case["output"].as_str());
    }
}
