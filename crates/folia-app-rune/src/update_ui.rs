//! Update-available notice: a small always-on banner shown when the GitHub
//! Releases check (pity-zxcv/folia-rune, check-only) finds a newer release.
//! Its link opens the release page through the central `external_url` policy;
//! download/install/relaunch are deliberately not implemented.

use rune::{Color, El, TextStyle, el, row, text, Tx};

use crate::state::AppState;
use crate::update_host::UpdateStatus;

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

/// The found version and validated release page URL, if an update is offered.
pub fn available_notice(state: &AppState) -> Option<(String, String)> {
    match &state.update.status {
        UpdateStatus::Available { version, page_url } => Some((version.clone(), page_url.clone())),
        _ => None,
    }
}

pub fn update_notice_overlay(s: &AppState) -> Option<El> {
    let (version, url) = available_notice(s)?;
    if !crate::external_url::is_allowed_external_url(&url) {
        return None;
    }
    let ink = srgba(0xf4f4f5, 1.0);
    let accent = srgba(0x7c5cff, 0.9);
    let open_url = url.clone();
    Some(
        el().key("update_available_notice")
            .pin(None, Some(18.0), Some(0.0), None)
            .h(42.0)
            .padding(10.0)
            .radius(10.0)
            .fill(srgba(0x171722, 0.98))
            .border(1.0, srgba(0x7c5cff, 0.55))
            .center()
            .child(
                row().gap(10.0).items_center()
                    .child(text(format!("Folia {version} is available")).font(TextStyle::new(12.5, 600.0)).color(ink))
                    .child(
                        el().key("update_notice_release_link")
                            .h(28.0).px(10.0).center().radius(8.0).fill(accent)
                            .child(text("Open release page".to_owned()).font(TextStyle::new(11.5, 600.0)).color(ink))
                            .on_press(move |_st: &mut AppState, _tx: &mut Tx| {
                                if let Err(error) = crate::external_url::open_external_url(&open_url) {
                                    tracing::warn!(%error, "update notice release link refused");
                                }
                            }),
                    ),
            ),
    )
}
