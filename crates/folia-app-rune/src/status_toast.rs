//! Status toast cards — upstream `components/app/dialogs/StatusToast.tsx` and `AppDialogs.tsx`.
//!
//! The stack/order/channel replacement semantics live in the fixture-verified `folia-store` port.
//! This is the rune card surface. Lucide vector icons, SVG drain ring, hover-expansion and pointer
//! hold-to-pause are platform pieces not yet portable through rune's retained widget set; the card
//! content, tone, position, dismissal and auto-expiry are upstream-shaped.

use rune::{col, el, row, text, Color, El, TextStyle, Tx};

use crate::state::AppState;

fn rgb(color: folia_core::Rgb, alpha: f32) -> Color {
    Color {
        r: rune::color::srgb_decode(color.r as f32 / 255.0),
        g: rune::color::srgb_decode(color.g as f32 / 255.0),
        b: rune::color::srgb_decode(color.b as f32 / 255.0),
        a: alpha,
    }
}

fn mix(a: Color, b: Color, amount: f32, alpha: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * amount,
        g: a.g + (b.g - a.g) * amount,
        b: a.b + (b.b - a.b) * amount,
        a: alpha,
    }
}

fn tone(kind: &str, activity: Option<&str>, accent: Color, ink: Color) -> Color {
    if activity == Some("loading") {
        return Color { a: 0.78, ..ink };
    }
    match kind {
        "success" => Color { r: 0.05, g: 0.65, b: 0.28, a: 1.0 },
        "error" => Color { r: 0.86, g: 0.20, b: 0.20, a: 1.0 },
        _ => accent,
    }
}

fn glyph(kind: &str, activity: Option<&str>) -> &'static str {
    if activity == Some("loading") {
        "◌"
    } else if activity == Some("success") || kind == "success" {
        "✓"
    } else if activity == Some("error") || kind == "error" {
        "!"
    } else {
        "✦"
    }
}

fn card(s: &AppState, entry: folia_store::StatusToastEntry) -> El {
    let theme = &s.config.theme;
    let ink = rgb(theme.primary, 1.0);
    let background = rgb(theme.background, 1.0);
    let accent = rgb(theme.accent, 1.0);
    let tone = tone(&entry.message.kind, entry.message.activity.as_deref(), accent, ink);
    let key = entry.key.clone();
    let close_key = entry.key.clone();

    let mut copy = col().key(format!("{}_copy", key)).gap(2.0).grow(1.0).min_w(0.0).child(
        row()
            .key(format!("{}_title_row", key))
            .gap(8.0)
            .items_center()
            .child(text(entry.message.text.clone()).font(TextStyle::new(14.0, 600.0)).color(ink).grow(1.0).min_w(0.0))
            .child(
                el()
                    .key(format!("{}_close", key))
                    .w(22.0)
                    .h(22.0)
                    .radius(7.0)
                    .center()
                    .hover_fill(Color { a: 0.1, ..ink })
                    .child(text("✕").font(TextStyle::new(11.0, 500.0)).color(Color { a: 0.45, ..ink }))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        s.status_messages.dismiss_toast(&close_key);
                    }),
            ),
    );
    if let Some(subtitle) = entry.message.subtitle.clone().filter(|subtitle| !subtitle.is_empty()) {
        copy = copy.child(text(subtitle).font(TextStyle::new(12.5, 400.0)).color(Color { a: 0.62, ..ink }));
    }
    let mut sub = row().key(format!("{}_sub", key)).gap(6.0);
    let mut has_sub = false;
    if let Some(note) = entry.message.note.clone().filter(|note| !note.is_empty()) {
        sub = sub.child(text(note).font(TextStyle::new(12.5, 400.0)).color(Color { a: 0.62, ..ink }));
        has_sub = true;
    }
    if let Some(quote) = entry.message.quote.clone() {
        let chip = quote.code.unwrap_or(quote.text);
        if !chip.is_empty() {
            sub = sub.child(
                el()
                    .key(format!("{}_quote_chip", key))
                    .radius(6.0)
                    .fill(Color { a: 0.07, ..ink })
                    .padding(3.0)
                    .child(text(chip).font(TextStyle::new(11.5, 400.0)).color(Color { a: 0.62, ..ink })),
            );
            has_sub = true;
        }
    }
    if let Some(countdown) = entry.message.countdown.clone() {
        sub = sub.child(text(countdown.text).font(TextStyle::new(12.5, 400.0)).color(Color { a: 0.62, ..ink }));
        has_sub = true;
    }
    if has_sub {
        copy = copy.child(sub);
    }

    el()
        .key(key)
        .w(360.0)
        .radius(16.0)
        .fill(mix(background, ink, 0.09, 0.94))
        // Upstream floating toasts are backdrop-blur-xl.
        .backdrop_blur(24.0)
        .border(1.0, Color { a: 0.34, ..accent })
        .padding(12.0)
        .child(
            row()
                .key(format!("{}_line", entry.key))
                .gap(14.0)
                .items_start()
                .child(
                    el()
                        .key(format!("{}_tile", entry.key))
                        .w(40.0)
                        .h(40.0)
                        .radius(11.0)
                        .fill(Color { a: 0.18, ..tone })
                        .center()
                        .child(text(glyph(&entry.message.kind, entry.message.activity.as_deref())).font(TextStyle::new(18.0, 600.0)).color(tone)),
                )
                .child(copy),
        )
}

/// Newest-first stack at upstream `right-4 md:right-8 top-[56px]`; rune uses the wide breakpoint's
/// 32px offset because the desktop shell is ordinarily wide.
pub fn status_toast_overlay(s: &AppState) -> Option<El> {
    let snapshot = s.status_messages.snapshot();
    if snapshot.entries.is_empty() {
        return None;
    }
    let (vw, _) = s.collection.viewport;
    let mut stack = col().key("status_toast_stack").absolute((vw as f32 - 392.0).max(16.0), 56.0).w(360.0).gap(8.0);
    for entry in snapshot.entries.into_iter().rev() {
        stack = stack.child(card(s, entry));
    }
    Some(stack)
}
