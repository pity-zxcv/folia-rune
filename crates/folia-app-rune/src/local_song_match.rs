//! Local song metadata match/edit dialog: the host surface for upstream
//! `LocalSongMetadataMatchDialog` / local-library-entity editing. It edits the
//! playing local song's title/artist/album, offers restore-to-file metadata and
//! queues the online metadata fill for the same track.

use rune::{Color, El, TextStyle, col, el, row, text, Tx};

use crate::state::AppState;

#[derive(Clone, Debug)]
pub struct LocalSongMatchState {
    pub track_id: i64,
    pub heading: String,
    pub title: rune::TextEdit,
    pub artist: rune::TextEdit,
    pub album: rune::TextEdit,
    pub source: String,
    pub error: Option<String>,
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

impl AppState {
    /// Open the local-song match dialog for the playing local track.
    pub fn open_local_song_match_dialog(&mut self) -> bool {
        let Some(track) = self.playback.current().filter(|track| track.online.is_none()).cloned() else { return false };
        let Some(library_track) = self.library_tracks.iter().find(|row| row.id == track.id).cloned() else { return false };
        self.local_song_match = Some(LocalSongMatchState {
            track_id: library_track.id,
            heading: format!("{} — {}", library_track.title, library_track.artist.clone().unwrap_or_default()),
            title: rune::TextEdit::new(library_track.title),
            artist: rune::TextEdit::new(library_track.artist.clone().unwrap_or_default()),
            album: rune::TextEdit::new(library_track.album.clone().unwrap_or_default()),
            source: "Manual edit".to_owned(),
            error: None,
        });
        true
    }

    pub fn close_local_song_match_dialog(&mut self) {
        self.local_song_match = None;
    }

    pub fn apply_local_song_match_dialog(&mut self) -> bool {
        let Some(dialog) = self.local_song_match.clone() else { return false };
        let Some(db) = self.library_db.clone() else { return false };
        let title = dialog.title.text.trim().to_owned();
        if title.is_empty() {
            if let Some(current) = self.local_song_match.as_mut() {
                current.error = Some("Title cannot be empty".to_owned());
            }
            return false;
        }
        let artist = Some(dialog.artist.text.trim().to_owned()).filter(|text| !text.is_empty());
        let album = Some(dialog.album.text.trim().to_owned()).filter(|text| !text.is_empty());
        let Ok(mut library) = folia_library::Library::open(&db) else { return false };
        match library.edit_local_song_metadata(dialog.track_id, &title, artist.as_deref(), album.as_deref()) {
            Ok(_) => {
                crate::library_host::refresh_library_from_db(self);
                self.library_rebuild_groups();
                self.library_apply_layer();
                self.close_local_song_match_dialog();
                self.status_messages.set_message(Some(folia_store::StatusMessage::new("success", "Saved the local song metadata")));
                true
            }
            Err(error) => {
                if let Some(current) = self.local_song_match.as_mut() {
                    current.error = Some(error.to_string());
                }
                false
            }
        }
    }

    /// Restore this song to the tags imported from the file.
    pub fn restore_local_song_match_dialog(&mut self) -> bool {
        let Some(track_id) = self.local_song_match.as_ref().map(|dialog| dialog.track_id) else { return false };
        let Some(db) = self.library_db.clone() else { return false };
        let Ok(mut library) = folia_library::Library::open(&db) else { return false };
        if !matches!(library.restore_imported_metadata(track_id), Ok(true)) {
            return false;
        }
        crate::library_host::refresh_library_from_db(self);
        self.library_rebuild_groups();
        self.library_apply_layer();
        if let Some(track) = self.library_tracks.iter().find(|track| track.id == track_id).cloned()
            && let Some(dialog) = self.local_song_match.as_mut()
        {
            dialog.title = rune::TextEdit::new(track.title.clone());
            dialog.artist = rune::TextEdit::new(track.artist.clone().unwrap_or_default());
            dialog.album = rune::TextEdit::new(track.album.clone().unwrap_or_default());
            dialog.error = None;
        }
        self.status_messages.set_message(Some(folia_store::StatusMessage::new("success", "Restored the file metadata")));
        true
    }

