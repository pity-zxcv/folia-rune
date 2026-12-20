use folia_app_rune::settings::AppSettings;
use folia_app_rune::state::AppState;
use folia_shell_rune::shared::ShellShared;
use folia_visualizer::url_background::{LIST_KEY, SELECTED_KEY, UrlBackgroundItem, write_list};

fn state() -> AppState {
    AppState::with_settings(ShellShared::new(), AppSettings::in_memory())
}

fn add(state: &mut AppState, url: &str, note: &str) {
    state.start_url_background_add();
    state.url_bg_draft_url = rune::TextEdit::new(url.to_owned());
    state.url_bg_draft_note = rune::TextEdit::new(note.to_owned());
    state.save_url_background_draft();
}

#[test]
fn add_validates_selects_and_resets_like_upstream_card() {
    let mut state = state();
    add(&mut state, "file:///C:/art/a.png", "Local");
    assert!(state.url_background_list().is_empty());
    assert!(state.url_bg_adding, "invalid save leaves the upstream draft open");

    state.url_bg_draft_url = rune::TextEdit::new("example.com/a b".to_owned());
    state.url_bg_draft_note = rune::TextEdit::new("  Example  ".to_owned());
    state.save_url_background_draft();
    let items = state.url_background_list();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].url, "https://example.com/a%20b");
    assert_eq!(items[0].note, "Example");
    assert!(items[0].id.starts_with("url-bg-"));
    assert_eq!(state.url_background_selected_id(), Some(items[0].id.clone()));
    assert!(!state.url_bg_adding);
    assert!(state.url_bg_draft_url.text.is_empty());
}

#[test]
fn edit_uses_url_as_blank_note_and_delete_selects_first_remaining() {
    let mut state = state();
    add(&mut state, "one.example", "One");
    add(&mut state, "two.example", "Two");
    let items = state.url_background_list();
    let first = items[0].id.clone();
    let second = items[1].id.clone();
    assert_eq!(state.url_background_selected_id(), Some(second.clone()));

    state.start_url_background_edit(&first);
    assert_eq!(state.url_bg_draft_url.text, "https://one.example/");
    state.url_bg_draft_note = rune::TextEdit::new("   ".to_owned());
    state.save_url_background_draft();
    assert_eq!(state.url_background_list()[0].note, "https://one.example/");

    state.delete_url_background(&second);
    assert_eq!(state.url_background_selected_id(), Some(first.clone()));
    state.delete_url_background(&first);
    assert!(state.url_background_list().is_empty());
    assert_eq!(state.url_background_selected_id(), None);
    assert!(!state.settings.visualizer.tables.contains_key(SELECTED_KEY));
}

#[test]
fn replacing_the_list_drops_a_missing_selection_but_keeps_an_existing_one() {
    let mut state = state();
    let keep = UrlBackgroundItem { id: "keep".into(), url: "https://keep.example/".into(), note: "Keep".into() };
    state.settings.visualizer.tables.insert(LIST_KEY.into(), write_list(&[keep.clone()]));
    state.settings.visualizer.tables.insert(SELECTED_KEY.into(), toml::Value::String("keep".into()));

    state.set_url_background_list(vec![keep.clone()]);
    assert_eq!(state.url_background_selected_id(), Some("keep".into()));

    let other = UrlBackgroundItem { id: "other".into(), url: "https://other.example/".into(), note: "Other".into() };
    state.set_url_background_list(vec![other]);
    assert_eq!(state.url_background_selected_id(), None);
}


#[test]
fn url_background_actions_persist_through_visualizer_toml() {
    let dir = std::env::temp_dir().join(format!("folia-url-bg-persist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let settings = AppSettings::load(folia_store::Store::at(&dir));
    let mut state = AppState::with_settings(ShellShared::new(), settings);
    add(&mut state, "example.com/persist", "Persist");
    let id = state.url_background_list()[0].id.clone();

    let reloaded = AppSettings::load(folia_store::Store::at(&dir));
    let items = folia_visualizer::url_background::read_list(reloaded.visualizer.tables.get(LIST_KEY));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].url, "https://example.com/persist");
    assert_eq!(items[0].id, id);
    assert_eq!(
        folia_visualizer::url_background::read_selected(reloaded.visualizer.tables.get(SELECTED_KEY)),
        Some(id)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
