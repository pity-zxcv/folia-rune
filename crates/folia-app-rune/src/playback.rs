//! The playback connection point: iced-free playback state for the rune
//! host, built from real `folia-core` / `folia-player` types.
//!
//! ## Design (Stage 3 slice)
//!
//! The iced shell's `Playback` controller (`folia-ui/src/playback.rs`) is a
//! thousand-line type coupled to `iced::Task`, casting, the omni providers
//! and the store. None of that is reusable here directly — but its *read
//! surface*, everything `shell/view.rs` consults to build the visualizer
//! `Scene`, is small and framework-neutral:
//!
//! - the current [`Track`] (title/artist/album/id/duration),
//! - the current [`Lyrics`],
//! - [`Status`]: player state, position, duration,
//! - the per-frame [`AudioFrame`] loudness/spectrum tap,
//! - per-track lyric timeline offset and automix handoff progress.
//!
//! [`PlaybackView`] is that read surface as a plain struct with real types.
//! It is push-based: something mutates it and the scene built from it
//! changes. Who pushes is the host's business:
//!
//! - **now (mock-driven)**: tests and the skeleton drive it directly or
//!   through [`PlaybackView::tick`], which advances the position clock while
//!   playing — enough for every headless validation;
//! - **Stage 6 (real engine)**: an adapter over `folia_player::Player` (plus
//!   casting/omni routing later) implements [`PlaybackSource`] and is pumped
//!   once per frame before the scene is read. The trait is the seam; nothing
//!   else in the app knows whether the state is real.
//!
//! `lyric_time` semantics mirror the iced controller: player position plus
//! the per-track `lyricTimelineOffsetMs` shift, clamped at zero.

use std::sync::Arc;

use folia_core::{AudioFrame, BeatEvent, DrumHits, Lyrics, Track, VocalEnvelope};
pub use folia_player::Status;
use folia_player::PlayerState;

/// The playback read surface the visualizer scene consumes. Clone-heavy by
/// design in the skeleton; the Stage 6 adapter decides what actually needs
/// `Arc`.
pub struct PlaybackView {
    track: Option<Track>,
    lyrics: Option<Lyrics>,
    status: Status,
    audio: AudioFrame,
    /// Seconds the lyrics timeline is moved later for the current song.
    pub lyric_offset: f64,
    /// User's sidecar format preference order (upstream localLyricFormatOrder,
    /// normalized). Synced from settings by the app shell.
    pub lyric_format_order: Vec<&'static str>,
    /// Serialized lyric line rules JSON (settings.lyrics.filter_rules_json),
    /// synced by the host so track ingestion can apply them.
    pub lyric_filter_rules_json: String,
    /// Staff credit policy trio (settings.lyrics.staff_*), synced by the host.
    pub lyric_staff_policy: String,
    /// The library's instrumental mark for the current track, synced by
    /// the host before set_track so ingestion sees it.
    pub track_pure_music: bool,
    pub lyric_staff_absorb_mode: String,
    pub lyric_staff_min_dwell_seconds: f64,
    /// Automix song-handoff progress while a blend runs.
    pub automix_handoff_progress: Option<f64>,
    /// The OUTGOING deck's media position while a blend runs — upstream
    /// reads the outgoing element's clock directly: the pre-crossover lyric
    /// rail keeps reading the outgoing song at its own advancing clock.
    pub blend_outgoing_position: Option<f64>,
    /// Decoded cover art or uploaded portrait for the playing song, pushed
    /// by the host once artwork arrives (the iced shell decodes through the
    /// catalog/artwork pipeline; the Stage 6 adapter will reuse those
    /// decoders — they are framework-neutral). Scene construction turns
    /// this into the visualizer's image handle.
    portrait: Option<PortraitPixels>,
    /// Smart-beat analysis for the playing song. In production these arcs
    /// come out of the folia-acoustics analysis cache (the iced shell's
    /// `smart_beat` worker orchestrates analysis, settings decide which
    /// style effects consume them). The skeleton passes data straight
    /// through when present; effect gating is settings work for Stage 4.
    pub beats: Option<Arc<Vec<BeatEvent>>>,
    pub drums: Option<Arc<DrumHits>>,
    pub vocal: Option<Arc<VocalEnvelope>>,
    empty_lyrics: Lyrics,
}

