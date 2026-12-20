//! URL-background store actions (`backgrounds/url/settings.ts`) and the settings card's
//! local add/edit draft state.

use std::sync::atomic::{AtomicU64, Ordering};

use folia_visualizer::url_background::{self, UrlBackgroundItem};

use crate::state::AppState;

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

fn base36_six(mut value: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = [b'0'; 6];
    for slot in out.iter_mut().rev() {
        *slot = DIGITS[(value % 36) as usize];
        value /= 36;
    }
    String::from_utf8(out.to_vec()).unwrap()
}

/// `url-bg-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`; the random half is
/// unobservable entropy, represented here by time/process/counter bits in the same six base36 chars.
pub fn generate_url_background_id() -> String {
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis()).unwrap_or(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.subsec_nanos() as u64).unwrap_or(0);
    let counter = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let bits = nanos ^ ((std::process::id() as u64) << 20) ^ counter.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    format!("url-bg-{now_ms}-{}", base36_six(bits))
}

fn sanitize_fields(id: &str, url: &str, note: &str) -> Option<UrlBackgroundItem> {
    let id = id.trim();
    let url = url_background::normalize_url(url)?;
    if id.is_empty() {
        return None;
    }
    let note = note.trim();
    Some(UrlBackgroundItem {
        id: id.to_owned(),
        note: if note.is_empty() { url.clone() } else { note.to_owned() },
        url,
    })
}

impl AppState {
    pub fn url_background_list(&self) -> Vec<UrlBackgroundItem> {
        url_background::read_list(self.settings.visualizer.tables.get(url_background::LIST_KEY))
    }

    pub fn url_background_selected_id(&self) -> Option<String> {
        url_background::read_selected(self.settings.visualizer.tables.get(url_background::SELECTED_KEY))
    }

    fn persist_url_backgrounds(&mut self, items: &[UrlBackgroundItem], selected: Option<&str>) {
        self.settings.visualizer.tables.insert(url_background::LIST_KEY.to_owned(), url_background::write_list(items));
        if let Some(selected) = selected {
            self.settings.visualizer.tables.insert(url_background::SELECTED_KEY.to_owned(), toml::Value::String(selected.to_owned()));
        } else {
            self.settings.visualizer.tables.remove(url_background::SELECTED_KEY);
        }
        self.settings.save_visualizer();
    }

    /// `handleSetUrlBackgroundSelectedId`.
    pub fn select_url_background(&mut self, id: Option<&str>) {
        let items = self.url_background_list();
        self.persist_url_backgrounds(&items, id);
    }

    /// `handleSetUrlBackgroundList`: sanitize, then keep the selected id only while it still exists.
    pub fn set_url_background_list(&mut self, items: Vec<UrlBackgroundItem>) {
        let next = url_background::sanitize_list(items);
        let selected = self.url_background_selected_id().filter(|id| next.iter().any(|item| &item.id == id));
        self.persist_url_backgrounds(&next, selected.as_deref());
    }

    /// `handleDeleteUrlBackgroundItem`: deleting the selection selects the first remaining entry,
    /// or removes the key when the list becomes empty.
    pub fn delete_url_background(&mut self, id: &str) {
        let next: Vec<_> = self.url_background_list().into_iter().filter(|item| item.id != id).collect();
        let selected = self.url_background_selected_id();
        let next_selected = if selected.as_deref() == Some(id) {
            next.first().map(|item| item.id.clone())
        } else {
            selected
        };
        self.persist_url_backgrounds(&next, next_selected.as_deref());
    }

    pub fn reset_url_background_draft(&mut self) {
        self.url_bg_adding = false;
        self.url_bg_editing = None;
        self.url_bg_draft_url = rune::TextEdit::default();
        self.url_bg_draft_note = rune::TextEdit::default();
    }

    pub fn start_url_background_add(&mut self) {
        self.url_bg_editing = None;
        self.url_bg_draft_url = rune::TextEdit::default();
        self.url_bg_draft_note = rune::TextEdit::default();
        self.url_bg_adding = true;
    }

    pub fn start_url_background_edit(&mut self, id: &str) {
        let Some(item) = self.url_background_list().into_iter().find(|item| item.id == id) else { return };
        self.url_bg_adding = false;
        self.url_bg_editing = Some(item.id);
        self.url_bg_draft_url = rune::TextEdit::new(item.url);
        self.url_bg_draft_note = rune::TextEdit::new(item.note);
    }

    /// The settings card's save action. Invalid/blank URLs are a no-op exactly like upstream's
    /// disabled/sanitized path; valid additions are appended and immediately selected.
    pub fn save_url_background_draft(&mut self) {
        let draft_url = self.url_bg_draft_url.text.clone();
        let draft_note = self.url_bg_draft_note.text.clone();
        if self.url_bg_adding {
            let id = generate_url_background_id();
            let Some(item) = sanitize_fields(&id, &draft_url, &draft_note) else { return };
            let mut items = self.url_background_list();
            items.push(item.clone());
            self.persist_url_backgrounds(&items, Some(&item.id));
            self.reset_url_background_draft();
        } else if let Some(id) = self.url_bg_editing.clone() {
            let mut items = self.url_background_list();
            let Some(index) = items.iter().position(|item| item.id == id) else {
                self.reset_url_background_draft();
                return;
            };
            let Some(next) = sanitize_fields(&id, &draft_url, &draft_note) else { return };
            items[index] = next;
            let selected = self.url_background_selected_id();
            self.persist_url_backgrounds(&items, selected.as_deref());
            self.reset_url_background_draft();
        }
    }
}
