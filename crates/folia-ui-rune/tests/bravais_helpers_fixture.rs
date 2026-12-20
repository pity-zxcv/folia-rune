use folia_ui_rune::bravais::{
    BravaisDeleteSession, BravaisFormEvent, BravaisFormState, BravaisKeyInput,
    BravaisPlaylistScope, BravaisQuickCandidate, BravaisSeamRowWidths, BravaisSeamTab,
    abbreviate_seam_tab_label, abbreviate_seam_tab_labels, available_local_tab_label,
    enter_delete_session, exit_delete_session, hidden_delete_keys, parse_bravais_playing_card,
    pick_quick_cells, plan_quick_cells, quick_priority, quick_slots_for_width,
    redo_delete_session, reduce_bravais_form, remove_in_delete_session,
    resolve_bravais_home_key, resolve_seam_row_fit, resolve_seam_tabs_fit, settle_delete_batch,
    should_toggle_seam_from_title, undo_delete_session, BRAVAIS_SEAM_TITLE_DRAG_PX,
};
use serde_json::Value;

fn fixture() -> Value {
    let raw = include_str!("bravaisHelpersFixture.json");
    serde_json::from_str(raw).expect("valid json")
}

#[test]
fn quick_cells_tab_labels_and_title_click_match() {
    let f = fixture();
    assert_eq!(BRAVAIS_SEAM_TITLE_DRAG_PX, f["dragPx"].as_f64().unwrap());

    for c in f["quickPriorityCases"].as_array().unwrap() {
        let id = c["id"].as_str().unwrap();
        assert_eq!(quick_priority(id), c["output"].as_f64(), "priority {id}");
    }

    let candidates: Vec<BravaisQuickCandidate> = [
        "delete",
        "rename",
        "add-to-playlist",
        "reload",
        "resync-folder",
        "save-to-folia",
    ]
    .iter()
    .map(|&id| BravaisQuickCandidate {
        id: id.to_string(),
        priority: quick_priority(id),
    })
    .collect();

    for c in f["quickPickCases"].as_array().unwrap() {
        let count = c["count"].as_i64().unwrap() as isize;
        let (promoted, rest) = pick_quick_cells(&candidates, count);
        let want_p: Vec<&str> = c["output"]["promoted"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_str().unwrap())
            .collect();
        let want_r: Vec<&str> = c["output"]["rest"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_str().unwrap())
            .collect();
        let got_p: Vec<&str> = promoted.iter().map(|v| v.id.as_str()).collect();
        let got_r: Vec<&str> = rest.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(got_p, want_p, "pick promoted {count}");
        assert_eq!(got_r, want_r, "pick rest {count}");
    }

    for c in f["quickPlanCases"].as_array().unwrap() {
        let items: Vec<BravaisQuickCandidate> = c["itemIds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let id = v.as_str().unwrap();
                BravaisQuickCandidate {
                    id: id.to_string(),
                    priority: quick_priority(id),
                }
            })
            .collect();
        let slots = c["slots"].as_u64().map(|v| v as usize);
        let fixed = c["fixed"].as_u64().unwrap() as usize;
        let extra = c["extraMenu"].as_bool().unwrap();
        let got = plan_quick_cells(&items, slots, fixed, extra);
        let want_p: Vec<&str> = c["output"]["promoted"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_str().unwrap())
            .collect();
        let want_r: Vec<&str> = c["output"]["rest"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            got.promoted.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
            want_p
        );
        assert_eq!(
            got.rest.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
            want_r
        );
        assert_eq!(got.more, c["output"]["more"].as_bool().unwrap());
    }

    for c in f["quickSlotWidthCases"].as_array().unwrap() {
        let got = quick_slots_for_width(
            c["w"].as_f64().unwrap(),
            c["cell"].as_f64().unwrap(),
            c["gap"].as_f64().unwrap(),
        );
        assert_eq!(got, c["output"].as_u64().unwrap() as usize);
    }

    for c in f["tabLabelSingleCases"].as_array().unwrap() {
        let got = abbreviate_seam_tab_label(
            c["label"].as_str().unwrap(),
            c["length"].as_u64().unwrap() as usize,
        );
        assert_eq!(got, c["output"].as_str().unwrap());
    }

    for c in f["tabLabelGroupCases"].as_array().unwrap() {
        let labels: Vec<&str> = c["labels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let got = abbreviate_seam_tab_labels(&labels);
        let want: Vec<String> = c["output"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, want, "tab labels {:?}", labels);
    }

    for c in f["titleClickCases"].as_array().unwrap() {
        let inp = &c["input"];
        let down = inp["down"]
            .as_object()
            .map(|o| (o["x"].as_f64().unwrap(), o["y"].as_f64().unwrap()));
        let at = (
            inp["at"]["x"].as_f64().unwrap(),
            inp["at"]["y"].as_f64().unwrap(),
        );
        let got = should_toggle_seam_from_title(
            inp["detail"].as_i64().unwrap() as i32,
            down,
            at,
            inp["hasSelection"].as_bool().unwrap(),
        );
        assert_eq!(got, c["output"].as_bool().unwrap());
    }
}