/// Decoded artwork as straight RGBA8 pixels.
#[derive(Clone)]
pub struct PortraitPixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl Default for PlaybackView {
    fn default() -> Self {
        Self {
            track: None,
            lyrics: None,
            status: Status { state: PlayerState::Idle, position: 0.0, duration: 0.0 },
            audio: AudioFrame::SILENT,
            lyric_offset: 0.0,
            lyric_format_order: vec!["lrc", "vtt", "ttml", "qrc", "yrc", "krc"],
            lyric_filter_rules_json: String::new(),
            lyric_staff_policy: "smart".to_owned(),
            track_pure_music: false,
            lyric_staff_absorb_mode: "off".to_owned(),
            lyric_staff_min_dwell_seconds: 1.5,
            automix_handoff_progress: None,
            blend_outgoing_position: None,
            portrait: None,
            beats: None,
            drums: None,
            vocal: None,
            empty_lyrics: Lyrics::default(),
        }
    }
}

impl PlaybackView {
    pub fn current(&self) -> Option<&Track> {
        self.track.as_ref()
    }

    /// Lyrics of the playing song; the empty set while nothing is loaded,
    /// matching the iced shell's `empty_lyrics` fallback so styles never
    /// branch on `None`.
    pub fn lyrics(&self) -> &Lyrics {
        self.lyrics.as_ref().unwrap_or(&self.empty_lyrics)
    }

    /// The empty lyric document itself. The home wall keeps the player
    /// visualizer mounted upstream but passes `showText=false`, so the host
    /// suppresses lyric text there without discarding the playing track's
    /// stored lyrics.
    pub fn suppressed_lyrics(&self) -> &Lyrics {
        &self.empty_lyrics
    }

