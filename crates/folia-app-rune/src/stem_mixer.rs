// The stem mixer controller, ported from upstream useStemMixer.ts (the iced copy in
// folia-ui is the reference; this is the rune host's copy, identical logic): while the mixer is enabled and
// automix is off, it follows the playhead on a 500 ms tick, keeps a moving window of separated chunks
// in the player, starts or restarts separation passes at the coverage frontier, and derives the
// one-line status shown in the audio effect window.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use folia_analysis::stem_mixer::{self, Command, Event, StemScheduler};
use folia_analysis::worker::representation_key;
use folia_core::AudioInput;
use folia_player::Player;

/// Chunks and playhead positions are counted at the stem rate, upstream STEM_RATE.
pub const STEM_RATE: f64 = 44_100.0;

const RETRY_ATTEMPTS: usize = 4;
const RETRY_DELAY: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StemMixerBlock {
    /// Smart transitions take over the same playback; upstream offers to turn automix off instead.
    Automix,
    /// No usable GPU or bundled stem model on this device, discovered on the first pass.
    NoGpu,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StemMixerPhase {
    Off,
    Blocked(StemMixerBlock),
    /// Enabled but nothing to separate yet: no playing track, no readable input, or no output.
    Waiting,
    /// Separating; the playhead range still plays as recorded.
    Separating,
    /// Stems are in effect at the playhead.
    Ready,
    /// Speed or pitch shift bypasses the mixer; the track plays as recorded.
    NotFollowing,
    /// Longer than twenty minutes; never separated.
    TooLong,
    /// This track cannot be separated and retries ran out; a seek tries again.
    Failed,
}

/// Everything the controller needs from playback on one tick, so the struct stays testable
/// without a real player.
pub struct TickContext<'a> {
    pub player: Option<&'a mut Player>,
    /// The playhead in 44.1 kHz samples of the heard timeline.
    pub head: usize,
    /// Whole track length in 44.1 kHz samples, when the duration metadata is known.
    pub duration: Option<usize>,
    pub input: Option<AudioInput>,
    pub local_file: bool,
    pub enabled: bool,
    pub automix: bool,
    /// Speed or transpose bypass mixing in the render path; reported as not-following while playing.
    pub bypassed: bool,
    pub playing: bool,
    pub seek_revision: u64,
}

pub struct Controller {
    models: Option<PathBuf>,
    scheduler: Option<StemScheduler>,
    events: Option<mpsc::Receiver<Event>>,
    key: Option<String>,
    generation: u64,
    task: Option<usize>,
    total: Option<usize>,
    failed: bool,
    failures: usize,
    retry_at: Option<Instant>,
    too_long: bool,
    unavailable: bool,
    covered: Vec<(usize, usize)>,
    key_for: Option<(std::path::PathBuf, bool, String)>,
    loaded: Option<u64>,
    last_seek: u64,
    phase: StemMixerPhase,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            models: None,
            scheduler: None,
            events: None,
            key: None,
            generation: 0,
            task: None,
            total: None,
            failed: false,
            failures: 0,
            retry_at: None,
            too_long: false,
            unavailable: false,
            covered: Vec::new(),
            key_for: None,
            loaded: None,
            last_seek: 0,
            phase: StemMixerPhase::Off,
        }
    }
}

impl Controller {
    /// The analysis models directory, handed down once from the shell: the scheduler is only spawned
    /// when the mixer first becomes active, so machines that never enable it pay nothing.
    pub fn set_models(&mut self, models: PathBuf) {
        self.models = Some(models);
    }

    pub fn phase(&self) -> StemMixerPhase {
        self.phase
    }

    /// The player object was rebuilt (output recovery): its chunk store is empty, so everything
    /// derived from fed chunks is rewound and the pass restarts from the playhead.
    pub fn reset_progress(&mut self) {
        self.task = None;
        self.total = None;
        self.covered.clear();
        self.loaded = None;
        self.failed = false;
        self.retry_at = None;
        if let Some(scheduler) = &self.scheduler {
            scheduler.send(Command::Invalidate);
        }
    }

    fn unload(&mut self, player: Option<&mut Player>) {
        self.task = None;
        self.total = None;
        self.failed = false;
        self.failures = 0;
        self.retry_at = None;
        self.too_long = false;
        self.covered.clear();
        if let Some(scheduler) = &self.scheduler {
            scheduler.send(Command::Invalidate);
        }
        if let Some(player) = player {
            player.stem_mixer_stop();
        }
    }