#[test]
fn form_delete_keys_playing_card_and_seam_fit_match() {
    let f = fixture();

    // form trace
    let events = vec![
        BravaisFormEvent::OpenRename {
            initial: "Old Name".into(),
        },
        BravaisFormEvent::Result {
            ok: false,
            busy: true,
            message: None,
            error_text: None,
        },
        BravaisFormEvent::Result {
            ok: false,
            busy: false,
            message: Some("boom".into()),
            error_text: Some("Renamed failed".into()),
        },
        BravaisFormEvent::Result {
            ok: true,
            busy: false,
            message: None,
            error_text: None,
        },
        BravaisFormEvent::OpenDelete,
        BravaisFormEvent::Result {
            ok: false,
            busy: false,
            message: Some("denied".into()),
            error_text: None,
        },
        BravaisFormEvent::Cancel,
        BravaisFormEvent::OpenPick {
            scope: BravaisPlaylistScope::Entry("e1".into()),
        },
        BravaisFormEvent::StartCreate,
        BravaisFormEvent::Cancel,
        BravaisFormEvent::Cancel,
        BravaisFormEvent::OpenDailyStyle,
        BravaisFormEvent::StartCreate,
        BravaisFormEvent::Cancel,
    ];
    let mut state: Option<BravaisFormState> = None;
    let want_trace = f["formTrace"].as_array().unwrap();
    assert_eq!(events.len(), want_trace.len());
    for (idx, (ev, w)) in events.into_iter().zip(want_trace.iter()).enumerate() {
        state = reduce_bravais_form(state, ev);
        match (&state, w.is_null()) {
            (None, true) => {}
            (Some(BravaisFormState::Rename { initial, error }), false) => {
                assert_eq!(w["kind"].as_str(), Some("rename"), "step {idx}");
                assert_eq!(initial, w["initial"].as_str().unwrap(), "step {idx}");
                assert_eq!(error.as_deref(), w["error"].as_str(), "step {idx}");
            }
            (Some(BravaisFormState::ConfirmDelete { error }), false) => {
                assert_eq!(w["kind"].as_str(), Some("confirm-delete"), "step {idx}");
                assert_eq!(error.as_deref(), w["error"].as_str(), "step {idx}");
            }
            (
                Some(BravaisFormState::PickPlaylist {
                    scope,
                    creating,
                    error,
                }),
                false,
            ) => {
                assert_eq!(w["kind"].as_str(), Some("pick-playlist"), "step {idx}");
                assert_eq!(*creating, w["creating"].as_bool().unwrap(), "step {idx}");
                assert_eq!(error.as_deref(), w["error"].as_str(), "step {idx}");
                match scope {
                    BravaisPlaylistScope::Entry(k) => {
                        assert_eq!(w["scope"]["kind"].as_str(), Some("entry"));
                        assert_eq!(k, w["scope"]["entryKey"].as_str().unwrap());
                    }
                    BravaisPlaylistScope::Collection => {
                        assert_eq!(w["scope"]["kind"].as_str(), Some("collection"));
                    }
                }
            }
            (Some(BravaisFormState::PickDailyStyle { error }), false) => {
                assert_eq!(w["kind"].as_str(), Some("pick-daily-style"), "step {idx}");
                assert_eq!(error.as_deref(), w["error"].as_str(), "step {idx}");
            }
            other => panic!("step {idx} mismatch: {other:?} vs {w}"),
        }
    }

    // available local tab label
    for c in f["localTabCases"].as_array().unwrap() {
        let tabs: Vec<BravaisSeamTab> = c["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| BravaisSeamTab {
                key: t["key"].as_str().unwrap().to_string(),
                label: t["label"].as_str().unwrap().to_string(),
                active: t["active"].as_bool().unwrap(),
                disabled: t["disabled"].as_bool().unwrap(),
                title: None,
            })
            .collect();
        assert_eq!(
            available_local_tab_label(&tabs).as_deref(),
            c["output"].as_str()
        );
    }

    // delete session
    let ds_fix = &f["deleteSession"];
    let mut ds = BravaisDeleteSession::default();
    ds = remove_in_delete_session(&ds, "ignored");
    assert_eq!(ds.active, ds_fix["dsStep0"]["active"].as_bool().unwrap());
    assert!(hidden_delete_keys(&ds).is_empty());

    ds = enter_delete_session(&ds, true);
    ds = remove_in_delete_session(&ds, "k1");
    ds = remove_in_delete_session(&ds, "k2");
    ds = remove_in_delete_session(&ds, "k1");
    assert_eq!(ds.removed, vec!["k1", "k2"]);
    assert!(ds.panel_was_open);

    ds = undo_delete_session(&ds);
    assert_eq!(ds.removed, vec!["k1"]);
    assert_eq!(ds.undone, vec!["k2"]);

    ds = redo_delete_session(&ds);
    assert_eq!(ds.removed, vec!["k1", "k2"]);
    assert!(ds.undone.is_empty());

    let (ds_after_exit, batch) = exit_delete_session(&ds);
    ds = ds_after_exit;
    assert!(!ds.active);
    assert_eq!(batch, vec!["k1", "k2"]);
    assert_eq!(ds.committing.len(), 1);

    ds = enter_delete_session(&ds, false);
    ds = remove_in_delete_session(&ds, "k2");
    ds = remove_in_delete_session(&ds, "k3");
    assert_eq!(ds.removed, vec!["k3"]);

    ds = settle_delete_batch(&ds, &batch);
    assert_eq!(ds.removed, vec!["k3"]);
    assert!(ds.committing.is_empty());

    // home keys
    for c in f["homeKeyCases"].as_array().unwrap() {
        let inp = &c["input"];
        let got = resolve_bravais_home_key(&BravaisKeyInput {
            key: inp["key"].as_str().unwrap(),
            shift_key: inp["shiftKey"].as_bool().unwrap(),
            alt_key: inp["altKey"].as_bool().unwrap(),
            ctrl_key: inp["ctrlKey"].as_bool().unwrap(),
            meta_key: inp["metaKey"].as_bool().unwrap(),
            repeat: inp["repeat"].as_bool().unwrap(),
        });
        let got_json = serde_json::to_value(&got).unwrap();
        assert_eq!(got_json, c["output"], "home key {:?}", inp);
    }

    // playing card parser
    for c in f["playingCardCases"].as_array().unwrap() {
        let got = c["raw"].as_str().and_then(parse_bravais_playing_card);
        match (&got, c["output"].is_null()) {
            (None, true) => {}
            (Some(pc), false) => {
                assert_eq!(pc.layer_key, c["output"]["layerKey"].as_str().unwrap());
                assert_eq!(pc.entry_key, c["output"]["entryKey"].as_str().unwrap());
            }
            other => panic!("playing card mismatch: {other:?}"),
        }
    }

    // tabs fit
    for c in f["tabsFitCases"].as_array().unwrap() {
        let inp = &c["input"];
        let heights: Vec<f64> = inp["pageHeights"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        let got = resolve_seam_tabs_fit(
            inp["available"].as_f64().unwrap(),
            inp["pad"].as_f64().unwrap(),
            inp["titledHead"].as_f64().unwrap(),
            inp["bareHead"].as_f64().unwrap(),
            inp["withShortcuts"].as_f64().unwrap(),
            inp["withoutShortcuts"].as_f64().unwrap(),
            &heights,
        );
        let w = &c["output"];
        assert_eq!(got.level.as_str(), w["level"].as_str().unwrap());
        assert_eq!(got.shortcuts, w["shortcuts"].as_bool().unwrap());
        assert_eq!(got.page_rows, w["pageRows"].as_u64().unwrap() as usize);
    }

    // row fit
    for c in f["rowFitCases"].as_array().unwrap() {
        let inp = &c["input"];
        let widths: Vec<f64> = inp["pageWidths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        let got = resolve_seam_row_fit(
            inp["available"].as_f64().unwrap(),
            inp["extras"].as_f64().unwrap(),
            BravaisSeamRowWidths {
                titled: inp["nav"]["titled"].as_f64().unwrap(),
                untitled: inp["nav"]["untitled"].as_f64().unwrap(),
                no_shortcuts: inp["nav"]["noShortcuts"].as_f64().unwrap(),
                short: inp["nav"]["short"].as_f64().unwrap(),
            },
            inp["account"]["full"].as_f64().unwrap(),
            inp["account"]["compact"].as_f64().unwrap(),
            &widths,
        );
        let w = &c["output"];
        assert_eq!(got.level.as_str(), w["level"].as_str().unwrap());
        assert_eq!(got.shortcuts, w["shortcuts"].as_bool().unwrap());
        assert_eq!(got.account_compact, w["accountCompact"].as_bool().unwrap());
        assert_eq!(got.page_rows, w["pageRows"].as_u64().unwrap() as usize);
        assert_eq!(got.overflowing, w["overflowing"].as_bool().unwrap());
    }
}
