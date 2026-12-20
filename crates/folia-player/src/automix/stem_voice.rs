// crates/folia-player/src/automix/stem_voice.rs
// The stem voices of one transition, prepared when the renderer is created and rendered
// sample-accurately on the decoder thread. Ports upstream automixSession's scheduleStemGesture:
// the per-stem curves REPLACE the master crossfade across the overlap, the element hands over to
// the stems with an 8ms splice, and the sum of both decks passes through the memoryless soft
// limiter. No tempo bend runs during a stem gesture, exactly as upstream.

use std::sync::Arc;

use folia_core::{STEM_WINDOW_RATE, StemWindow};

use crate::automix::expansion::{ExpansionPlan, expansion_mask, plan_expansion, render_expansion};
use crate::automix::soft_limit::soft_limit;
use crate::automix::stem_gesture::{
    CELL_SEC, IncomingHints, OTHER_SWEEP_END, OTHER_SWEEP_HZ, StemCurves, StemHandover, curve_at, envelope_of,
    incoming_curves, outgoing_curves, plan_stem_handover, sings_in_window,
};

/// Millisecond-scale splice length: the changeover between element audio and stem audio.
const SPLICE_SEC: f64 = 0.008;

/// One RBJ high-pass biquad, the sweep that thins the outgoing pad bed from below.
/// Q is fixed at 0.7 as upstream; frequency is re-set per small block.
#[derive(Clone, Copy)]
struct HighPass {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl HighPass {
    fn new(rate: u32, frequency: f32) -> Self {
        let mut this = Self { b0: 0.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 };
        this.set(rate, frequency);
        this
    }