    /// One controller tick, mirroring upstream: keep the window, restart or start the pass at the
    /// coverage frontier, then derive the status line.
    pub fn tick(&mut self, mut context: TickContext) {
        // A seek re-arms a failed track, as upstream's seeked listener does.
        if context.seek_revision != self.last_seek {
            self.last_seek = context.seek_revision;
            self.failed = false;
        }
        // The representation key is a file stat plus a hash: memoize it per input path, ticks are
        // frame-rate in this application rather than upstream's 500 ms interval.
        let key = context.input.as_ref().and_then(|input| {
            if let Some((path, local, key)) = &self.key_for
                && *path == input.path
                && *local == context.local_file
            {
                return Some(key.clone());
            }
            let key = representation_key(input, context.local_file).ok();
            if let Some(key) = &key {
                self.key_for = Some((input.path.clone(), context.local_file, key.clone()));
            }
            key
        });
        // Track change, or the input went away: unload the pass and the chunks of the previous key.
        if key != self.key {
            self.unload(context.player.as_deref_mut());
            self.key = key;
            self.generation = self.generation.wrapping_add(1).max(1);
        }
        let input = context.input.clone();
        let active = context.enabled && !context.automix && !self.unavailable;
        if !context.enabled {
            self.phase = StemMixerPhase::Off;
        } else if context.automix {
            self.phase = StemMixerPhase::Blocked(StemMixerBlock::Automix);
        } else if self.unavailable {
            self.phase = StemMixerPhase::Blocked(StemMixerBlock::NoGpu);
        }
        if !active {
            if self.task.is_some() || !self.covered.is_empty() {
                self.unload(context.player.as_deref_mut());
            }
            return;
        }
        let head = context.head;
        // The duration metadata decides the too-long status before any output or decode work, as
        // upstream reports it straight from the track's duration.
        let cap = stem_mixer::MAX_SECONDS * STEM_RATE as usize;
        if self.too_long || context.duration.is_some_and(|duration| duration > cap) {
            if !self.too_long {
                self.unload(context.player.as_deref_mut());
                self.too_long = true;
            }
            self.phase = StemMixerPhase::TooLong;
            return;
        }
        let Some(player) = context.player.as_deref_mut() else {
            self.phase = StemMixerPhase::Waiting;
            return;
        };
        if context.input.is_none() {
            self.phase = StemMixerPhase::Waiting;
            return;
        }
        if self.loaded != Some(self.generation) {
            player.stem_mixer_load(self.generation);
            self.loaded = Some(self.generation);
        }
        if let Some(scheduler) = &self.scheduler {
            scheduler.set_playhead(head as f64);
        }
        player.stem_mixer_keep(head.saturating_sub(stem_mixer::BEHIND), head + stem_mixer::KEEP_AHEAD);
        self.prune(head);
        self.drain(player);
        if self.retry_at.is_some_and(|at| at <= Instant::now()) {
            self.failed = false;
            self.retry_at = None;
        }
        let here = self.covered.iter().find(|(from, to)| *from <= head && head < *to).copied();
        let frontier = here.map_or(head, |(_, to)| to);
        if let Some(reached) = self.task {
            // Joined while the playhead rides contiguous coverage into the pass, or waits within
            // JUMP_AHEAD ahead of where it is separating; anything else restarts at the frontier.
            let joined = if let Some((_, to)) = here {
                to >= reached
            } else {
                head >= reached && head <= reached + stem_mixer::JUMP_AHEAD
            };
            if !joined {
                self.start_task(input.as_ref(), frontier);
            }
        } else if !self.failed && self.total.is_none_or(|total| frontier < total) && frontier < head + stem_mixer::AHEAD
        {
            self.start_task(input.as_ref(), frontier);
        }
        // The status line, in upstream order: failure first while uncovered, then separation
        // progress, then the bypass notice, and finally the mixed state.
        self.phase = if self.failed && here.is_none() {
            if self.retry_at.is_some() { StemMixerPhase::Waiting } else { StemMixerPhase::Failed }
        } else if here.is_none() {
            if self.task.is_some() { StemMixerPhase::Separating } else { StemMixerPhase::Waiting }
        } else if context.playing && context.bypassed {
            StemMixerPhase::NotFollowing
        } else {
            StemMixerPhase::Ready
        };
    }

