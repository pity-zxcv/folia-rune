//! Help centre modal: the user guide (how the app fits together, page map and
//! keyboard shortcuts) and release notes, reachable from `settings-help` and
//! the About settings page.

use rune::{Color, El, TextStyle, col, el, row, text, Tx};

use crate::state::AppState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTab {
    Guide,
    Releases,
}

#[derive(Clone, Debug)]
pub struct HelpModalState {
    pub open: bool,
    pub tab: HelpTab,
    pub scroll: usize,
}

impl Default for HelpModalState {
    fn default() -> Self {
        Self { open: false, tab: HelpTab::Guide, scroll: 0 }
    }
}

const GUIDE_SECTIONS: &[(&str, &str)] = &[
    ("Pages", "Home is the library wall or grid; play a song to enter the Player or Lattice depending on the entry-view setting. Ctrl/Cmd+B jumps to the play queue collage when a queue exists."),
    ("Command palette", "Press S or Ctrl/Cmd+K to open the palette. Commands marked with an input arrow take an argument after Enter; type ':' first to execute a command by id."),
    ("Library", "Add folders under Local Library; Folia indexes audio files, reads tags, honors .foliaignore and watches folders while auto-scan is on. Online sources can be enabled, used only for matching, or disabled from Sources or the palette."),
    ("Playback", "The queue is explicit — shuffle shuffles the queue in rounds without repeats; looping and radio modes live on the player capsule. Lyrics come from local sidecars, cached online lyrics, or the lyric provider chain."),
    ("Remote and sync", "Remote settings control the mini player, phone remote, listen-together, internet jam and window options. Network features are off by default and use plain HTTP/WebSocket unless TLS is provided by an external relay."),
    ("Ponder", "Press Ctrl/Cmd+G for page hints or run 'Ponder this page' for the full step-by-step guide. Hover a complex control and hold G to open its lesson."),
    ("Keyboard", "Space toggles playback, arrows seek, Ctrl/Cmd+F filters the wall, Esc closes overlays, PageUp/PageDown jump Lattice sections, and Alt+Shift+D/M open the developer and memory overlays."),
];

const RELEASE_NOTES: &[(&str, &[&str])] = &[
    ("0.1.3 — D3-4", &[
        "Security hardening for phone remote, listen-together and internet jam: loopback bind by default, explicit LAN/jam opt-in, constant-time pairing token comparison, OS-RNG 128-bit tokens, auth failure rate limiting, bounded request/response sizes and traversal rejection; TLS absence documented in Settings.",
        "Completed dynamic command palette families (FM modes/scenes, search history/provider, source switches, GPU preference, SMTC cover size, visualizer/background pickers), the Help centre and local song metadata dialog, and the remaining route/partial surface fixes.",
        "Settings cleanup: inert rows wired to consumers where possible, or hidden with documented platform/subsystem reasons.",
    ]),
    ("0.1.3 — D3-3", &[
        "Wallpaper mode host, local library ignore/watch/metadata fill, grid/directory/artist operations, local/Navidrome search and history, remote window options, phone remote/listen/jam host and the full 56-target Ponder tutorial.",
    ]),
];

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

pub fn help_modal_overlay(s: &AppState) -> Option<El> {
    if !s.help_modal.open {
        return None;
    }
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 0.95);
    let accent = srgba(0x93c5fd, 1.0);
    let tab_chip = |tab: HelpTab, label: &'static str| {
        let active = s.help_modal.tab == tab;
        el().key(format!("help_tab_{label}"))
            .h(26.0).px(12.0).center_y().radius(13.0)
            .fill(if active { srgba(0x93c5fd, 0.22) } else { srgba(0xffffff, 0.05) })
            .child(text(label).font(TextStyle::new(11.5, if active { 600.0 } else { 400.0 })).color(if active { accent } else { faint }))
            .on_press(move |st: &mut AppState, _tx: &mut Tx| st.set_help_tab(tab))
    };
    let mut body = col().key("help_modal_body").w_full().gap(6.0);
    match s.help_modal.tab {
        HelpTab::Guide => {
            for (title, detail) in GUIDE_SECTIONS {
                body = body.child(
                    col().gap(2.0).padding(8.0).radius(8.0).fill(srgba(0xffffff, 0.035))
                        .child(text((*title).to_owned()).font(TextStyle::new(12.5, 600.0)).color(ink))
                        .child(text((*detail).to_owned()).font(TextStyle::new(11.5, 400.0)).color(faint)),
                );
            }
        }
        HelpTab::Releases => {
            for (version, bullets) in RELEASE_NOTES {
                let mut entry = col().gap(2.0).padding(8.0).radius(8.0).fill(srgba(0xffffff, 0.035))
                    .child(text((*version).to_owned()).font(TextStyle::new(12.5, 600.0)).color(ink));
                for bullet in *bullets {
                    entry = entry.child(text(format!("• {bullet}")).font(TextStyle::new(11.0, 400.0)).color(faint));
                }
                body = body.child(entry);
            }
        }
    }
    let panel = col().key("help_modal_panel")
        .w(760.0).max_h(620.0).padding(16.0).radius(14.0).gap(8.0)
        .fill(srgba(0x111118, 0.98))
        .border(1.0, srgba(0xffffff, 0.10))
        .child(
            row().w_full().items_center().gap(8.0)
                .child(text("Folia Help".to_owned()).font(TextStyle::new(18.0, 700.0)).color(ink))
                .child(el().grow(1.0))
                .child(tab_chip(HelpTab::Guide, "Guide"))
                .child(tab_chip(HelpTab::Releases, "Release notes"))
                .child(
                    el().key("help_modal_close").size(26.0, 26.0).radius(13.0).center()
                        .fill(srgba(0xffffff, 0.08))
                        .child(text("×".to_owned()).font(TextStyle::new(14.0, 600.0)).color(ink))
                        .on_press(|st: &mut AppState, _tx: &mut Tx| st.close_help_modal()),
                ),
        )
        .child(text(format!("Folia {}", env!("CARGO_PKG_VERSION"))).font(TextStyle::new(11.0, 400.0)).color(faint))
        .child(body.scroll(rune::ScrollSpec::default()));
    Some(
        el().key("help_modal_overlay")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(srgba(0x000000, 0.45))
            .center()
            .child(panel),
    )
}

impl AppState {
    pub fn open_help_modal(&mut self, tab: HelpTab) {
        self.help_modal.open = true;
        self.help_modal.tab = tab;
        self.help_modal.scroll = 0;
    }

    pub fn close_help_modal(&mut self) {
        self.help_modal.open = false;
    }

    pub fn set_help_tab(&mut self, tab: HelpTab) {
        self.help_modal.tab = tab;
    }
}