    fn set(&mut self, rate: u32, frequency: f32) {
        let w0 = 2.0 * std::f32::consts::PI * (frequency / rate as f32).min(0.49);
        let cos = w0.cos();
        let alpha = w0.sin() / (2.0 * 0.7);
        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 + cos) / 2.0) / a0;
        self.b1 = (-(1.0 + cos)) / a0;
        self.b2 = ((1.0 + cos) / 2.0) / a0;
        self.a1 = (-2.0 * cos) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Reads one stem channel of a window at a fractional sample position with linear interpolation.
/// Positions outside the window read as silence, so a splice never has to clamp the lane side.
fn stem_sample(window: &StemWindow, stem: usize, channel: usize, position: f64) -> f32 {
    if position < 0.0 || position >= (window.length - 1) as f64 {
        return 0.0;
    }
    let index = position.floor() as usize;
    let frac = (position - index as f64) as f32;
    let base = channel.min(1) * window.length;
    let gain = window.gain[stem];
    let a = f32::from(window.pcm[stem][base + index]) / StemWindow::FULL_SCALE * gain;
    let b = f32::from(window.pcm[stem][base + index + 1]) / StemWindow::FULL_SCALE * gain;
    a + (b - a) * frac
}

/// The pair of separated windows one transition would use, armed ahead of time by the caller:
/// the outgoing track's tail and the incoming track's head.
#[derive(Debug, Clone, PartialEq)]
pub struct StemWindowPair {
    pub outgoing: Arc<StemWindow>,
    pub incoming: Arc<StemWindow>,
}

/// Everything a stem gesture needs, planned once per transition off the audio clock.
pub struct StemVoices {
    outgoing: Arc<StemWindow>,
    incoming: Arc<StemWindow>,
    out_curves: StemCurves,
    in_curves: StemCurves,
    /// Overlap length in seconds — the window the curves were planned over.
    window_sec: f64,
    /// Outgoing media time at renderer frame zero, seconds.
    out_media0: f64,
    /// Incoming media time at renderer frame zero, seconds.
    in_media0: f64,
    rate: u32,
    sweep: Vec<HighPass>,
    /// Frequency of the sweep at the last block edge, carried so it only moves per block.
    sweep_hz: f32,
    /// The build-up's rendered audio, summed across the stems it took over, per channel at the
    /// stem rate — plus the window-relative seconds it covers. None without the performance mode.
    expansion_audio: Option<(Vec<Vec<f32>>, f64, f64)>,
}

impl StemVoices {
    /// Plans the gesture, or returns None when the stems cannot cover this overlap — the caller
    /// then falls back to the master crossfade, exactly as upstream does.
    ///
    /// * `overlap_sec` — the overlap the renderer will run, seconds of output time (tempo is 1).
    /// * `hold_sec` — output seconds before the overlap starts (beat-cut hold; usually zero).
    /// * `out_media0` / `in_media0` — media time of each deck at renderer frame zero.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        outgoing: Arc<StemWindow>,
        incoming: Arc<StemWindow>,
        overlap_sec: f64,
        hold_sec: f64,
        out_media0: f64,
        in_media0: f64,
        rate: u32,
        channels: usize,
        keys_clash: bool,
        outgoing_bpm: Option<f64>,
        incoming_bpm: Option<f64>,
        outgoing_beat_offset: Option<f64>,
        outgoing_downbeat_offset: Option<f64>,
        outgoing_beats_per_bar: u32,
        expansion_intensity: Option<f64>,
    ) -> Option<Self> {
        // Upstream useStems: a too-short window is excluded for the same reason
        // beatCut is — there is no overlap for stems to be handed over across.
        if overlap_sec < crate::automix::planner::AUTOMIX_MIN_OVERLAP_SEC || rate == 0 {
            return None;
        }
        // Coverage: the whole overlap must lie inside both windows, for both decks. Positions are
        // stem samples at the model rate; media time advances 1:1 with output time because no
        // tempo bend runs during a stem gesture.
        let stem_rate = f64::from(STEM_WINDOW_RATE);
        let out_at = |media: f64| (media - outgoing.from) * stem_rate;
        let in_at = |media: f64| (media - incoming.from) * stem_rate;
        let out_begin = out_at(out_media0 + hold_sec);
        let out_end = out_at(out_media0 + hold_sec + overlap_sec);
        let in_begin = in_at(in_media0 + hold_sec);
        let in_end = in_at(in_media0 + hold_sec + overlap_sec);
        if out_begin < 0.0 || in_begin < 0.0 || out_end > outgoing.length as f64 || in_end > incoming.length as f64 {
            return None;
        }

        // Envelopes over the overlap span of each window. The outgoing exit is planned against its
        // own window's mix; the incoming sings-check is measured against the WHOLE separated head,
        // so a quiet intro cannot drag the floor down until leakage clears it.
        let cell_count = (overlap_sec / CELL_SEC).floor().max(1.0) as usize;
        let envelope_span = |window: &StemWindow, stem: usize, begin: f64, cells: usize| -> Vec<f32> {
            let cell_samples = (CELL_SEC * stem_rate).round().max(1.0) as usize;
            let length = cells * cell_samples;
            let mut left = vec![0.0_f32; length];
            let mut right = vec![0.0_f32; length];
            for (at, slot) in left.iter_mut().enumerate() {
                *slot = stem_sample(window, stem, 0, begin + at as f64);
            }
            for (at, slot) in right.iter_mut().enumerate() {
                *slot = stem_sample(window, stem, 1, begin + at as f64);
            }
            envelope_of(&[&left, &right], STEM_WINDOW_RATE, CELL_SEC)
        };
        let mix_span = |window: &StemWindow, begin: f64, cells: usize| -> Vec<f32> {
            let cell_samples = (CELL_SEC * stem_rate).round().max(1.0) as usize;
            let length = cells * cell_samples;
            let mut left = vec![0.0_f32; length];
            let mut right = vec![0.0_f32; length];
            for stem in 0..4 {
                for (at, slot) in left.iter_mut().enumerate() {
                    *slot += stem_sample(window, stem, 0, begin + at as f64);
                }
                for (at, slot) in right.iter_mut().enumerate() {
                    *slot += stem_sample(window, stem, 1, begin + at as f64);
                }
            }
            envelope_of(&[&left, &right], STEM_WINDOW_RATE, CELL_SEC)
        };

        let out_vocals = envelope_span(&outgoing, 0, out_begin, cell_count);
        let out_mix = mix_span(&outgoing, out_begin, cell_count);
        // The reference for the incoming sings-check is the whole separated head.
        let head_cells = (incoming.duration / CELL_SEC).floor().max(1.0) as usize;
        let in_reference = mix_span(&incoming, 0.0, head_cells);
        let in_vocals = envelope_span(&incoming, 0, in_begin, cell_count);
        let sings = sings_in_window(&in_vocals, &in_reference);

        // Bar lengths and downbeats. Measure analysis supplies the downbeat phase when it can;
        // otherwise the beat offset is a beat-accurate approximation rather than a musical bar.
        let bar_of = |bpm: Option<f64>, beats_per_bar: u32| {
            bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0).map(|bpm| 60.0 * f64::from(beats_per_bar.max(1)) / bpm)
        };
        let out_bar = bar_of(outgoing_bpm, outgoing_beats_per_bar);
        let in_bar = bar_of(incoming_bpm, 4);
        let mut downbeats = Vec::new();
        let downbeat_offset = outgoing_downbeat_offset.or(outgoing_beat_offset);
        if let (Some(period), Some(offset)) =
            (outgoing_bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0).map(|bpm| 60.0 / bpm), downbeat_offset)
        {
            // Media time where the overlap starts; downbeats are window-relative seconds.
            let overlap_media = out_media0 + hold_sec;
            let bar = period * f64::from(outgoing_beats_per_bar.max(1));
            let first = ((overlap_media - offset) / bar).ceil() as i64 - 1;
            for k in first..first + 64 {
                let at = offset + k as f64 * bar - overlap_media;
                if at > overlap_sec {
                    break;
                }
                if at >= 0.0 {
                    downbeats.push(at);
                }
            }
        }

        let handover: StemHandover = plan_stem_handover(
            overlap_sec,
            out_bar,
            in_bar,
            &downbeats,
            &out_vocals,
            &out_mix,
            &IncomingHints { keys_clash, sings: Some(sings) },
            CELL_SEC,
        );
        let mut out_curves = outgoing_curves(overlap_sec, &handover);
        let in_curves = incoming_curves(overlap_sec, &handover);

        // The build, laid out against the swap the handover just chose — planned here rather than
        // in the planner because this is the first moment the drop exists, exactly as upstream.
        let expansion = expansion_intensity.and_then(|intensity| {
            plan_expansion(intensity, handover.swap, out_bar, overlap_sec, f64::from(outgoing_beats_per_bar.max(1)))
        });
        let mut expansion_audio = None;
        if let Some(plan) = &expansion {
            // Multiplied into the shipped curves: without it the listener hears the stutter AND
            // the drums it was rendered from.
            let mask = expansion_mask(overlap_sec, plan);
            for &stem in &plan.stems {
                for (curve, &m) in out_curves.curves[stem].iter_mut().zip(mask.iter()) {
                    *curve *= m;
                }
            }
            // Render each taken-over stem and sum them per channel, into the deck's changeover.
            let window_samples = (overlap_sec * stem_rate).round().max(1.0) as usize;
            let mut summed: Vec<Vec<f32>> = (0..channels.min(2).max(1)).map(|_| vec![0.0_f32; 0]).collect();
            for &stem in &plan.stems {
                let mut stem_channels: Vec<Vec<f32>> = Vec::new();
                for channel in 0..channels.min(2) {
                    let mut pcm = vec![0.0_f32; window_samples];
                    for (at, slot) in pcm.iter_mut().enumerate() {
                        *slot = stem_sample(&outgoing, stem, channel, out_begin + at as f64);
                    }
                    stem_channels.push(pcm);
                }
                let refs: Vec<&[f32]> = stem_channels.iter().map(Vec::as_slice).collect();
                let rendered = render_expansion(&refs, plan, STEM_WINDOW_RATE);
                for (channel, rendered_channel) in rendered.iter().enumerate() {
                    if channel >= summed.len() {
                        summed.push(vec![0.0_f32; rendered_channel.len()]);
                    }
                    if summed[channel].len() < rendered_channel.len() {
                        summed[channel].resize(rendered_channel.len(), 0.0);
                    }
                    for (at, &sample) in rendered_channel.iter().enumerate() {
                        summed[channel][at] += sample;
                    }
                }
            }
            expansion_audio = Some((summed, plan.from, plan.to));
        }
        tracing::debug!(
            swap = handover.swap,
            bass = handover.bass_at,
            vocal_in = handover.vocal_in,
            exit_from = handover.exit.from,
            exit_to = handover.exit.to,
            exit_kind = ?handover.exit.kind,
            sings,
            "automix stem gesture planned"
        );
        Some(Self {
            outgoing,
            incoming,
            out_curves,
            in_curves,
            window_sec: overlap_sec,
            out_media0,
            in_media0,
            rate,
            sweep: (0..channels).map(|_| HighPass::new(rate, OTHER_SWEEP_HZ[0])).collect(),
            sweep_hz: OTHER_SWEEP_HZ[0],
            expansion_audio,
        })
    }

    /// One output frame of the gesture at overlap-relative time `t` seconds: the per-stem sums of
    /// both decks with their curves applied, BEFORE ReplayGain and the soft limiter. Returns
    /// `(outgoing, incoming)` per channel into the provided buffers.
    pub fn voices_at(&mut self, t: f64, hold_sec: f64, channel: usize) -> (f32, f32) {
        let stem_rate = f64::from(STEM_WINDOW_RATE);
        let out_media = self.out_media0 + hold_sec + t;
        let in_media = self.in_media0 + hold_sec + t;
        let out_pos = (out_media - self.outgoing.from) * stem_rate;
        let in_pos = (in_media - self.incoming.from) * stem_rate;
        // The sweep: log-space sweep from 25 Hz to 2200 Hz across 0-92% of the window, flat before.
        let sweep_progress = (t / (self.window_sec * OTHER_SWEEP_END)).clamp(0.0, 1.0) as f32;
        let hz = OTHER_SWEEP_HZ[0] * (OTHER_SWEEP_HZ[1] / OTHER_SWEEP_HZ[0]).powf(sweep_progress);
        if (hz - self.sweep_hz).abs() > 1.0
            && let Some(filter) = self.sweep.get_mut(channel)
        {
            filter.set(self.rate, hz);
            self.sweep_hz = hz;
        }
        let mut out_sum = 0.0_f32;
        for stem in 0..4 {
            let gain = curve_at(&self.out_curves, stem, t);
            if gain <= 0.0 {
                continue;
            }
            let sample = stem_sample(&self.outgoing, stem, channel, out_pos);
            // The pad bed is thinned from below as it goes; the other stems pass untouched.
            let sample = if stem == 3 {
                self.sweep.get_mut(channel).map_or(sample, |filter| filter.process(sample))
            } else {
                sample
            };
            out_sum += sample * gain;
        }
        // The build-up's rendered audio: it plays instead of the stems it took over (their curves
        // are masked to zero across the same span) and like them crosses the splice in the sum.
        if let Some((audio, from, to)) = &self.expansion_audio
            && t >= *from
            && t < *to
        {
            let stem_rate = f64::from(STEM_WINDOW_RATE);
            let position = (t - from) * stem_rate;
            if let Some(samples) = audio.get(channel.min(1).min(audio.len().saturating_sub(1)))
                && position >= 0.0
                && (position as usize) + 1 < samples.len()
            {
                let index = position.floor() as usize;
                let frac = (position - index as f64) as f32;
                out_sum += samples[index] + (samples[index + 1] - samples[index]) * frac;
            }
        }
        let mut in_sum = 0.0_f32;
        for stem in 0..4 {
            let gain = curve_at(&self.in_curves, stem, t);
            if gain <= 0.0 {
                continue;
            }
            in_sum += stem_sample(&self.incoming, stem, channel, in_pos) * gain;
        }
        (out_sum, in_sum)
    }

    pub fn splice_frames(&self) -> u64 {
        (SPLICE_SEC * f64::from(self.rate)).round().max(1.0) as u64
    }
}

