//! Lattice radio/explore wall surface: a compact overlay beside the poster wall
//! showing the radio row around the playing song (played/now/upcoming) and the
//! online explore sections, with direct actions to open the full Radio/Explore
//! home tabs or play a queued song.

use rune::{Color, El, TextStyle, col, el, row, text, Tx};

use crate::state::{AppState, NavSurface};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioRowEntry {
    pub queue_index: usize,
    pub title: String,
    pub role: &'static str,
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

/// Played/now/upcoming entries around the queue cursor for the radio wall panel.
pub fn radio_wall_entries(s: &AppState) -> Vec<RadioRowEntry> {
    let Some(current) = s.queue_index else { return Vec::new() };
    let mut out = Vec::new();
    for offset in -2isize..=3 {
        let raw = current as isize + offset;
        if raw < 0 || raw >= s.queue.len() as isize {
            continue;
        }
        let index = raw as usize;
        let Some(id) = s.queue.get(index) else { continue };
        let Some(track) = s.queue_tracks.iter().find(|track| track.id == *id) else { continue };
        let role = match offset {
            o if o < 0 => "played",
            0 => "now",
            _ => "upcoming",
        };
        out.push(RadioRowEntry { queue_index: index, title: track.title.clone(), role });
    }
    out
}

/// Labels of the currently loaded explore sections (from the online home feed).
pub fn explore_wall_sections(s: &AppState) -> Vec<String> {
    s.home_sections
        .iter()
        .filter(|section| section.key.starts_with("online-explore"))
        .map(|section| format!("{} · {}", section.label, section.cards.len()))
        .collect()
}

pub fn lattice_extras_panel(s: &AppState) -> Option<El> {
    if !matches!(s.nav, NavSurface::Lattice) {
        return None;
    }
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 0.9);
    let accent = srgba(0x93c5fd, 1.0);
    let entries = radio_wall_entries(s);
    let explore = explore_wall_sections(s);
    let mut panel = col().key("lattice_radio_explore").absolute(22.0, 86.0).w(250.0).max_h(280.0)
        .gap(5.0).padding(10.0).radius(10.0).fill(srgba(0x111118, 0.86))
        .border(1.0, srgba(0xffffff, 0.10))
        .child(
            row().w_full().items_center().gap(6.0)
                .child(text("Radio wall".to_owned()).font(TextStyle::new(12.0, 600.0)).color(ink))
                .child(el().grow(1.0))
                .child(
                    el().key("lattice_open_radio").h(22.0).px(7.0).center_y().radius(6.0).fill(srgba(0x93c5fd, 0.16))
                        .child(text("Open".to_owned()).font(TextStyle::new(10.5, 500.0)).color(accent))
                        .on_press(|st: &mut AppState, _tx: &mut Tx| {
                            st.home_select_tab("radio");
                            st.nav = NavSurface::Collection;
                        }),
                ),
        );
    if entries.is_empty() {
        panel = panel.child(text("No queue playing".to_owned()).font(TextStyle::new(11.0, 400.0)).color(faint));
    }
    for entry in entries {
        let index = entry.queue_index;
        let role = entry.role;
        panel = panel.child(
            row().key(format!("lattice_radio_row_{index}")).w_full().items_center().gap(5.0).padding(2.0)
                .child(text(format!("{role:>8}")).font(TextStyle::new(9.5, 500.0)).color(accent).w(58.0))
                .child(text(entry.title).font(TextStyle::new(11.0, 400.0)).color(ink).grow(1.0))
                .on_press(move |st: &mut AppState, _tx: &mut Tx| st.play_queue_position(index)),
        );
    }
    panel = panel.child(
        row().w_full().items_center().gap(6.0).padding(2.0)
            .child(text("Explore wall".to_owned()).font(TextStyle::new(12.0, 600.0)).color(ink))
            .child(el().grow(1.0))
            .child(
                el().key("lattice_open_explore").h(22.0).px(7.0).center_y().radius(6.0).fill(srgba(0x93c5fd, 0.16))
                    .child(text("Open".to_owned()).font(TextStyle::new(10.5, 500.0)).color(accent))
                    .on_press(|st: &mut AppState, _tx: &mut Tx| {
                        st.home_select_tab("explore");
                        st.nav = NavSurface::Collection;
                    }),
            ),
    );
    if explore.is_empty() {
        panel = panel.child(text("No explore sections loaded".to_owned()).font(TextStyle::new(10.5, 400.0)).color(faint));
    } else {
        for section in explore.iter().take(5) {
            panel = panel.child(text(section.clone()).font(TextStyle::new(10.5, 400.0)).color(faint));
        }
    }
    Some(panel)
}
