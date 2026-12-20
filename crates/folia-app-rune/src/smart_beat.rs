//! The smart-beat analysis producer: port of the iced shell's
//! `folia-ui/src/smart_beat.rs` State + `shell/smart_beat_sync.rs` wiring,
//! minus the iced stream plumbing — the rune host drains the worker's
//! update channel on the frame pump instead.
//!
//! Upstream truths preserved:
//! - analysis only runs while the mode is active AND the playing style
//!   consumes the source (`analysis_sources` per style, effect gating per
//!   user setting) — a style that never reads drums never pays for stems;
//! - `cached_only` unless the mode is On (Cached mode reads the analysis
//!   cache without running the models);
//! - partial drum hits drive effects while the full stem pass is still
//!   running, and are replaced when it lands;
//! - the payloads move with the song: a new track clears them until the
//!   worker answers.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

use folia_analysis::worker::{Event, Needs, Request, Update, Worker};
use folia_analysis::AnalysisData;
use folia_core::{AnalysisSources, AudioInput, BeatEvent, DrumHits, StemAnalysis};
use folia_store::{
    DIORAMA_RIPPLE, HANABI_BEAT_BURSTS, HANABI_BEAT_PULSE, MACHI_DRUM_RIPPLE, MACHI_NEON_PULSE, MACHI_SCREEN_FLASH,
    METAPHOR_ANNIHILATION, NEBBIA_AQUA_BEAT, NEBBIA_DRIZZLE_RIDE, PENDOLO_DRUMHEAD, SONNET_LENS_TEAR, SmartBeatSettings,
    TEMPERA_INK_FLASH, TUNE_ACTOR_BEAT,
};

use crate::playback::PlaybackView;

pub struct SmartBeatHost {
    models: PathBuf,
    database: PathBuf,
    worker: Option<Worker>,
    updates: Option<mpsc::Receiver<Update>>,
    /// The (track, needs) pair the worker was last asked for — a re-submit
    /// happens only when either changes, upstream's `active` guard.
    active: Option<(i64, Needs)>,
    ticket: u64,
    beats: Option<Arc<Vec<BeatEvent>>>,
    stems: Option<Arc<StemAnalysis>>,
    partial: Option<Arc<DrumHits>>,
}

impl SmartBeatHost {
    /// Point the host at the production model directory and analysis
    /// database — upstream ships both beside the executable/data dir. A
    /// missing model file is a first-class outcome (the worker reports
    /// it and effects stay silent), so wiring never gates on presence.
    pub fn configure(&mut self, models: PathBuf, database: PathBuf) {
        self.models = models;
        self.database = database;
    }

    pub fn new(models: PathBuf, database: PathBuf) -> Self {
        Self {
            models,
            database,
            worker: None,
            updates: None,
            active: None,
            ticket: 0,
            beats: None,
            stems: None,
            partial: None,
        }
    }

    /// Upstream State::needs — a source is requested only when some enabled
    /// effect consumes it.
    fn needs(settings: &SmartBeatSettings, sources: AnalysisSources) -> Needs {
        Needs {
            beats: sources.beats
                && (settings.effect(NEBBIA_AQUA_BEAT).on
                    || settings.effect(METAPHOR_ANNIHILATION).on
                    || settings.effect(SONNET_LENS_TEAR).on
                    || settings.effect(DIORAMA_RIPPLE).on
                    || settings.effect(HANABI_BEAT_BURSTS).on
                    || settings.effect(HANABI_BEAT_PULSE).on
                    || settings.effect(MACHI_NEON_PULSE).on
                    || settings.effect(TUNE_ACTOR_BEAT).on),
            stems: sources.stems
                && (settings.effect(NEBBIA_DRIZZLE_RIDE).on
                    || settings.effect(TEMPERA_INK_FLASH).on
                    || settings.effect(PENDOLO_DRUMHEAD).on
                    || settings.effect(MACHI_DRUM_RIPPLE).on
                    || settings.effect(MACHI_SCREEN_FLASH).on),
        }
    }

