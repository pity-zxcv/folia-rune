//! Fixture comparison — bravais keyboard/back/shift/removal rules.

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisKeysFixture.json")).expect("fixture json")
}

fn input_of(row: &serde_json::Value) -> BravaisKeyInput<'_> {
    BravaisKeyInput {
        key: row["key"].as_str().unwrap_or(""),
        shift_key: row["shiftKey"].as_bool().unwrap_or(false),
        alt_key: row["altKey"].as_bool().unwrap_or(false),
        ctrl_key: row["ctrlKey"].as_bool().unwrap_or(false),
        meta_key: row["metaKey"].as_bool().unwrap_or(false),
        repeat: row["repeat"].as_bool().unwrap_or(false),
    }
}

fn key_action_matches(got: &Option<BravaisKeyAction>, expected: &serde_json::Value) -> bool {
    if expected.is_null() {
        return got.is_none();
    }
    let ty = expected["type"].as_str().unwrap();
    match (ty, got) {
        ("move", Some(BravaisKeyAction::Move { direction })) => direction == expected["direction"].as_str().unwrap(),
        ("enter", Some(BravaisKeyAction::Enter)) => true,
        ("enqueue", Some(BravaisKeyAction::Enqueue)) => true,
        ("open-album", Some(BravaisKeyAction::OpenAlbum)) => true,
        ("open-artist", Some(BravaisKeyAction::OpenArtist)) => true,
        ("escape", Some(BravaisKeyAction::Escape)) => true,
        ("first", Some(BravaisKeyAction::First)) => true,
        ("last", Some(BravaisKeyAction::Last)) => true,
        ("page", Some(BravaisKeyAction::Page { direction })) => *direction == expected["direction"].as_i64().unwrap() as i32,
        ("tab", Some(BravaisKeyAction::Tab { backwards })) => *backwards == expected["backwards"].as_bool().unwrap(),
        _ => false,
    }
}

#[test]
fn keys_match() {
    let f = fixture();
    let mut checked = 0;
    for row in f["keys"].as_array().unwrap() {
        let input = input_of(row);
        let got = resolve_bravais_key(&input);
        assert!(
            key_action_matches(&got, &row["action"]),
            "key {} shift={} alt={} ctrl={} meta={} repeat={}: got {got:?} want {}",
            input.key, input.shift_key, input.alt_key, input.ctrl_key, input.meta_key, input.repeat, row["action"],
        );
        checked += 1;
    }
    assert_eq!(checked, 336, "matrix coverage");
}

#[test]
fn escape_ladder_matches() {
    for row in fixture()["escape"].as_array().unwrap() {
        let input = EscapeStepInput {
            has_form: row["hasForm"].as_bool().unwrap(),
            has_focus_card: row["hasFocusCard"].as_bool().unwrap(),
            has_keyboard_focus: row["hasKeyboardFocus"].as_bool().unwrap(),
            has_panel: row["hasPanel"].as_bool().unwrap(),
            has_view_mode: row["hasViewMode"].as_bool().unwrap(),
            has_query: row["hasQuery"].as_bool().unwrap(),
            can_go_back: row["canGoBack"].as_bool().unwrap(),
        };
        let got = resolve_escape_step(&input);
        let expected = row["result"].as_str();
        let matches = match (expected, got) {
            (None, None) => true,
            (Some("form"), Some(EscapeStep::Form)) => true,
            (Some("focus-card"), Some(EscapeStep::FocusCard)) => true,
            (Some("keyboard-focus"), Some(EscapeStep::KeyboardFocus)) => true,
            (Some("panel"), Some(EscapeStep::Panel)) => true,
            (Some("view"), Some(EscapeStep::View)) => true,
            (Some("query"), Some(EscapeStep::Query)) => true,
            (Some("back"), Some(EscapeStep::Back)) => true,
            _ => false,
        };
        assert!(matches, "escape {row}");
    }
}

#[test]
fn typing_keys_match() {
    for row in fixture()["typing"].as_array().unwrap() {
        let input = input_of(&row["input"]);
        let bare = resolve_bravais_typing_key(&input, &[]);
        let expected_bare = row["bare"].as_str();
        assert_eq!(
            bare.map(|k| if k == TypingKey::Char { "char" } else { "ime" }),
            expected_bare,
            "bare typing {}",
            row["input"]["key"].as_str().unwrap_or(""),
        );
        let reserved = resolve_bravais_typing_key(&input, &["/"]);
        let expected_reserved = row["reservedSlash"].as_str();
        assert_eq!(
            reserved.map(|k| if k == TypingKey::Char { "char" } else { "ime" }),
            expected_reserved,
            "reserved typing",
        );
    }
}

#[test]
fn back_steps_match() {
    for row in fixture()["back"].as_array().unwrap() {
        let got = resolve_bravais_back_step(
            row["hasPanel"].as_bool().unwrap(),
            row["hasForm"].as_bool().unwrap(),
            row["canLeaveLayer"].as_bool().unwrap(),
            row["hasPlayer"].as_bool().unwrap(),
        );
        let expected = row["result"].as_str();
        let matches = match (expected, got) {
            (None, None) => true,
            (Some("panel"), Some(BackStep::Panel)) => true,
            (Some("form"), Some(BackStep::Form)) => true,
            (Some("layer"), Some(BackStep::Layer)) => true,
            (Some("player"), Some(BackStep::Player)) => true,
            _ => false,
        };
        assert!(matches, "back {row}");
    }
}

#[test]
fn shift_kinds_match() {
    let f = fixture();
    for row in f["shift"].as_array().unwrap() {
        let got = resolve_shift_kind(
            row["fromDepth"].as_i64().unwrap() as i32,
            row["toDepth"].as_i64().unwrap() as i32,
            row["fromOrigin"].as_str(),
            row["toOrigin"].as_str(),
        );
        let name = match got {
            ShiftKind::Push => "push",
            ShiftKind::Back => "back",
            ShiftKind::Replace => "replace",
            ShiftKind::Enter => "enter",
            ShiftKind::Exit => "exit",
        };
        assert_eq!(name, row["result"].as_str().unwrap(), "shift {row}");
    }
    for row in f["layerMatch"].as_array().unwrap() {
        let trail: Vec<(String, String)> = row["trail"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["key"].as_str().unwrap().to_string(), c["name"].as_str().unwrap().to_string()))
            .collect();
        let got = layer_matches_navigation(
            row["surface"].as_str().unwrap() == "home",
            row["key"].as_str().unwrap(),
            row["depth"].as_i64().unwrap() as i32,
            Some(&trail),
        );
        assert_eq!(got, row["result"].as_bool().unwrap(), "layerMatch {row}");
    }
    for row in f["isSource"].as_array().unwrap() {
        assert_eq!(is_source_origin(row["o"].as_str()), row["result"].as_bool().unwrap());
    }
}

#[test]
fn removal_matches() {
    let f = fixture();
    assert_eq!(MAX_REMOVED_ENTRIES, f["maxRemoved"].as_u64().unwrap() as usize);
    for row in f["removal"].as_array().unwrap() {
        let before: Vec<String> = row["before"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
        let after: Vec<String> = row["after"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
        let got = detect_removed_entries(&before, &after);
        let label = row["label"].as_str().unwrap();
        match &row["result"] {
            serde_json::Value::Null => assert!(got.is_none(), "{label} should be null"),
            keys => {
                let expected: Vec<String> = keys.as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
                let Some(got) = got else { panic!("{label} should detect removal") };
                let mut sorted: Vec<String> = got.into_iter().collect();
                sorted.sort();
                assert_eq!(sorted, expected, "{label}");
            }
        }
    }
}
