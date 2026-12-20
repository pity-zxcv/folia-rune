//! Distinct TUI library suite surface: a compact text-table view over the
//! current collection with the same live filter and activation path as the
//! grid/Bravais suites (upstream `library/suites/tui/**`).

use rune::{Color, El, TextStyle, col, el, row, text, Tx};

use crate::state::AppState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TuiRow {
    pub original_index: usize,
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: String,
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

fn duration_text(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Visible TUI rows in display order, narrowed by the collection filter text.
pub fn tui_rows(s: &AppState) -> Vec<TuiRow> {
    let tokens: Vec<String> = s.collection.filter_edit.text.split_whitespace().map(|token| token.to_lowercase()).collect();
    let mut rows = Vec::new();
    for original_index in s.collection_display_order() {
        let Some(track) = s.collection.tracks.get(original_index) else { continue };
        let title = track.title.clone();
        let artist = track.artist.clone().unwrap_or_default();
        let album = track.album.clone().unwrap_or_default();
        let haystack = format!("{title} {artist} {album}").to_lowercase();
        if tokens.iter().any(|token| !haystack.contains(token)) {
            continue;
        }
        rows.push(TuiRow {
            original_index,
            id: track.id,
            title,
            artist,
            album,
            duration: duration_text(track.duration),
        });
    }
    rows
}

pub fn tui_screen(s: &AppState) -> El {
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 0.9);
    let accent = srgba(0x93c5fd, 1.0);
    let filter = rune::text_input(&s.collection.filter_edit, TextStyle::new(12.0, 400.0))
        .key("tui_filter_input")
        .single_line()
        .w(260.0)
        .h(26.0)
        .padding(5.0)
        .radius(6.0)
        .fill(srgba(0xffffff, 0.06))
        .color(ink)
        .on_edit(|s: &mut AppState| &mut s.collection.filter_edit)
        .on_input_key(|s: &mut AppState, key: &rune::KeyEvent, _tx: &mut Tx| {
            if key.key == rune::Key::Enter {
                if let Some(first) = tui_rows(s).first() {
                    let index = first.original_index;
                    s.play_collection_track(index);
                }
                return true;
            }
            false
        });
    let rows = tui_rows(s);
    let mut list = col().key("tui_rows").w_full().gap(1.0);
    if rows.is_empty() {
        list = list.child(text("No tracks in this collection".to_owned()).font(TextStyle::new(12.0, 400.0)).color(faint).padding(10.0));
    }
    for (position, row_data) in rows.iter().enumerate() {
        let original_index = row_data.original_index;
        let playing = s.playback.current().is_some_and(|track| track.id == row_data.id);
        list = list.child(
            row().key(format!("tui_row_{position}")).w_full().items_center().gap(8.0).padding(4.0).radius(4.0)
                .fill(if playing { srgba(0x93c5fd, 0.14) } else if position % 2 == 0 { srgba(0xffffff, 0.025) } else { srgba(0xffffff, 0.0) })
                .child(text(format!("{:>3}", position + 1)).font(TextStyle::new(11.0, 400.0)).color(faint).w(28.0))
                .child(text(row_data.title.clone()).font(TextStyle::new(12.0, if playing { 600.0 } else { 400.0 })).color(ink).w(220.0))
                .child(text(row_data.artist.clone()).font(TextStyle::new(11.5, 400.0)).color(faint).w(150.0))
                .child(text(row_data.album.clone()).font(TextStyle::new(11.5, 400.0)).color(faint).grow(1.0))
                .child(text(row_data.duration.clone()).font(TextStyle::new(11.0, 400.0)).color(faint).w(48.0))
                .on_press(move |st: &mut AppState, _tx: &mut Tx| {
                    st.play_collection_track(original_index);
                }),
        );
    }
    let header_cells = row().key("tui_header_cells").w_full().gap(8.0).padding(4.0)
        .child(text("#".to_owned()).font(TextStyle::new(10.5, 500.0)).color(faint).w(28.0))
        .child(text("Title".to_owned()).font(TextStyle::new(10.5, 500.0)).color(faint).w(220.0))
        .child(text("Artist".to_owned()).font(TextStyle::new(10.5, 500.0)).color(faint).w(150.0))
        .child(text("Album".to_owned()).font(TextStyle::new(10.5, 500.0)).color(faint).grow(1.0))
        .child(text("Time".to_owned()).font(TextStyle::new(10.5, 500.0)).color(faint).w(48.0));
    col().key("tui_suite").absolute(0.0, 0.0).w_full().h_full().padding(18.0).gap(8.0)
        .fill(srgba(0x101016, 0.96))
        .child(
            row().key("tui_header").w_full().items_center().gap(10.0)
                .child(text("TUI Library".to_owned()).font(TextStyle::new(18.0, 700.0)).color(ink))
                .child(text(format!("{} tracks", rows.len())).font(TextStyle::new(11.5, 400.0)).color(accent))
                .child(el().grow(1.0))
                .child(text("Filter".to_owned()).font(TextStyle::new(11.0, 400.0)).color(faint))
                .child(filter),
        )
        .child(header_cells)
        .child(el().key("tui_divider").w_full().h(1.0).fill(srgba(0xffffff, 0.10)))
        .child(list.scroll(rune::ScrollSpec::default()).grow(1.0))
}