    pub fn queue_local_song_match_fill(&mut self) -> usize {
        let Some(track_id) = self.local_song_match.as_ref().map(|dialog| dialog.track_id) else { return 0 };
        let count = self.start_local_metadata_fill_for_songs(&[track_id]);
        if let Some(dialog) = self.local_song_match.as_mut() {
            dialog.source = if count > 0 { "Online match queued".to_owned() } else { "Nothing missing to fill".to_owned() };
        }
        count
    }
}

pub fn local_song_match_overlay(s: &AppState) -> Option<El> {
    let dialog = s.local_song_match.as_ref()?;
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 0.95);
    let field = |key: &'static str, label: &'static str, edit: &rune::TextEdit, index: usize| {
        col().w_full().gap(2.0)
            .child(text(label.to_owned()).font(TextStyle::new(10.5, 500.0)).color(faint))
            .child(
                rune::text_input(edit, TextStyle::new(12.5, 400.0))
                    .key(key)
                    .single_line()
                    .h(28.0)
                    .w_full()
                    .padding(6.0)
                    .color(ink)
                    .on_edit(move |st: &mut AppState| {
                        let current = st.local_song_match.as_mut();
                        match index {
                            0 => &mut current.expect("local song dialog").title,
                            1 => &mut current.expect("local song dialog").artist,
                            _ => &mut current.expect("local song dialog").album,
                        }
                    }),
            )
    };
    let mut panel = col().key("local_song_match_dialog").w(560.0).padding(16.0).radius(14.0).gap(8.0)
        .fill(srgba(0x111118, 0.98))
        .border(1.0, srgba(0xffffff, 0.10))
        .child(text("Match local song metadata".to_owned()).font(TextStyle::new(16.0, 700.0)).color(ink))
        .child(text(dialog.heading.clone()).font(TextStyle::new(11.5, 400.0)).color(faint))
        .child(field("local_song_match_title", "Title", &dialog.title, 0))
        .child(field("local_song_match_artist", "Artist", &dialog.artist, 1))
        .child(field("local_song_match_album", "Album", &dialog.album, 2))
        .child(text(format!("Source: {}", dialog.source)).font(TextStyle::new(11.0, 400.0)).color(faint));
    if let Some(error) = dialog.error.as_ref() {
        panel = panel.child(text(error.clone()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xff8f8f, 0.95)));
    }
    panel = panel.child(
        row().gap(8.0).items_center()
            .child(el().key("local_song_match_fill").h(28.0).px(10.0).center_y().radius(8.0).fill(srgba(0x7c5cff, 0.35))
                .child(text("Fill from online".to_owned()).font(TextStyle::new(11.5, 500.0)).color(ink))
                .on_press(|st: &mut AppState, _tx: &mut Tx| { st.queue_local_song_match_fill(); }))
            .child(el().key("local_song_match_restore").h(28.0).px(10.0).center_y().radius(8.0).fill(srgba(0xffffff, 0.08))
                .child(text("Restore file metadata".to_owned()).font(TextStyle::new(11.5, 500.0)).color(ink))
                .on_press(|st: &mut AppState, _tx: &mut Tx| { st.restore_local_song_match_dialog(); }))
            .child(el().grow(1.0))
            .child(el().key("local_song_match_close").h(28.0).px(10.0).center_y().radius(8.0).fill(srgba(0xffffff, 0.08))
                .child(text("Cancel".to_owned()).font(TextStyle::new(11.5, 500.0)).color(ink))
                .on_press(|st: &mut AppState, _tx: &mut Tx| st.close_local_song_match_dialog()))
            .child(el().key("local_song_match_apply").h(28.0).px(12.0).center_y().radius(8.0).fill(srgba(0x7c5cff, 0.9))
                .child(text("Apply".to_owned()).font(TextStyle::new(11.5, 600.0)).color(srgba(0xffffff, 1.0)))
                .on_press(|st: &mut AppState, _tx: &mut Tx| { st.apply_local_song_match_dialog(); })),
    );
    Some(
        el().key("local_song_match_overlay")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(srgba(0x000000, 0.45))
            .center()
            .child(panel),
    )
}
