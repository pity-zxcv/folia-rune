//! The add-to-playlist picker overlay — upstream `AddToPlaylistHost` +
//! `PlaylistSelectionDialog` ported for online songs.
//!
//! Upstream truths preserved:
//! - the heart row is first ("Liked songs"), then the account's own editable
//!   playlists of the song's source, in supply order;
//! - a pick closes the dialog immediately and the mutation runs behind it
//!   (upstream's async handlers with the status surface; here the settle log);
//! - outside press dismisses without acting.
//!
//! - "New playlist…" ends the list (upstream createPlaylistEntry): it turns
//!   into the name input in place, Enter submits the create-with-songs run
//!   (upstream createOnlinePlaylistWithSongs), Escape cancels.
//!
//! Documented divergences: the Folia pane does not exist (the port has no
//! Folia-own playlists yet); multi-song picks from
//! scratchpad rows and library cards are not carried — the picker answers for
//! the playing song, which is the surface the slot action and upstream's star
//! button share.

use rune::{col, el, row, text, Color, El, TextStyle, Tx};

use crate::state::AppState;

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

fn label(content: &str, size: f32, weight: f32, color: Color) -> El {
    text(content).font(TextStyle::new(size, weight)).color(color)
}

const ROW_H: f32 = 40.0;
const HEADER_H: f32 = 56.0;
const WIDTH: f32 = 340.0;

/// The overlay: an outside-press catcher under a centered card listing the
/// picker's rows. Positioned absolutely over the lattice like the other chrome.
pub fn add_picker_overlay(s: &AppState, viewport: (f64, f64)) -> Option<El> {
    let picker = s.add_picker.as_ref()?;
    let (vw, vh) = (viewport.0 as f32, viewport.1 as f32);
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 1.0);
    let accent = srgba(0x93c5fd, 1.0);

    let height = HEADER_H + (picker.entries.len() + 1) as f32 * ROW_H + 12.0;
    let x = ((vw - WIDTH) / 2.0).max(0.0);
    let y = ((vh - height) / 2.0).max(0.0);

    let mut list = col().key("add_picker_list").gap(2.0);
    for (index, entry) in picker.entries.iter().enumerate() {
        let name = entry.name.clone();
        let detail = entry.detail.clone();
        let heart = entry.liked_row;
        let mut row_content = row().gap(8.0).items_center();
        if heart {
            row_content = row_content.child(label("♥", 13.0, 400.0, accent));
        }
        row_content = row_content.child(label(&name, 13.0, 500.0, ink));
        if !detail.is_empty() {
            row_content = row_content.child(label(&detail, 11.0, 400.0, faint));
        }
        list = list.child(
            el()
                .key(format!("add_picker_row_{index}"))
                .h(ROW_H)
                .w_full()
                .radius(8.0)
                .fill(srgba(0xffffff, 0.04))
                .padding(10.0)
                .child(row_content)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| s.add_picker_pick(index)),
        );
    }

    // The create row — upstream's bottom entry. Closed: the "New playlist…"
    // affordance; open: the name input submitting on Enter (upstream confirmCreate).
    if picker.creating {
        let input = rune::text_input(&picker.create_edit, TextStyle::new(13.0, 400.0))
            .key("add_picker_create_input")
            .single_line()
            .autofocus()
            .h(26.0)
            .padding(4.0)
            .color(ink)
            .on_edit(|s: &mut AppState| &mut s.add_picker.as_mut().unwrap().create_edit)
            .on_input_key(|s: &mut AppState, key: &rune::KeyEvent, _tx: &mut Tx| {
                if key.key == rune::Key::Enter {
                    s.add_picker_submit_create();
                    return true;
                }
                if key.key == rune::Key::Escape {
                    s.add_picker_cancel_create();
                    return true;
                }
                false
            });
        list = list.child(
            el()
                .key("add_picker_create_row")
                .h(ROW_H)
                .w_full()
                .radius(8.0)
                .fill(srgba(0xffffff, 0.04))
                .padding(10.0)
                .child(input),
        );
    } else {
        list = list.child(
            el()
                .key("add_picker_create_row")
                .h(ROW_H)
                .w_full()
                .radius(8.0)
                .fill(srgba(0xffffff, 0.04))
                .padding(10.0)
                .child(row().gap(8.0).items_center().child(label("New playlist…", 13.0, 500.0, accent)))
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.add_picker_begin_create()),
        );
    }

    let card = col()
        .key("add_picker_card")
        .w(WIDTH)
        .gap(6.0)
        .padding(12.0)
        .radius(14.0)
        .fill(srgba(0x18181b, 0.96))
        .child(
            col()
                .gap(2.0)
                .child(label("Add to playlist", 14.0, 600.0, ink))
                .child(label(&format!("{} — {}", picker.title, picker.artists), 11.0, 400.0, faint)),
        )
        .child(list);

    Some(
        el()
            .key("add_picker_stack")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .child(
                el()
                    .key("add_picker_outside")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .fill(srgba(0x000000, 0.4))
                    // Upstream modal scrims are backdrop-blur-xl.
                    .backdrop_blur(24.0)
                    .on_press(|s: &mut AppState, _tx: &mut Tx| s.close_add_picker()),
            )
            .child(el().key("add_picker_anchor").absolute(x, y).child(card)),
    )
}
