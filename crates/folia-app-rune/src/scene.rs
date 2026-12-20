//! Scene construction: the iced-free port of the adapter logic in
//! `folia-ui/src/shell/view.rs` (`song_surface`) that turns playback state
//! plus appearance configuration into the visualizer's `Scene`.
//!
//! Everything iced-specific in the original (cover `Handle`s, cinema
//! surface config, workbench publishing) is deliberately absent in this
//! slice; what remains is the complete core mapping, so parity work later
//! compares like with like.

use folia_core::{LyricRenderQuality, SmartBeat, Theme};
use folia_store::{
    DIORAMA_RIPPLE, HANABI_BEAT_BURSTS, HANABI_BEAT_PULSE, MACHI_DRUM_RIPPLE, MACHI_NEON_PULSE, MACHI_SCREEN_FLASH,
    METAPHOR_ANNIHILATION, NEBBIA_AQUA_BEAT, NEBBIA_DRIZZLE_RIDE, PENDOLO_DRUMHEAD, SONNET_LENS_TEAR,
    SmartBeatSettings, TEMPERA_INK_FLASH, TUNE_ACTOR_BEAT,
};
use folia_visualizer::{Scene, Style, Typography, Values};

use crate::playback::PlaybackView;

/// The appearance half of scene construction: everything that is user
/// configuration rather than playback state. Owned so the scene can borrow
/// it for exactly the duration of `VisualizerState::visualizer_scene`.
pub struct SceneConfig {
    pub style: Style,
    pub theme: Theme,
    pub typography: Typography,
    /// The style's saved tuning; empty reads as defaults.
    pub tuning: Values,
    pub font_scale: f32,
    pub daylight: bool,
    pub static_mode: bool,
    pub render_quality: LyricRenderQuality,
    /// Fills the theme background before the style.
    pub backdrop: bool,
    /// Upstream background.transparent for the player page.
    pub transparent: bool,
    /// Upstream `showHarmonySubtitle` — the shared top harmony overlay's master switch.
    pub show_harmony: bool,
    /// Upstream `subtitleFontScale`, used both by the overlay and by styles that reserve room for it.
    pub subtitle_font_scale: f32,
    /// Smart-beat user settings: which analyzed effects play and how hard.
    /// The same `folia-store` type the iced shell persists; the gating math
    /// in [`smart_beat_frame`] ports `smart_beat::Snapshot::frame` from
    /// folia-ui (which is iced-coupled only by the worker around it).
    pub smart_beat: SmartBeatSettings,
}

impl Default for SceneConfig {
    fn default() -> Self {
        Self {
            style: Style::Classic,
            theme: Theme::MIDNIGHT,
            typography: Typography::default(),
            tuning: Values::default(),
            font_scale: 1.0,
            daylight: false,
            static_mode: false,
            render_quality: LyricRenderQuality::default(),
            backdrop: true,
            transparent: false,
            show_harmony: true,
            subtitle_font_scale: 1.0,
            smart_beat: SmartBeatSettings::default(),
        }
    }
}