/// Applies the memoryless soft knee to one mixed frame of stem voices.
pub fn limit(x: f32) -> f32 {
    soft_limit(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::StemWindowRole;

    fn silent_window(role: StemWindowRole, from: f64, seconds: f64) -> Arc<StemWindow> {
        let length = (seconds * f64::from(STEM_WINDOW_RATE)).round() as usize;
        Arc::new(StemWindow {
            from,
            duration: seconds,
            role,
            vocal_end: None,
            length,
            pcm: std::array::from_fn(|_| vec![0; length * 2]),
            gain: [1.0; 4],
        })
    }

    #[test]
    fn coverage_failure_returns_none() {
        // The outgoing tail covers media 170..200 but the overlap sits at 100 — no gesture.
        let outgoing = silent_window(StemWindowRole::Tail, 170.0, 30.0);
        let incoming = silent_window(StemWindowRole::Head, 0.0, 30.0);
        assert!(
            StemVoices::prepare(outgoing, incoming, 8.0, 0.0, 100.0, 0.0, 48_000, 2, false, None, None, None, None, 4, None)
                .is_none()
        );
    }

    #[test]
    fn coverage_success_plans() {
        let outgoing = silent_window(StemWindowRole::Tail, 170.0, 30.0);
        let incoming = silent_window(StemWindowRole::Head, 0.0, 30.0);
        // Overlap at outgoing media 180..188 — inside 170..200. Incoming at media 2..10 — inside.
        let prepared =
            StemVoices::prepare(outgoing, incoming, 8.0, 0.0, 180.0, 2.0, 48_000, 2, false, None, None, None, None, 4, None);
        assert!(prepared.is_some());
    }

    #[test]
    fn stem_sample_interpolates() {
        let mut window = silent_window(StemWindowRole::Head, 0.0, 1.0);
        let length = window.length;
        // vocals left channel: ramp 0, 1000, 2000... in int16 units at gain 1.
        if let Some(pcm) = Arc::get_mut(&mut window).map(|w| &mut w.pcm[0]) {
            for (i, slot) in pcm.iter_mut().enumerate().take(length) {
                *slot = (i % 2000) as i16;
            }
        }
        let at = stem_sample(&window, 0, 0, 10.0);
        let expected = 10.0 % 2000.0 / 32767.0;
        assert!((f64::from(at) - expected).abs() < 1e-3, "at {at} vs {expected}");
        assert_eq!(stem_sample(&window, 0, 0, -1.0), 0.0);
        assert_eq!(stem_sample(&window, 0, 0, length as f64 + 1.0), 0.0);
    }

    #[test]
    fn high_pass_passes_high_kills_low() {
        let rate = 44_100_u32;
        let mut filter = HighPass::new(rate, 1000.0);
        // Settle with a 50 Hz sine: should be strongly attenuated.
        let mut low_peak = 0.0_f32;
        for i in 0..8192 {
            let x = (i as f32 * 50.0 * 2.0 * std::f32::consts::PI / rate as f32).sin();
            let y = filter.process(x);
            if i > 4096 {
                low_peak = low_peak.max(y.abs());
            }
        }
        assert!(low_peak < 0.05, "50 Hz attenuated: peak {low_peak}");
        let mut filter = HighPass::new(rate, 1000.0);
        let mut high_peak = 0.0_f32;
        for i in 0..8192 {
            let x = (i as f32 * 5000.0 * 2.0 * std::f32::consts::PI / rate as f32).sin();
            let y = filter.process(x);
            if i > 4096 {
                high_peak = high_peak.max(y.abs());
            }
        }
        assert!(high_peak > 0.8, "5 kHz passes: peak {high_peak}");
    }
}
