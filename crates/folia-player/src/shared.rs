// Lock-free state shared by the control side, the decoder thread and the audio callback.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PlayerState {
    Idle,
    Playing,
    Paused,
    Ended,
    Failed,
}

impl PlayerState {
    fn from_u8(value: u8) -> PlayerState {
        match value {
            1 => PlayerState::Playing,
            2 => PlayerState::Paused,
            3 => PlayerState::Ended,
            4 => PlayerState::Failed,
            _ => PlayerState::Idle,
        }
    }
}

/// An `f64` stored as bits in an `AtomicU64`.
#[derive(Default)]
pub struct AtomicF64(AtomicU64);

impl AtomicF64 {
    pub fn load(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Acquire))
    }

    pub fn store(&self, value: f64) {
        self.0.store(value.to_bits(), Ordering::Release);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PositionEvent {
    pub frame: u64,
    pub base: f64,
    pub scale: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Handoff {
    pub serial: u64,
    pub frame: u64,
    pub frames: u64,
    pub base: f64,
    pub duration: f64,
}

pub struct Shared {
    state: AtomicU8,
    volume: AtomicU32,
    /// Transport fade position (1 = unity), written only by the output callback.
    transport_fade: AtomicU32,
    /// Gain the fade walks towards.
    transport_fade_target: AtomicU32,
    /// Linear rate per second of the walk (upstream uses linearRampToValueAtTime).
    transport_fade_rate: AtomicU32,
    /// Pause once the fade reaches silence (upstream fadeOutThen's timer).
    transport_pause_pending: AtomicBool,
    /// The playback-fade setting: off means transport changes apply instantly.
    transport_fade_enabled: AtomicBool,
    position_scale: AtomicF64,
    /// Seconds of the track at the first sample after the last flush.
    base: AtomicF64,
    /// Base the callback adopts when it acknowledges the pending flush.
    pending_base: AtomicF64,
    /// Frames the callback has played since the last flush.
    played_frames: AtomicU64,
    stream_frames: AtomicU64,
    flush_requested: AtomicU64,
    flush_done: AtomicU64,
    /// Set by the decoder once every sample of the track is in the ring buffer.
    pub decoder_done: AtomicBool,
    pub duration: AtomicF64,
    pub starved: AtomicBool,
    /// The device callback reports a stream-invalidating error here; the control side rebuilds output.
    output_reopen_needed: AtomicBool,
    /// The current decode lane's native sample rate, zero until the source has been opened.
    source_rate: AtomicU32,
    /// Output-side loudness normalization target, stored as f32 bits.
    loudness_gain_db: AtomicU32,
    /// Callbacks that ran dry mid-track since the last report, and the frames they filled with silence.
    underruns: AtomicU64,
    silent_frames: AtomicU64,
    output_sequence: AtomicU64,
    output_end_ns: AtomicU64,
    output_position: AtomicF64,
    output_generation: AtomicU64,
    handoff_sequence: AtomicU64,
    handoff_frame: AtomicU64,
    handoff_frames: AtomicU64,
    handoff_base: AtomicF64,
    handoff_duration: AtomicF64,
    handoff_epoch: AtomicU64,
    handoff_audible: AtomicU64,
    automix_progress: AtomicU64,
    /// Media seconds of the OUTGOING deck while a blend runs — upstream
    /// reads the outgoing element's clock directly for the pre-crossover
    /// lyric rail. u64::MAX is no-blend. Tracked exactly: media frames
    /// pulled from the outgoing lane (through the tempo stretch when bent),
    /// so a tempo-bent blend stays truthful.
    blend_outgoing_position: AtomicU64,
    automix_crossover: AtomicU64,
    // The transition cue — upstream automix/transitionCue.ts's channel,
    // seqlocked like the handoff: the wall-clock shape of the blend in
    // flight for the overlay ring, the flush epoch its cancellation.
    cue_sequence: AtomicU64,
    cue_seconds: AtomicF64,
    cue_crossover: AtomicF64,
    cue_period: AtomicF64,
    cue_plain: AtomicU64,
    cue_epoch: AtomicU64,
}

impl Shared {
    pub fn new() -> Self {
        let shared = Self {
            state: AtomicU8::new(PlayerState::Idle as u8),
            volume: AtomicU32::new(1f32.to_bits()),
            transport_fade: AtomicU32::new(1f32.to_bits()),
            transport_fade_target: AtomicU32::new(1f32.to_bits()),
            transport_fade_rate: AtomicU32::new(5f32.to_bits()),
            transport_pause_pending: AtomicBool::new(false),
            transport_fade_enabled: AtomicBool::new(false),
            position_scale: AtomicF64::default(),
            base: AtomicF64::default(),
            pending_base: AtomicF64::default(),
            played_frames: AtomicU64::new(0),
            stream_frames: AtomicU64::new(0),
            flush_requested: AtomicU64::new(0),
            flush_done: AtomicU64::new(0),
            decoder_done: AtomicBool::new(false),
            duration: AtomicF64::default(),
            starved: AtomicBool::new(false),
            output_reopen_needed: AtomicBool::new(false),
            source_rate: AtomicU32::new(0),
            loudness_gain_db: AtomicU32::new(0f32.to_bits()),
            underruns: AtomicU64::new(0),
            silent_frames: AtomicU64::new(0),
            output_sequence: AtomicU64::new(0),
            output_end_ns: AtomicU64::new(0),
            output_position: AtomicF64::default(),
            output_generation: AtomicU64::new(0),
            handoff_sequence: AtomicU64::new(0),
            handoff_frame: AtomicU64::new(0),
            handoff_frames: AtomicU64::new(0),
            handoff_base: AtomicF64::default(),
            handoff_duration: AtomicF64::default(),
            handoff_epoch: AtomicU64::new(0),
            handoff_audible: AtomicU64::new(0),
            automix_progress: AtomicU64::new(u64::MAX),
            blend_outgoing_position: AtomicU64::new(u64::MAX),
            automix_crossover: AtomicU64::new(0.5f64.to_bits()),
            cue_sequence: AtomicU64::new(0),
            cue_seconds: AtomicF64::default(),
            cue_crossover: AtomicF64::default(),
            cue_period: AtomicF64::default(),
            cue_plain: AtomicU64::new(0),
            cue_epoch: AtomicU64::new(0),
        };
        shared.position_scale.store(1.0);
        shared
    }

    pub fn state(&self) -> PlayerState {
        PlayerState::from_u8(self.state.load(Ordering::Acquire))
    }

    pub fn set_state(&self, state: PlayerState) {
        self.state.store(state as u8, Ordering::Release);
    }

    pub fn report_output_reopen_needed(&self) {
        self.output_reopen_needed.store(true, Ordering::Release);
    }

    pub fn take_output_reopen_needed(&self) -> bool {
        self.output_reopen_needed.swap(false, Ordering::AcqRel)
    }

    pub fn set_source_rate(&self, rate: u32) {
        self.source_rate.store(rate, Ordering::Release);
    }

    pub fn source_rate(&self) -> u32 {
        self.source_rate.load(Ordering::Acquire)
    }

    pub fn set_loudness_gain_db(&self, gain_db: f32) {
        self.loudness_gain_db.store(crate::loudness::sanitize_gain_db(gain_db).to_bits(), Ordering::Release);
    }

    pub fn loudness_gain_db(&self) -> f32 {
        f32::from_bits(self.loudness_gain_db.load(Ordering::Acquire))
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    /// Upstream PLAYBACK_FADE_SECONDS: one fixed length for both directions.
    pub const TRANSPORT_FADE_SECONDS: f32 = 0.2;

    pub fn transport_fade_enabled(&self) -> bool {
        self.transport_fade_enabled.load(Ordering::Relaxed)
    }

    pub fn set_transport_fade_enabled(&self, enabled: bool) {
        self.transport_fade_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn transport_fade(&self) -> f32 {
        f32::from_bits(self.transport_fade.load(Ordering::Relaxed))
    }

    /// Begin fading to silence; the output callback flips the player into
    /// Paused when the ramp completes (upstream's fade timer, sample-exact).
    pub fn start_fade_out(&self) {
        self.transport_fade_rate.store((1.0f32 / Self::TRANSPORT_FADE_SECONDS).to_bits(), Ordering::Relaxed);
        self.transport_fade_target.store(0f32.to_bits(), Ordering::Relaxed);
        self.transport_pause_pending.store(true, Ordering::Release);
    }

    /// Begin fading back up; any pending fade-out pause is cancelled, as
    /// upstream's cancelPendingPause turning around from the current gain.
    pub fn start_fade_in(&self) {
        self.transport_pause_pending.store(false, Ordering::Release);
        self.transport_fade_rate.store((1.0f32 / Self::TRANSPORT_FADE_SECONDS).to_bits(), Ordering::Relaxed);
        self.transport_fade_target.store(1f32.to_bits(), Ordering::Relaxed);
    }

    /// Track change: the new song must not start silent — snap to unity and
    /// drop any pending pause (upstream cancel/flush semantics).
    pub fn snap_fade_to_unity(&self) {
        self.transport_pause_pending.store(false, Ordering::Release);
        self.transport_fade.store(1f32.to_bits(), Ordering::Relaxed);
        self.transport_fade_target.store(1f32.to_bits(), Ordering::Relaxed);
    }

    /// Per-frame fade step, run in the output callback. Returns the current
    /// multiplier and completes a pending fade-out pause at silence.
    pub fn step_transport_fade(&self, sample_rate: u32) -> f32 {
        let position = f32::from_bits(self.transport_fade.load(Ordering::Relaxed));
        let target = f32::from_bits(self.transport_fade_target.load(Ordering::Relaxed));
        if position == target {
            return position;
        }
        let rate = f32::from_bits(self.transport_fade_rate.load(Ordering::Relaxed));
        let step = rate / sample_rate.max(1) as f32;
        let next = if target > position { (position + step).min(target) } else { (position - step).max(target) };
        self.transport_fade.store(next.to_bits(), Ordering::Relaxed);
        if next == 0.0 && self.transport_pause_pending.swap(false, Ordering::AcqRel) {
            self.set_state(crate::PlayerState::Paused);
        }
        next
    }

    pub fn set_volume(&self, volume: f32) {
        self.volume.store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// Starts a new output-to-media position segment. `played` is how many output frames of the
    /// segment have already finished in the callback batch that reached it.
    pub fn rebase_position(&self, base: f64, played: u64, scale: f64) {
        self.position_scale.store(if scale.is_finite() { scale.max(0.0) } else { 1.0 });
        self.base.store(base);
        self.played_frames.store(played, Ordering::Release);
    }

    pub fn position(&self, rate: u32) -> f64 {
        if self.flush_requested.load(Ordering::Acquire) != self.flush_done.load(Ordering::Acquire) {
            return self.pending_base.load();
        }
        // The output the device plays lags the counted input frames by the limiter's lookahead, so the
        // reported position does too (`latencyFrames()` in ShadeTube's clock). The count clamps at the
        // segment base while the first delayed frames are still silence.
        let latency = crate::limiter::latency_frames(rate);
        let heard = self.played_frames.load(Ordering::Acquire).saturating_sub(latency);
        self.base.load() + heard as f64 / f64::from(rate) * self.position_scale.load()
    }

    /// Asks the callback to drop buffered samples; playback then reports `base` as its position.
    pub fn request_flush(&self, base: f64) -> u64 {
        self.pending_base.store(base);
        self.flush_requested.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn flush_done(&self, epoch: u64) -> bool {
        self.flush_done.load(Ordering::Acquire) >= epoch
    }

    pub fn flush_pending(&self) -> bool {
        self.flush_requested.load(Ordering::Acquire) != self.flush_done.load(Ordering::Acquire)
    }

    /// Called by the audio callback: returns true when a flush is pending and marks it done.
    pub fn take_flush(&self) -> bool {
        let requested = self.flush_requested.load(Ordering::Acquire);
        if self.flush_done.load(Ordering::Acquire) == requested {
            return false;
        }
        self.base.store(self.pending_base.load());
        self.played_frames.store(0, Ordering::Release);
        self.stream_frames.store(0, Ordering::Release);
        self.flush_done.store(requested, Ordering::Release);
        true
    }

    pub fn add_played(&self, frames: u64) {
        self.played_frames.fetch_add(frames, Ordering::AcqRel);
    }

    pub fn add_stream_frames(&self, frames: u64) {
        self.stream_frames.fetch_add(frames, Ordering::AcqRel);
    }

    pub fn stream_frames(&self) -> u64 {
        self.stream_frames.load(Ordering::Acquire)
    }

    pub fn position_frames(&self) -> u64 {
        self.played_frames.load(Ordering::Acquire)
    }

    /// Non-destructive counters for the playback-stall investigation:
    /// frames the callback counted, underruns so far, whether the decoder
    /// reached the end of the input.
    pub fn diag_counters(&self) -> (u64, u64, bool) {
        (
            self.played_frames.load(Ordering::Acquire),
            self.underruns.load(Ordering::Relaxed),
            self.decoder_done.load(Ordering::Acquire),
        )
    }

    pub fn begin_handoff(&self, base: f64, duration: f64) {
        self.base.store(base);
        self.played_frames.store(0, Ordering::Release);
        if duration > 0.0 {
            self.duration.store(duration);
        }
    }

    pub fn schedule_handoff(&self, frame: u64, frames: u64, base: f64, duration: f64) {
        let epoch = self.flush_requested.load(Ordering::Acquire);
        self.handoff_sequence.fetch_add(1, Ordering::AcqRel);
        self.handoff_frame.store(frame, Ordering::Relaxed);
        self.handoff_frames.store(frames, Ordering::Relaxed);
        self.handoff_base.store(base);
        self.handoff_duration.store(duration);
        self.handoff_epoch.store(epoch, Ordering::Relaxed);
        self.handoff_sequence.fetch_add(1, Ordering::Release);
    }

    /// Publish the shape of a blend that just started — upstream
    /// `announceTransition`. `period` is seconds per beat of the outgoing
    /// track in output time, 0 when nothing measured a tempo. The flush
    /// epoch rides along so a cue whose blend was cut short reads dead.
    pub fn publish_cue(&self, seconds: f64, crossover: f64, period: f64, plain: bool) {
        let epoch = self.flush_requested.load(Ordering::Acquire);
        self.cue_sequence.fetch_add(1, Ordering::AcqRel);
        self.cue_seconds.store(seconds);
        self.cue_crossover.store(crossover);
        self.cue_period.store(period);
        self.cue_plain.store(u64::from(plain), Ordering::Relaxed);
        self.cue_epoch.store(epoch, Ordering::Relaxed);
        self.cue_sequence.fetch_add(1, Ordering::Release);
    }

    /// The published cue, or none while a write is in flight. The caller
    /// compares the epoch against the live flush counter — a mismatch is
    /// upstream's `announceTransition(null)`: the blend was cut short.
    pub fn cue(&self) -> Option<(u64, f64, f64, f64, bool, u64)> {
        let sequence = self.cue_sequence.load(Ordering::Acquire);
        if sequence == 0 || sequence % 2 != 0 {
            return None;
        }
        let seconds = self.cue_seconds.load();
        let crossover = self.cue_crossover.load();
        let period = self.cue_period.load();
        let plain = self.cue_plain.load(Ordering::Relaxed) != 0;
        let epoch = self.cue_epoch.load(Ordering::Relaxed);
        std::sync::atomic::fence(Ordering::Acquire);
        if self.cue_sequence.load(Ordering::Relaxed) != sequence {
            return None;
        }
        Some((sequence, seconds, crossover, period, plain, epoch))
    }

    pub fn cue_flush_epoch(&self) -> u64 {
        self.flush_requested.load(Ordering::Acquire)
    }

    pub fn handoff(&self) -> Option<Handoff> {
        let sequence = self.handoff_sequence.load(Ordering::Acquire);
        if sequence == 0 || sequence % 2 != 0 {
            return None;
        }
        let frame = self.handoff_frame.load(Ordering::Relaxed);
        let frames = self.handoff_frames.load(Ordering::Relaxed);
        let base = self.handoff_base.load();
        let duration = self.handoff_duration.load();
        let epoch = self.handoff_epoch.load(Ordering::Relaxed);
        std::sync::atomic::fence(Ordering::Acquire);
        if self.handoff_sequence.load(Ordering::Relaxed) != sequence {
            return None;
        }
        let flush = self.flush_requested.load(Ordering::Acquire);
        if epoch != flush || flush != self.flush_done.load(Ordering::Acquire) {
            return None;
        }
        Some(Handoff { serial: sequence / 2, frame, frames, base, duration })
    }

    pub fn mark_handoff_audible(&self, serial: u64) {
        self.handoff_audible.store(serial, Ordering::Release);
    }

    pub fn handoff_audible_serial(&self) -> u64 {
        self.handoff_audible.load(Ordering::Acquire)
    }

    pub fn set_automix_progress(&self, progress: Option<f64>) {
        let value = match progress {
            Some(progress) if progress.is_finite() => progress.clamp(0.0, 1.0).to_bits(),
            _ => u64::MAX,
        };
        self.automix_progress.store(value, Ordering::Release);
    }

    pub fn automix_progress(&self) -> Option<f64> {
        let value = self.automix_progress.load(Ordering::Acquire);
        (value != u64::MAX).then(|| f64::from_bits(value))
    }

    pub fn set_blend_outgoing_position(&self, position: Option<f64>) {
        let value = match position {
            Some(seconds) if seconds.is_finite() => f64::to_bits(seconds.max(0.0)),
            _ => u64::MAX,
        };
        self.blend_outgoing_position.store(value, Ordering::Release);
    }

    pub fn blend_outgoing_position(&self) -> Option<f64> {
        let value = self.blend_outgoing_position.load(Ordering::Acquire);
        (value != u64::MAX).then(|| f64::from_bits(value))
    }

    pub fn set_automix_crossover(&self, crossover: f64) {
        self.automix_crossover.store(crossover.to_bits(), Ordering::Release);
    }

    pub fn automix_crossover(&self) -> f64 {
        f64::from_bits(self.automix_crossover.load(Ordering::Acquire))
    }

    pub fn record_output(&self, playback_ns: u64, frames: u64, rate: u32) {
        if frames == 0 {
            return;
        }
        let end = playback_ns.saturating_add(frames.saturating_mul(1_000_000_000) / u64::from(rate));
        self.output_sequence.fetch_add(1, Ordering::AcqRel);
        self.output_end_ns.store(end, Ordering::Relaxed);
        self.output_position.store(
            self.base.load()
                + self.played_frames.load(Ordering::Relaxed) as f64 / f64::from(rate) * self.position_scale.load(),
        );
        self.output_generation.store(self.flush_done.load(Ordering::Relaxed), Ordering::Relaxed);
        self.output_sequence.fetch_add(1, Ordering::Release);
    }

    pub fn heard_position(&self, now_ns: u64, rate: u32) -> f64 {
        let requested = self.flush_requested.load(Ordering::Acquire);
        if requested != self.flush_done.load(Ordering::Acquire) || !self.started() {
            return self.pending_base.load();
        }
        loop {
            let sequence = self.output_sequence.load(Ordering::Acquire);
            if !sequence.is_multiple_of(2) {
                std::hint::spin_loop();
                continue;
            }
            let end = self.output_end_ns.load(Ordering::Relaxed);
            let position = self.output_position.load();
            let generation = self.output_generation.load(Ordering::Relaxed);
            std::sync::atomic::fence(Ordering::Acquire);
            if self.output_sequence.load(Ordering::Relaxed) != sequence {
                continue;
            }
            if generation != requested || self.flush_requested.load(Ordering::Acquire) != requested {
                return self.pending_base.load();
            }
            // `queued` is real output-device time; every output second carries `scale` media seconds,
            // so the still-unheard buffer must be scaled before it is subtracted from the media position.
            let scale = self.position_scale.load();
            let queued = end.saturating_sub(now_ns) as f64 / 1_000_000_000.0 * scale;
            // The recorded output position counts input frames; what is heard lags by the lookahead.
            let latency = crate::limiter::latency_frames(rate) as f64 / f64::from(rate) * scale;
            return (position - queued - latency).max(self.base.load()).min(self.position(rate));
        }
    }

    /// True once the callback has played anything since the last flush, so a seek's refill is not an underrun.
    pub fn started(&self) -> bool {
        self.played_frames.load(Ordering::Acquire) > 0
    }

    pub fn add_underrun(&self, frames: u64) {
        self.underruns.fetch_add(1, Ordering::Relaxed);
        self.silent_frames.fetch_add(frames, Ordering::Relaxed);
    }

    /// Returns and resets the underrun count and the silent frames since the last call.
    pub fn take_underruns(&self) -> (u64, u64) {
        (self.underruns.swap(0, Ordering::Relaxed), self.silent_frames.swap(0, Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_lags_the_counted_frames_by_the_limiter_lookahead() {
        let shared = Shared::new();
        let rate = 48_000;
        let latency = crate::limiter::latency_frames(rate);
        assert_eq!(latency, 240);
        shared.rebase_position(2.0, latency + 480, 1.0);
        // 480 frames past the lookahead at 48 kHz is 10 ms of heard audio after the base.
        assert!((shared.position(rate) - 2.01).abs() < 1e-9, "{}", shared.position(rate));
    }

    #[test]
    fn position_holds_at_the_base_while_the_delay_line_is_silence() {
        let shared = Shared::new();
        let rate = 48_000;
        shared.rebase_position(2.0, 100, 1.0);
        assert_eq!(shared.position(rate), 2.0);
    }

    #[test]
    fn position_scales_the_lookahead_with_the_playback_speed() {
        let shared = Shared::new();
        let rate = 48_000;
        let latency = crate::limiter::latency_frames(rate);
        shared.rebase_position(0.0, latency + 240, 2.0);
        // At 2x the remaining 240 frames cover twice the media time: 10 ms.
        assert!((shared.position(rate) - 0.01).abs() < 1e-9, "{}", shared.position(rate));
    }

    #[test]
    fn heard_position_subtracts_the_lookahead_besides_the_queued_output() {
        let shared = Shared::new();
        let rate = 48_000;
        let latency = crate::limiter::latency_frames(rate);
        shared.rebase_position(0.0, latency + 4800, 1.0);
        // The callback batch ends 20 ms in the future; half of it is still queued 10 ms from its end.
        let end_ns = 1_000_000_000u64;
        shared.record_output(end_ns - 20_000_000, 960, rate);
        let now = end_ns - 10_000_000;
        let heard = shared.heard_position(now, rate);
        // Input position 0.105 s minus 10 ms of queued output minus 5 ms of lookahead.
        assert!((heard - 0.09).abs() < 1e-3, "{heard}");
    }

    #[test]
    fn heard_position_scales_the_queued_output_with_the_playback_speed() {
        let shared = Shared::new();
        let rate = 48_000;
        let latency = crate::limiter::latency_frames(rate);
        shared.rebase_position(0.0, latency + 4800, 2.0);
        // Same batch geometry as the 1x test: 10 ms of real output still queued. At 2x those
        // frames cover 20 ms of media time, and the 5 ms lookahead covers 10 ms of media time.
        let end_ns = 1_000_000_000u64;
        shared.record_output(end_ns - 20_000_000, 960, rate);
        let heard = shared.heard_position(end_ns - 10_000_000, rate);
        // 4800 frames past the lookahead are 0.1 s of output, i.e. 0.2 s of media at 2x,
        // minus 20 ms of queued media time.
        assert!((heard - 0.18).abs() < 1e-3, "{heard}");
    }

    #[test]
    fn heard_position_scales_the_queued_output_below_unit_speed() {
        let shared = Shared::new();
        let rate = 48_000;
        let latency = crate::limiter::latency_frames(rate);
        shared.rebase_position(0.0, latency + 4800, 0.5);
        let end_ns = 1_000_000_000u64;
        shared.record_output(end_ns - 20_000_000, 960, rate);
        let heard = shared.heard_position(end_ns - 10_000_000, rate);
        // At 0.5x the 0.1 s of output past the lookahead covers 0.05 s of media,
        // minus 5 ms of queued media time.
        assert!((heard - 0.045).abs() < 1e-3, "{heard}");
    }
}

#[cfg(test)]
mod fade_tests {
    use super::*;

    #[test]
    fn fade_out_ramps_linearly_and_pauses_at_silence() {
        let shared = Shared::new();
        shared.set_state(crate::PlayerState::Playing);
        shared.start_fade_out();
        assert_eq!(shared.state(), crate::PlayerState::Playing);
        // At 48kHz, 0.2s is 9600 frames: mid-ramp the gain is near half.
        let mut mid = 1.0;
        for _ in 0..4800 {
            mid = shared.step_transport_fade(48_000);
        }
        assert!((mid - 0.5).abs() < 0.01, "mid ramp {mid}");
        assert_eq!(shared.state(), crate::PlayerState::Playing);
        let mut end = mid;
        for _ in 0..4800 {
            end = shared.step_transport_fade(48_000);
        }
        assert_eq!(end, 0.0);
        assert_eq!(shared.state(), crate::PlayerState::Paused, "pending pause fires at silence");
    }

    #[test]
    fn resume_turns_the_ramp_around_without_a_step() {
        let shared = Shared::new();
        shared.set_state(crate::PlayerState::Playing);
        shared.start_fade_out();
        for _ in 0..2400 {
            shared.step_transport_fade(48_000);
        }
        let at = shared.transport_fade();
        assert!(at > 0.6 && at < 0.9, "partway down {at}");
        shared.start_fade_in();
        // No step: the walk continues from the current position upwards.
        let next = shared.step_transport_fade(48_000);
        assert!(next >= at, "ramp turns around, not a jump to unity");
        for _ in 0..9600 * 2 {
            shared.step_transport_fade(48_000);
        }
        assert_eq!(shared.transport_fade(), 1.0);
        assert_eq!(shared.state(), crate::PlayerState::Playing, "no pause fired");
    }

    #[test]
    fn snap_to_unity_cancels_pending_pause() {
        let shared = Shared::new();
        shared.set_state(crate::PlayerState::Playing);
        shared.start_fade_out();
        for _ in 0..100 {
            shared.step_transport_fade(48_000);
        }
        shared.snap_fade_to_unity();
        assert_eq!(shared.transport_fade(), 1.0);
        for _ in 0..20_000 {
            shared.step_transport_fade(48_000);
        }
        assert_eq!(shared.state(), crate::PlayerState::Playing);
    }
}