/// The settings-gated smart-beat frame: a faithful iced-free port of
/// `folia-ui/src/smart_beat.rs`'s `Snapshot::frame`. Effects the user turned
/// off deliver zero strength and — matching the original — the analysis
/// payloads themselves are withheld unless some consuming effect is on, so
/// styles can't spend cycles on data the user disabled.
pub fn smart_beat_frame<'a>(playback: &'a PlaybackView, settings: &SmartBeatSettings) -> SmartBeat<'a> {
    if !settings.mode.active() {
        return SmartBeat { heard: playback.lyric_time(), ..Default::default() };
    }
    let drizzle = settings.effect(NEBBIA_DRIZZLE_RIDE);
    let aqua = settings.effect(NEBBIA_AQUA_BEAT);
    let annihilation = settings.effect(METAPHOR_ANNIHILATION);
    let drumhead = settings.effect(PENDOLO_DRUMHEAD);
    let lens_tear = settings.effect(SONNET_LENS_TEAR);
    let diorama = settings.effect(DIORAMA_RIPPLE);
    let tempera = settings.effect(TEMPERA_INK_FLASH);
    let beat_bursts = settings.effect(HANABI_BEAT_BURSTS);
    let beat_pulse = settings.effect(HANABI_BEAT_PULSE);
    let machi_neon = settings.effect(MACHI_NEON_PULSE);
    let machi_ripple = settings.effect(MACHI_DRUM_RIPPLE);
    let machi_flash = settings.effect(MACHI_SCREEN_FLASH);
    let tune_actor = settings.effect(TUNE_ACTOR_BEAT);
    let beats_on = (aqua.on
        || annihilation.on
        || lens_tear.on
        || diorama.on
        || beat_bursts.on
        || beat_pulse.on
        || machi_neon.on
        || tune_actor.on)
        && !playback.beats.as_deref().is_none_or(Vec::is_empty);
    let drums_on = drizzle.on || tempera.on || drumhead.on || machi_ripple.on || machi_flash.on;
    SmartBeat {
        heard: playback.lyric_time(),
        beats: playback.beats.as_deref().filter(|_| beats_on).map(Vec::as_slice),
        drums: playback.drums.as_deref().filter(|_| drums_on),
        vocal: playback.vocal.as_deref().filter(|_| drizzle.on),
        rain_strength: if drizzle.on { drizzle.part("rain") } else { 1.0 },
        bump_strength: if drizzle.on { drizzle.part("bump") } else { 1.0 },
        aqua_strength: if aqua.on {
            [aqua.part("jelly"), aqua.part("weed"), aqua.part("bubble"), aqua.part("spot")]
        } else {
            [0.0; 4]
        },
        annihilation_strength: if annihilation.on { annihilation.strength } else { 0.0 },
        drumhead_strength: if drumhead.on { [drumhead.part("beat"), drumhead.part("downbeat")] } else { [0.0; 2] },
        lens_tear_strength: if lens_tear.on { [lens_tear.part("beat"), lens_tear.part("downbeat")] } else { [0.0; 2] },
        diorama_strength: if diorama.on { diorama.strength } else { 0.0 },
        tempera_ink_strength: if tempera.on { tempera.strength } else { 0.0 },
        hanabi_beat_bursts_strength: if beat_bursts.on { beat_bursts.strength } else { 0.0 },
        hanabi_beat_pulse_strength: if beat_pulse.on { beat_pulse.strength } else { 0.0 },
        machi_neon_pulse_strength: if machi_neon.on { machi_neon.strength } else { 0.0 },
        machi_drum_ripple_strength: if machi_ripple.on { machi_ripple.strength } else { 0.0 },
        machi_screen_flash_strength: if machi_flash.on { machi_flash.strength } else { 0.0 },
        tune_actor_beat_strength: if tune_actor.on { tune_actor.strength } else { 0.0 },
        tune_actor_beat_playing: tune_actor.on,
    }
}

