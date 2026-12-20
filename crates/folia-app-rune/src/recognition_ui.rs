//! Recognition sheet overlay: source switch, listening/identifying/result
//! states, retry/close actions and local history. Mirrors the folia-ui
//! `recognize.rs` surface in the rune shell's style.

use rune::{Color, El, TextStyle, col, el, row, text, Tx};

use crate::recognition_host::RecognitionPhase;
use crate::state::AppState;

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

pub fn recognition_overlay(s: &AppState) -> Option<El> {
    let rec = &s.recognition;
    if !rec.open {
        return None;
    }
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 0.95);
    let accent = srgba(0x7c5cff, 0.9);
    let button = |key: &'static str, label: &'static str, primary: bool, action: fn(&mut AppState, &mut Tx)| {
        el().key(key)
            .h(30.0).px(12.0).center().radius(8.0)
            .fill(if primary { accent } else { srgba(0xffffff, 0.08) })
            .child(text(label.to_owned()).font(TextStyle::new(12.0, if primary { 600.0 } else { 500.0 })).color(ink))
            .on_press(action)
    };
    let source_chip = |key: &'static str, label: &'static str, active: bool, source: folia_recognition::Source| {
        el().key(key)
            .h(26.0).px(10.0).center().radius(13.0)
            .fill(if active { srgba(0x7c5cff, 0.55) } else { srgba(0xffffff, 0.07) })
            .child(text(label.to_owned()).font(TextStyle::new(11.0, 500.0)).color(if active { ink } else { faint }))
            .on_press(move |st: &mut AppState, _tx: &mut Tx| st.set_recognition_source(source))
    };
    let sources = row().key("recognition_sources").gap(6.0).items_center()
        .child(source_chip("recognition_source_system", "System audio", rec.source == folia_recognition::Source::System, folia_recognition::Source::System))
        .child(source_chip("recognition_source_microphone", "Microphone", rec.source == folia_recognition::Source::Microphone, folia_recognition::Source::Microphone));

    let body = match rec.phase {
        RecognitionPhase::Listening => format!(
            "Listening… {:.1}s{}",
            rec.ms as f32 / 1000.0,
            if rec.source == folia_recognition::Source::System {
                "  ·  System audio includes Folia's own playback"
            } else {
                ""
            }
        ),
        RecognitionPhase::Identifying => format!("Identifying… {:.1}s", rec.ms as f32 / 1000.0),
        RecognitionPhase::Matched => rec
            .song
            .as_ref()
            .map(|song| format!("{} — {}", song.title, song.artist))
            .unwrap_or_else(|| "Recognized".to_owned()),
        RecognitionPhase::NotFound => "No confident match found. Try again from a louder passage.".to_owned(),
        RecognitionPhase::Silent => "The input was silent too long. Check the selected source and retry.".to_owned(),
        RecognitionPhase::Failed => format!(
            "Recognition failed{}. Try another source or retry.",
            rec.error.as_ref().map(|error| format!(": {error}")).unwrap_or_default()
        ),
    };

    let mut panel = col().key("recognition_panel").w(500.0).padding(18.0).radius(14.0).gap(10.0)
        .fill(srgba(0x111118, 0.98))
        .border(1.0, srgba(0xffffff, 0.10))
        .child(row().w_full().items_center()
            .child(text("Recognize song".to_owned()).font(TextStyle::new(18.0, 700.0)).color(ink))
            .child(el().grow(1.0))
            .child(button("recognition_close", "Close", false, |st, _| st.close_recognition())))
        .child(sources)
        .child(text(body).font(TextStyle::new(12.5, 400.0)).color(if rec.phase == RecognitionPhase::Failed { srgba(0xf87171, 0.95) } else { faint }))
        .child(text("Audio is fingerprinted locally; only the signature request leaves this device.".to_owned())
            .font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.42)));

    if !rec.history.entries.is_empty() {
        let mut list = col().key("recognition_history").gap(4.0);
        for (index, entry) in rec.history.entries.iter().take(5).enumerate() {
            list = list.child(text(format!("{}. {} — {}", index + 1, entry.song.title, entry.song.artist))
                .font(TextStyle::new(11.0, 400.0)).color(faint));
        }
        panel = panel.child(list);
    }

    let mut actions = row().gap(8.0).items_center();
    if matches!(rec.phase, RecognitionPhase::NotFound | RecognitionPhase::Silent | RecognitionPhase::Failed) {
        actions = actions.child(button("recognition_retry", "Try again", true, |st, _| st.retry_recognition()));
    }
    if !rec.history.entries.is_empty() {
        actions = actions.child(button("recognition_clear_history", "Clear history", false, |st, _| st.clear_recognition_history()));
    }
    panel = panel.child(actions);

    Some(
        el().key("recognition_overlay")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(srgba(0x000000, 0.45))
            .center()
            .child(panel),
    )
}