    /// The loaded lyrics when a song has them; Folium distinguishes absent
    /// lyrics from an empty lyric document.
    pub(crate) fn lyrics_snapshot(&self) -> Option<&Lyrics> {
        self.lyrics.as_ref()
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn audio(&self) -> &AudioFrame {
        &self.audio
    }

    pub fn is_playing(&self) -> bool {
        self.status.state == PlayerState::Playing
    }

    /// What the visualizer animates to: position plus the per-track lyric
    /// timeline shift. `seek` clamps negative positions at zero; match that.
    pub fn lyric_time(&self) -> f64 {
        (self.status.position + self.lyric_offset).max(0.0)
    }

    /// Lyric resolution for one track path — the ingestion chain of
    /// set_track extracted so the staff-policy and line-rule cycles can
    /// re-apply without a track change, upstream's live re-apply shape.
    pub(crate) fn resolve_lyrics(&self, path: &std::path::Path) -> Option<Lyrics> {
        // Upstream: a song marked instrumental is never auto-matched —
        // rust ingestion is entirely automatic, so the mark empties the
        // whole pipeline.
        if self.track_pure_music {
            return None;
        }
        folia_library::lyrics::lyrics_for_ordered(path, &self.lyric_format_order)
    // Upstream createLyricsSetter order: the listener's line
    // rules run first (explicit user instruction), then the
    // pure-music check empties notice-only lyrics so the
    // visualizer takes the instrumental path. Rules apply at
    // ingestion here; upstream re-applies live on rule edits
    // without re-fetching — a documented approximation, rule
    // edits take effect on the next track change.
    .map(|lyrics| {
        let rules = folia_lyrics::parse_rules_json(&self.lyric_filter_rules_json);
        let compiled = folia_lyrics::compile_rules(&rules);
        let ruled = folia_lyrics::apply_line_rules(&lyrics, &compiled);
        // Upstream order: line rules first, then the staff
        // policy — applyLyricStaffPolicy(applyLyricLineRules()).
        folia_lyrics::apply_lyric_staff_policy(
            &ruled,
            match self.lyric_staff_policy.as_str() {
                "keep" => folia_lyrics::StaffPolicy::Keep,
                "hide" => folia_lyrics::StaffPolicy::Hide,
                _ => folia_lyrics::StaffPolicy::Smart,
            },
            match self.lyric_staff_absorb_mode.as_str() {
                "before" => folia_lyrics::AbsorbMode::Before,
                "both" => folia_lyrics::AbsorbMode::Both,
                _ => folia_lyrics::AbsorbMode::Off,
            },
            self.lyric_staff_min_dwell_seconds,
        )
    })
    .filter(|lyrics| !folia_lyrics::is_pure_music_lyric_lines(&lyrics.lines))
    .map(|mut lyrics| {
        // Upstream createLyricsSetter's chorus chain for local
        // files: existing marks (songPart, .fia) keep; otherwise
        // text-frequency guessing over the lines themselves.
        // Provider range sources are online-only upstream.
        if !lyrics.lines.iter().any(|line| line.is_chorus) {
            let rebuild = lyrics
                .lines
                .iter()
                .map(|line| format!("[00:00.00]{}", line.text))
                .collect::<Vec<_>>()
                .join("
");
            folia_lyrics::mark_chorus_text(&mut lyrics, &rebuild);
        }
        lyrics
    })
    .map(|lyrics| {
        // Upstream order: auto word segmentation is baked
        // last, so it sees the lines that survived filtering.
        // The per-song override records it complements have
        // no rust surface yet; icu-folia covers the default.
        folia_lyrics::apply_auto_word_segmentation(&lyrics)
    })
    }

    /// The display-time filter chain of upstream createLyricsSetter, shared by
    /// local ingestion and the online landing paths: the listener's line rules
    /// first, then the staff-credit policy over what survives, then the
    /// pure-music check emptying notice-only lyrics. Chorus decoration and word
    /// segmentation are source-specific and stay in their own paths.
    pub(crate) fn apply_display_filters(&self, lyrics: Lyrics) -> Option<Lyrics> {
        let rules = folia_lyrics::parse_rules_json(&self.lyric_filter_rules_json);
        let compiled = folia_lyrics::compile_rules(&rules);
        let ruled = folia_lyrics::apply_line_rules(&lyrics, &compiled);
        let staffed = folia_lyrics::apply_lyric_staff_policy(
            &ruled,
            match self.lyric_staff_policy.as_str() {
                "keep" => folia_lyrics::StaffPolicy::Keep,
                "hide" => folia_lyrics::StaffPolicy::Hide,
                _ => folia_lyrics::StaffPolicy::Smart,
            },
            match self.lyric_staff_absorb_mode.as_str() {
                "before" => folia_lyrics::AbsorbMode::Before,
                "both" => folia_lyrics::AbsorbMode::Both,
                _ => folia_lyrics::AbsorbMode::Off,
            },
            self.lyric_staff_min_dwell_seconds,
        );
        if folia_lyrics::is_pure_music_lyric_lines(&staffed.lines) {
            None
        } else {
            Some(staffed)
        }
    }

    /// Re-run lyric ingestion for the current track — upstream re-applies
    /// rules and the staff policy live on settings edits without re-fetching.
    pub fn reload_lyrics(&mut self) {
        let Some(track) = self.track.clone() else { return };
        self.lyrics = self.resolve_lyrics(&track.path);
    }

    // --- push surface: the engine adapter (or a test) writes through here ---

    pub fn set_track(&mut self, track: Option<Track>) {
        if let Some(t) = &track {
            if self.track.as_ref().map(|old| old.id) != Some(t.id) {
                // Track change resets the song-scoped shift, as the iced
                // controller restores offsets per track.
                self.lyric_offset = 0.0;
                self.automix_handoff_progress = None;
                self.blend_outgoing_position = None;
                self.portrait = None;
                self.beats = None;
                self.drums = None;
                self.vocal = None;
                // Lyric ingestion: sidecar first, embedded second (the library
                // crate's resolution order). Synchronous for now — upstream
                // resolves async and flashes lyrics in when they land, which
                // the engine adapter's threading will own; a host that pushes
                // its own lyrics still wins because set_lyrics overwrites.
                self.lyrics = self.resolve_lyrics(&t.path);
            }
        } else {
            self.lyrics = None;
        }
        self.track = track;
    }

    pub fn set_lyrics(&mut self, lyrics: Option<Lyrics>) {
        self.lyrics = lyrics;
    }

    pub fn apply_status(&mut self, status: Status) {
        self.status = status;
    }

    pub fn set_audio(&mut self, audio: AudioFrame) {
        self.audio = audio;
    }

    pub fn portrait(&self) -> Option<&PortraitPixels> {
        self.portrait.as_ref()
    }

    pub fn set_portrait(&mut self, portrait: Option<PortraitPixels>) {
        self.portrait = portrait;
    }

    /// Analysis payloads move with the song; the host sets all three
    /// together when the analysis cache answers for the current track.
    pub fn set_analysis(
        &mut self,
        beats: Option<Arc<Vec<BeatEvent>>>,
        drums: Option<Arc<DrumHits>>,
        vocal: Option<Arc<VocalEnvelope>>,
    ) {
        self.beats = beats;
        self.drums = drums;
        self.vocal = vocal;
    }

    /// Mock/clock driver: advance the position by `dt` seconds while
    /// playing. The real engine never calls this — it owns the clock and
    /// pushes [`PlaybackView::apply_status`] instead.
    pub fn tick(&mut self, dt: f64) {
        if self.is_playing() {
            self.status.position = (self.status.position + dt).min(self.status.duration.max(self.status.position));
        }
    }
}

/// The Stage 6 seam: the real engine adapter implements this over
/// `folia_player::Player` (routing, casting, automix); the skeleton's mocks
/// implement it over nothing. The host pumps it once per frame before
/// reading the scene.
pub trait PlaybackSource: Send + 'static {
    fn refresh(&mut self, view: &mut PlaybackView);
}

/// A source that never changes the view: the state a test or the skeleton
/// pushed is what renders.
pub struct StaticSource;

impl PlaybackSource for StaticSource {
    fn refresh(&mut self, _view: &mut PlaybackView) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64) -> Track {
        Track { id, title: format!("t{id}"), duration: 100.0, ..Track::default() }
    }

