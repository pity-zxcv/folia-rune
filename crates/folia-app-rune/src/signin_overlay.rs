//! The sign-in overlay — upstream's login window (`LoginWindow` +
//! `PlatformColumn`/`LoginTile`) ported as a surface-global overlay.
//!
//! Upstream truths preserved:
//! - the platform list is omni's `platforms()` in registration order, each
//!   with its letter-on-colour mark; platforms without a sign-in flow do not
//!   offer a pick;
//! - a pick starts the provider's login (upstream startLogin): the answer is
//!   a QR matrix to scan or a browser note (ytm's web login opens its own
//!   window — `opensLoginPageItself`);
//! - the poll chain runs while the code waits (waiting → scanned →
//!   confirmed), terminal states end it, and closing the window cancels the
//!   sign-in;
//! - confirmation closes the window and re-reads the account supply.
//!
//! Documented divergences: no per-method tabs yet (providers with several QR
//! channels use the default method), no account row showing the current
//! sign-in per platform, no captcha/form login surface (upstream's
//! FormLogin is a separate slice).

use rune::{col, el, row, text, Color, El, TextStyle, Tx};

use crate::state::{AppState, SignInStatus};

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

fn label(content: &str, size: f32, weight: f32, color: Color) -> El {
    text(content).font(TextStyle::new(size, weight)).color(color)
}

const WIDTH: f32 = 420.0;

/// The QR matrix as a grid of cells — rune has no bitmap canvas in this
/// surface, so each module is a small filled or empty cell inside a white
/// quiet-zone card, exactly the contrast a scanner needs.
fn qr_grid(width: usize, modules: &[bool]) -> El {
    let pixels = 196.0_f32;
    let cell = (pixels / width as f32).floor().max(1.0);
    let ink = srgba(0x000000, 1.0);
    let paper = srgba(0xffffff, 1.0);
    let mut grid = col().key("signin_qr_grid");
    for row_index in 0..width {
        let mut line = row().key(format!("signin_qr_row_{row_index}"));
        for col_index in 0..width {
            let filled = modules.get(row_index * width + col_index).copied().unwrap_or(false);
            line = line.child(
                el()
                    .key(format!("signin_qr_{row_index}_{col_index}"))
                    .w(cell)
                    .h(cell)
                    .fill(if filled { ink } else { paper }),
            );
        }
        grid = grid.child(line);
    }
    el()
        .key("signin_qr_card")
        .radius(8.0)
        .fill(paper)
        .padding(10.0)
        .child(grid)
}