/// Build the frame's scene. `seed` is owned by the caller-visible state —
/// the iced app uses the track id string so Lumiere's light positions follow
/// the song; the host keeps one `String` buffer per state and rewrites it on
/// track change (see `crate::state::AppState::sync_track`).
pub fn scene<'a>(
    playback: &'a PlaybackView,
    cfg: &'a SceneConfig,
    seed: &'a str,
    portrait: Option<folia_visualizer_core::core::image::Handle>,
    handoff: Option<folia_visualizer::SceneHandoff<'a>>,
) -> Scene<'a> {
    let (title, artist, album, duration) = match playback.current() {
        Some(track) => (
            track.title.clone(),
            track.artist.clone().unwrap_or_default(),
            track.album.clone().unwrap_or_default(),
            (track.duration > 0.0).then_some(track.duration),
        ),
        None => (String::new(), String::new(), String::new(), None),
    };
    // The shared-background contract (iced shell `now_playing.rs` l128-134,
    // itself the port of the upstream stacking): a style whose entry opts into
    // the shared background drops its theme-fill so the shader behind shows
    // through — `backdrop: !shared`. Styles that paint their own paper
    // (still/nebbia/metaphor/machi) keep the fill and hide the background.
    // The probe needs the tuning loaded, exactly what the scene carries.
    let shared = cfg.style.shows_shared_background()
        || cfg.style == Style::Nebbia && cfg.tuning.choice(cfg.style.manifest(), "behind") == "backdrop";
    Scene {
        render_quality: cfg.render_quality,
        static_mode: cfg.static_mode,
        typography: cfg.typography.clone(),
        style: cfg.style,
        lyrics: playback.lyrics(),
        // Upstream: until the handoff completes the playback store still
        /// shows the OUTGOING song — at the outgoing element's own clock,
        /// which keeps advancing through the overlap. Without this the rail
        /// would read outgoing lyrics at the incoming deck's near-zero clock
        /// for the whole blend.
        time: if playback.automix_handoff_progress.is_some() {
            playback
                .blend_outgoing_position
                .map(|pos| (pos + playback.lyric_offset).max(0.0))
                .unwrap_or_else(|| playback.lyric_time())
        } else {
            playback.lyric_time()
        },
        duration,
        theme: &cfg.theme,
        daylight: cfg.daylight,
        smart_beat: smart_beat_frame(playback, &cfg.smart_beat),
        paused: !playback.is_playing(),
        font_scale: cfg.font_scale,
        seed,
        stage: None,
        tuning: cfg.tuning.clone(),
        backdrop: cfg.backdrop && !shared,
        title,
        artist,
        album,
        portrait,
        automix_handoff_progress: playback.automix_handoff_progress,
        handoff,
        preview: false,
        audio: playback.audio(),
        transparent: cfg.transparent,
        // Upstream VisualizerTune: showText && showHarmonySubtitle !== false && hasHarmony
        // reserves HARMONY_TOP_PX + 64 * subtitleFontScale. The rune scene has no separate
        // showText switch, so it follows the styles' always-on lyric display.
        cappella_custom: None,
        harmony_reserve_top: if cfg.show_harmony
            && playback.lyrics().lines.iter().any(|line| !line.background_vocals.is_empty())
        {
            folia_text_rune::producer::HARMONY_TOP_PX + 64.0 * cfg.subtitle_font_scale
        } else {
            0.0
        },
    }
}

#[cfg(test)]
mod tests {
    use folia_core::{BackgroundVocal, Line, Lyrics};

    use super::*;

    #[test]
    fn harmony_reserve_follows_upstream_presence_switch_and_scale() {
        let vocal = BackgroundVocal { text: "harmony".into(), start: 0.0, end: 1.0, ..BackgroundVocal::default() };
        let line =
            Line { text: "lead".into(), start: 0.0, end: 2.0, background_vocals: vec![vocal], ..Line::default() };
        let mut playback = PlaybackView::default();
        playback.set_lyrics(Some(Lyrics { lines: vec![line], ..Lyrics::default() }));
        let seed = "song";

        let cfg = SceneConfig::default();
        let with_harmony = scene(&playback, &cfg, seed, None, None);
        assert_eq!(with_harmony.harmony_reserve_top, 140.0);

        let mut cfg = SceneConfig::default();
        cfg.show_harmony = false;
        assert_eq!(scene(&playback, &cfg, seed, None, None).harmony_reserve_top, 0.0);

        let mut cfg = SceneConfig::default();
        cfg.subtitle_font_scale = 1.5;
        assert_eq!(scene(&playback, &cfg, seed, None, None).harmony_reserve_top, 172.0);

        let mut instrumental = PlaybackView::default();
        instrumental.set_lyrics(Some(Lyrics::default()));
        assert_eq!(scene(&instrumental, &SceneConfig::default(), seed, None, None).harmony_reserve_top, 0.0);
    }
}