    /// Feeds queued scheduler events into the player: chunks extend coverage, pass outcomes drive
    /// the retry counter exactly as upstream's runTrackStems resolution does.
    fn drain(&mut self, player: &mut Player) {
        let Some(events) = &self.events else { return };
        let mut pending = Vec::new();
        while let Ok(event) = events.try_recv() {
            pending.push(event);
        }
        for event in pending {
            match event {
                Event::Chunk { generation, chunk } => {
                    if generation != self.generation {
                        continue;
                    }
                    let range = (chunk.from, chunk.to);
                    if player.stem_mixer_add_chunk(chunk) {
                        tracing::debug!(from = range.0, to = range.1, "stem mixer chunk accepted");
                        // The pass's production frontier follows every accepted chunk, as upstream's
                        // mine.reached does; the joined check depends on it when playback outruns
                        // separation.
                        if let Some(reached) = self.task {
                            self.task = Some(reached.max(range.1));
                        }
                        self.cover(range);
                        self.failures = 0;
                    }
                }
                Event::PassEnd { generation, reached, total } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.task = None;
                    self.total = Some(total);
                    if reached < total {
                        self.fail();
                    }
                }
                Event::Failed { generation } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.task = None;
                    self.fail();
                }
                Event::TooLong { generation } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.task = None;
                    self.too_long = true;
                }
                Event::Unavailable => {
                    self.unavailable = true;
                    self.task = None;
                }
            }
        }
    }

    fn fail(&mut self) {
        self.failed = true;
        self.failures += 1;
        if self.failures < RETRY_ATTEMPTS && self.retry_at.is_none() {
            self.retry_at = Some(Instant::now() + RETRY_DELAY);
        }
    }

    /// Records one accepted chunk interval, merging overlapping or touching ranges: production is
    /// contiguous within a pass, while a restart behind the playhead opens a disjoint range.
    fn cover(&mut self, range: (usize, usize)) {
        self.covered.push(range);
        self.covered.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(self.covered.len());
        for range in self.covered.drain(..) {
            if let Some(last) = merged.last_mut()
                && range.0 <= last.1
            {
                last.1 = last.1.max(range.1);
                continue;
            }
            merged.push(range);
        }
        self.covered = merged;
    }

    /// Applies the same keep window the player got, so coverage never claims samples the player
    /// has already dropped.
    fn prune(&mut self, head: usize) {
        let keep_from = head.saturating_sub(stem_mixer::BEHIND);
        let keep_to = head + stem_mixer::KEEP_AHEAD;
        self.covered = self
            .covered
            .drain(..)
            .filter_map(|(from, to)| {
                let from = from.max(keep_from);
                let to = to.min(keep_to);
                (from < to).then_some((from, to))
            })
            .collect();
    }

    /// A cloneable handle to the shared separation scheduler, spawning it on first use. The automix
    /// window preparer takes this even when the mixer itself is off: separation serves both, and a
    /// machine that never uses either pays nothing because nothing ever asks.
    pub fn scheduler(&mut self) -> Option<StemScheduler> {
        if self.scheduler.is_none() {
            let models = self.models.clone()?;
            match StemScheduler::spawn(models) {
                Ok((scheduler, events)) => {
                    self.scheduler = Some(scheduler);
                    self.events = Some(events);
                }
                Err(error) => {
                    tracing::error!(error = &error as &dyn std::error::Error, "cannot start stem separation");
                    return None;
                }
            }
        }
        self.scheduler.clone()
    }

    fn start_task(&mut self, input: Option<&AudioInput>, from: usize) {
        let (Some(input), Some(key)) = (input.cloned(), self.key.clone()) else { return };
        if self.scheduler.is_none() {
            let Some(models) = self.models.clone() else { return };
            match StemScheduler::spawn(models) {
                Ok((scheduler, events)) => {
                    self.scheduler = Some(scheduler);
                    self.events = Some(events);
                }
                Err(error) => {
                    tracing::error!(error = &error as &dyn std::error::Error, "cannot start stem mixer separation");
                    self.unavailable = true;
                    return;
                }
            }
        }
        if let Some(scheduler) = &self.scheduler {
            self.task = Some(from);
            scheduler.send(Command::Start { generation: self.generation, key, input, from });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> TickContext<'static> {
        TickContext {
            player: None,
            head: 0,
            duration: Some(60 * STEM_RATE as usize),
            input: None,
            local_file: true,
            enabled: true,
            automix: false,
            bypassed: false,
            playing: true,
            seek_revision: 0,
        }
    }

    #[test]
    fn disabled_mixer_reports_off() {
        let mut controller = Controller::default();
        let mut context = context();
        context.enabled = false;
        controller.tick(context);
        assert_eq!(controller.phase(), StemMixerPhase::Off);
    }

    #[test]
    fn automix_blocks_the_mixer() {
        let mut controller = Controller::default();
        let mut context = context();
        context.automix = true;
        controller.tick(context);
        assert_eq!(controller.phase(), StemMixerPhase::Blocked(StemMixerBlock::Automix));
    }

    #[test]
    fn long_tracks_report_too_long_before_any_decode() {
        let mut controller = Controller::default();
        let mut context = context();
        context.duration = Some((stem_mixer::MAX_SECONDS + 60) * STEM_RATE as usize);
        // Without a player the mixer would wait; the cap wins over the missing output.
        controller.tick(context);
        assert_eq!(controller.phase(), StemMixerPhase::TooLong);
    }

    #[test]
    fn coverage_merges_contiguous_production() {
        let mut controller = Controller::default();
        controller.cover((100, 200));
        controller.cover((200, 300));
        assert_eq!(controller.covered, vec![(100, 300)]);
        controller.cover((500, 600));
        assert_eq!(controller.covered, vec![(100, 300), (500, 600)]);
    }

    #[test]
    fn prune_trims_coverage_to_the_keep_window() {
        let mut controller = Controller::default();
        controller.covered = vec![(0, stem_mixer::KEEP_AHEAD * 2)];
        controller.prune(0);
        assert_eq!(controller.covered, vec![(0, stem_mixer::KEEP_AHEAD)]);
    }
}