pub fn signin_overlay(s: &AppState, viewport: (f64, f64)) -> Option<El> {
    if !s.sign_in.open {
        return None;
    }
    let (vw, vh) = (viewport.0 as f32, viewport.1 as f32);
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 1.0);
    let accent = srgba(0x93c5fd, 1.0);

    let mut body = col().key("signin_body").gap(8.0);

    match &s.sign_in.status {
        SignInStatus::Picking => {
            // The platform picker — upstream's platform columns, one row per
            // platform here: letter mark on its colour, name, sign-in note.
            let platforms: Vec<(String, String, char, u32, bool, String)> = s
                .online
                .as_ref()
                .map(|host| {
                    host.omni()
                        .platforms()
                        .iter()
                        .map(|platform| {
                            (
                                platform.id.to_owned(),
                                platform.display_name.to_owned(),
                                platform.letter,
                                platform.color,
                                platform.sign_in,
                                platform.login_note.to_owned(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            if platforms.is_empty() {
                body = body.child(label("No online platform is available.", 12.0, 400.0, faint));
            }
            for (id, name, letter, color, sign_in, note_key) in platforms {
                let note = s.i18n.t(&note_key).to_string();
                let note = if note == note_key { String::new() } else { note };
                let mark = el()
                    .key(format!("signin_mark_{id}"))
                    .w(30.0)
                    .h(30.0)
                    .radius(8.0)
                    .fill(srgba(color, 1.0))
                    .padding(6.0)
                    .child(label(&letter.to_string(), 13.0, 700.0, srgba(0xffffff, 1.0)));
                let mut row_content = row()
                    .gap(10.0)
                    .items_center()
                    .child(mark)
                    .child(
                        col()
                            .gap(1.0)
                            .w_full()
                            .child(label(&name, 13.0, 500.0, ink))
                            .child(label(if sign_in { &note } else { "No sign-in flow" }, 11.0, 400.0, faint)),
                    );
                if sign_in {
                    row_content = row_content.child(label("›", 14.0, 400.0, faint));
                }
                let mut tile = el()
                    .key(format!("signin_platform_{id}"))
                    .h(48.0)
                    .w_full()
                    .radius(8.0)
                    .fill(srgba(0xffffff, 0.04))
                    .padding(9.0)
                    .child(row_content);
                if sign_in {
                    tile = tile.on_press(move |s: &mut AppState, _tx: &mut Tx| s.sign_in_pick(&id));
                }
                body = body.child(tile);
            }
        }
        status => {
            let provider = s.sign_in.provider.clone().unwrap_or_default();
            let (status_text, detail) = match status {
                SignInStatus::Starting => ("Starting sign-in…", ""),
                SignInStatus::Waiting => {
                    if s.sign_in.browser {
                        ("Continue in the browser", "The platform's own window opened — finish signing in there.")
                    } else {
                        ("Scan the code", "Scan with the platform's app, then confirm on the phone.")
                    }
                }
                SignInStatus::Scanned => ("Scanned", "Confirm the sign-in on the phone."),
                SignInStatus::Confirmed => ("Signed in", ""),
                SignInStatus::Expired => ("The code expired", "Pick the platform again for a fresh one."),
                SignInStatus::Failed(message) => ("Sign-in failed", message.as_str()),
                SignInStatus::Picking => unreachable!(),
            };
            body = body.child(label(&provider, 11.0, 400.0, faint));
            // Upstream's method tabs: one chip per declared method, the pick
            // restarting the sign-in with it. Hidden for one-method providers.
            if s.sign_in.methods.len() > 1 {
                let mut tabs = row().key("signin_methods").gap(6.0);
                for (id, label_key) in &s.sign_in.methods {
                    let active = s.sign_in.method.as_deref() == Some(id.as_str());
                    let text_label = {
                        let translated = s.i18n.t(label_key).to_string();
                        if translated == *label_key { id.clone() } else { translated }
                    };
                    let id_owned = id.clone();
                    tabs = tabs.child(
                        el()
                            .key(format!("signin_method_{id}"))
                            .h(26.0)
                            .radius(6.0)
                            .fill(srgba(0xffffff, if active { 0.14 } else { 0.04 }))
                            .padding(6.0)
                            .child(label(&text_label, 11.0, if active { 600.0 } else { 400.0 }, if active { ink } else { faint }))
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| s.sign_in_pick_method(&id_owned)),
                    );
                }
                body = body.child(tabs);
            }
            body = body.child(label(status_text, 14.0, 600.0, ink));
            if !detail.is_empty() {
                body = body.child(label(detail, 11.0, 400.0, faint));
            }
            if let Some((width, modules)) = s.sign_in.qr.as_ref().filter(|_| matches!(status, SignInStatus::Waiting | SignInStatus::Scanned)) {
                body = body.child(qr_grid(*width, modules));
            }
            // Back to the picker — upstream's cancel: the sign-in is told to end.
            body = body.child(
                el()
                    .key("signin_back")
                    .h(32.0)
                    .w_full()
                    .radius(8.0)
                    .fill(srgba(0xffffff, 0.04))
                    .padding(8.0)
                    .child(label("‹ Back", 12.0, 500.0, accent))
                    .on_press(|s: &mut AppState, _tx: &mut Tx| s.sign_in_open()),
            );
        }
    }

    let height = (vh * 0.8).min(560.0);
    let x = ((vw - WIDTH) / 2.0).max(0.0);
    let y = ((vh - height) / 2.0).max(0.0);

    let card = col()
        .key("signin_card")
        .w(WIDTH)
        .gap(8.0)
        .padding(14.0)
        .radius(14.0)
        .fill(srgba(0x18181b, 0.97))
        .child(
            row()
                .items_center()
                .child(el().w_full().child(label("Sign in", 15.0, 600.0, ink)))
                .child(
                    el()
                        .key("signin_close")
                        .w(28.0)
                        .h(28.0)
                        .radius(6.0)
                        .fill(srgba(0xffffff, 0.05))
                        .padding(6.0)
                        .child(label("✕", 12.0, 400.0, faint))
                        .on_press(|s: &mut AppState, _tx: &mut Tx| s.sign_in_close()),
                ),
        )
        .child(
            el()
                .key("signin_scroll")
                .w_full()
                .h((height - 80.0).max(120.0))
                .child(body),
        );

    Some(
        el()
            .key("signin_stack")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .child(
                el()
                    .key("signin_outside")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .fill(srgba(0x000000, 0.5))
                    // Upstream modal scrims are backdrop-blur-xl.
                    .backdrop_blur(24.0)
                    .on_press(|s: &mut AppState, _tx: &mut Tx| s.sign_in_close()),
            )
            .child(el().key("signin_anchor").absolute(x, y).child(card)),
    )
}