    #[test]
    fn lyric_time_applies_offset_and_clamps() {
        let mut view = PlaybackView::default();
        view.apply_status(Status { state: PlayerState::Playing, position: 10.0, duration: 100.0 });
        assert!((view.lyric_time() - 10.0).abs() < 1e-9);
        view.lyric_offset = 1.5;
        assert!((view.lyric_time() - 11.5).abs() < 1e-9);
        view.lyric_offset = -20.0;
        assert_eq!(view.lyric_time(), 0.0);
    }

    #[test]
    fn track_change_resets_song_scoped_state() {
        let mut view = PlaybackView::default();
        view.set_track(Some(track(1)));
        view.lyric_offset = 2.0;
        view.automix_handoff_progress = Some(0.5);
        view.set_track(Some(track(1)));
        assert_eq!(view.lyric_offset, 2.0, "same track keeps the offset");
        view.set_track(Some(track(2)));
        assert_eq!(view.lyric_offset, 0.0);
        assert_eq!(view.automix_handoff_progress, None);
    }

    #[test]
    fn tick_advances_only_while_playing() {
        let mut view = PlaybackView::default();
        view.apply_status(Status { state: PlayerState::Paused, position: 5.0, duration: 100.0 });
        view.tick(1.0);
        assert_eq!(view.status().position, 5.0);
        view.apply_status(Status { state: PlayerState::Playing, position: 5.0, duration: 6.0 });
        view.tick(1.0);
        assert_eq!(view.status().position, 6.0);
        view.tick(1.0);
        assert_eq!(view.status().position, 6.0, "position clamps at duration");
    }

    #[test]
    fn empty_lyrics_fallback() {
        let view = PlaybackView::default();
        assert!(view.lyrics().lines.is_empty());
    }
}