    fn cancel(&mut self, playback: &mut PlaybackView) {
        if self.active.take().is_some() {
            self.ticket = self.ticket.wrapping_add(1);
            if let Some(worker) = &mut self.worker {
                worker.cancel();
            }
        }
        if self.beats.is_some() || self.stems.is_some() || self.partial.is_some() {
            self.beats = None;
            self.stems = None;
            self.partial = None;
            playback.set_analysis(None, None, None);
        }
    }

    /// Upstream sync_smart_beat + State::sync, called on the frame pump.
    /// `sources` is the active style's analysis appetite; `track` is the
    /// playing track's id and path (local files only in the rune port).
    pub fn sync(
        &mut self,
        playback: &mut PlaybackView,
        settings: &SmartBeatSettings,
        sources: AnalysisSources,
        track: Option<(i64, PathBuf)>,
    ) {
        if !settings.mode.active() {
            self.cancel(playback);
            return;
        }
        let needs = Self::needs(settings, sources);
        if !needs.any() {
            self.cancel(playback);
            return;
        }
        let Some((track_id, path)) = track else {
            self.cancel(playback);
            return;
        };
        // Analysis only makes sense while the song is actually loaded.
        if !matches!(playback.status().state, folia_player::PlayerState::Playing | folia_player::PlayerState::Paused) {
            self.cancel(playback);
            return;
        }
        if self.active == Some((track_id, needs)) {
            return;
        }
        self.cancel(playback);
        self.ticket = self.ticket.wrapping_add(1);
        self.active = Some((track_id, needs));
        if self.worker.is_none() {
            match Worker::spawn(self.models.clone(), self.database.clone()) {
                Ok((worker, updates)) => {
                    self.worker = Some(worker);
                    self.updates = Some(updates);
                }
                Err(error) => {
                    tracing::error!(error = &error as &dyn std::error::Error, "cannot start music analysis");
                    return;
                }
            }
        }
        let input: AudioInput = path.into();
        if let Some(worker) = &mut self.worker
            && let Err(error) = worker.submit(Request {
                ticket: self.ticket,
                input,
                local_file: true,
                needs,
                cached_only: !settings.mode.may_analyse(),
            })
        {
            tracing::error!(error = &error as &dyn std::error::Error, "cannot request music analysis");
        }
    }

    /// Drain the worker's update channel into the playback view — the rune
    /// frame-pump equivalent of the iced stream feeding Message::SmartBeat.
    pub fn pump(&mut self, playback: &mut PlaybackView) {
        let mut stopped = false;
        let mut changed = false;
        if let Some(updates) = &self.updates {
            let mut events = Vec::new();
            while let Ok(update) = updates.try_recv() {
                events.push(update);
            }
            for update in events {
                if update.ticket != self.ticket || self.active.is_none() {
                    continue;
                }
                match update.event {
                    Event::Ready(AnalysisData::Beats(data)) => {
                        self.beats = Some(data);
                        changed = true;
                    }
                    Event::Ready(AnalysisData::Stems(data)) => {
                        self.stems = Some(data);
                        self.partial = None;
                        changed = true;
                    }
                    Event::PartialDrums(data) => {
                        self.partial = Some(data);
                        changed = true;
                    }
                    Event::Analysing(_) | Event::Progress(_) | Event::Finished => {}
                    Event::Failed(error) => {
                        tracing::debug!(error = %error, "music analysis failed");
                    }
                }
            }
        }
        if changed {
            // Upstream Snapshot: partial drums drive the effects until the
            // full stem pass replaces them.
            let drums = self
                .stems
                .as_ref()
                .and_then(|stems| stems.drums.clone())
                .map(Arc::new)
                .or_else(|| self.partial.clone());
            let vocal = self.stems.as_ref().map(|stems| Arc::new(stems.vocal.clone()));
            playback.set_analysis(self.beats.clone(), drums, vocal);
        }
        if stopped {
            self.worker = None;
            self.updates = None;
        }
    }
}
