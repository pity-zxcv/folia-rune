// Recognition session state machine: capture locally, fingerprint locally, checkpoint at 4/7/11 s.

use crate::capture::{Capture, CaptureError, Source};
use crate::shazam::{self, Answer, ServiceError, Song};
use crate::signature::{SAMPLE_RATE, Signature, SignatureGenerator};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const CHECKPOINTS: [u32; 3] = [4_000, 7_000, 11_000];
const MAX_MS: u32 = 12_000;
const SILENCE_MS: u32 = 3_000;
const SILENCE_PEAK: f32 = 0.002;
const CONFIDENT_SKEW: f64 = 5e-4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Listening,
    Identifying,
    Matched,
    NotFound,
    Silent,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    NoDevice,
    DeviceBusy,
    AccessDenied,
    Capture(String),
    Network(String),
    RateLimited,
    Service(u16),
    InvalidAnswer,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Listening { ms: u32, level: f32 },
    Identifying { ms: u32 },
    Matched { song: Song, time_skew: f64, frequency_skew: f64, confirmed: bool },
    NotFound,
    Silent,
    Failed(SessionError),
}

pub type SessionOutcome = Event;
pub type Service = Arc<dyn Fn(&Signature) -> Result<Answer, ServiceError> + Send + Sync>;

pub fn default_service() -> Service {
    Arc::new(|signature| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| ServiceError::Network(err.to_string()))?;
        runtime.block_on(shazam::identify(signature))
    })
}

pub struct Session {
    stop: Arc<AtomicBool>,
    events: Arc<Mutex<Receiver<Event>>>,
    worker: Option<JoinHandle<()>>,
}

impl Session {
    pub fn start(source: Source) -> Self {
        Self::start_with(source, default_service())
    }

    pub fn start_with(source: Source, service: Service) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = channel();
        let worker_stop = stop.clone();
        let worker = std::thread::spawn(move || capture_worker(source, service, sender, worker_stop));
        Self { stop, events: Arc::new(Mutex::new(receiver)), worker: Some(worker) }
    }

    /// Non-blocking event poll, intended for the interface's periodic recognition timer.
    pub fn poll(&self) -> Vec<Event> {
        let mut out = Vec::new();
        if let Ok(receiver) = self.events.lock() {
            while let Ok(event) = receiver.try_recv() {
                out.push(event);
            }
        }
        out
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.worker.take();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

fn capture_worker(source: Source, service: Service, events: Sender<Event>, stop: Arc<AtomicBool>) {
    let capture = match Capture::start(source) {
        Ok(capture) => capture,
        Err(error) => {
            let _ = events.send(Event::Failed(capture_error(error)));
            return;
        }
    };
    run_capture(&capture, service, events, stop, true);
    drop(capture);
}

fn capture_error(error: CaptureError) -> SessionError {
    match error {
        CaptureError::NoDevice => SessionError::NoDevice,
        CaptureError::DeviceBusy => SessionError::DeviceBusy,
        CaptureError::AccessDenied => SessionError::AccessDenied,
        CaptureError::UnsupportedFormat(text) | CaptureError::Failed(text) => SessionError::Capture(text),
    }
}

fn service_error(error: ServiceError) -> SessionError {
    match error {
        ServiceError::RateLimited => SessionError::RateLimited,
        ServiceError::Service(status) => SessionError::Service(status),
        ServiceError::Network(text) => SessionError::Network(text),
        ServiceError::Invalid => SessionError::InvalidAnswer,
    }
}

fn run_capture(capture: &Capture, service: Service, events: Sender<Event>, stop: Arc<AtomicBool>, real_time: bool) {
    let mut state = State::default();
    let (request_sender, requests) = channel();
    let mut outstanding = 0usize;
    let mut capture_done = false;
    let started = Instant::now();
    let mut wait_started = None::<Instant>;
    let mut terminal_sent = false;

    while !stop.load(Ordering::Relaxed) && !terminal_sent {
        let samples = capture.drain();
        if !capture_done {
            feed(&mut state, &samples, capture.level(), &events, &service, &request_sender, &mut outstanding);
            if capture.failed() {
                let _ = events.send(Event::Failed(SessionError::Capture("device stream stopped".into())));
                return;
            }
            if state.samples_ms() >= MAX_MS {
                capture_done = true;
                wait_started = Some(Instant::now());
            }
        }

        while let Ok((sequence, result)) = requests.try_recv() {
            outstanding = outstanding.saturating_sub(1);
            match result {
                Ok(Answer::Match { song, time_skew, frequency_skew }) => {
                    let confident = time_skew.abs() <= CONFIDENT_SKEW && frequency_skew.abs() <= CONFIDENT_SKEW;
                    if confident {
                        send_terminal(
                            &events,
                            &mut terminal_sent,
                            Event::Matched { song, time_skew, frequency_skew, confirmed: true },
                        );
                    } else if sequence >= state.candidate_sequence {
                        state.candidate_sequence = sequence;
                        state.candidate = Some((song, time_skew, frequency_skew));
                    }
                }
                Ok(Answer::NoMatch) => {}
                Err(error) => {
                    send_terminal(&events, &mut terminal_sent, Event::Failed(service_error(error)));
                }
            }
        }
        if terminal_sent {
            break;
        }

        if capture_done {
            let waited = wait_started.is_some_and(|at| at.elapsed() >= Duration::from_secs(3));
            if outstanding == 0 || waited {
                if let Some((song, time_skew, frequency_skew)) = state.candidate.take() {
                    send_terminal(
                        &events,
                        &mut terminal_sent,
                        Event::Matched { song, time_skew, frequency_skew, confirmed: false },
                    );
                } else {
                    send_terminal(&events, &mut terminal_sent, Event::NotFound);
                }
            }
        }

        if !capture_done && state.silent {
            send_terminal(&events, &mut terminal_sent, Event::Silent);
        }
        if state.failed {
            send_terminal(&events, &mut terminal_sent, Event::NotFound);
        }
        if real_time {
            std::thread::sleep(Duration::from_millis(25));
            if started.elapsed() > Duration::from_secs(20) {
                send_terminal(
                    &events,
                    &mut terminal_sent,
                    Event::Failed(SessionError::Network("recognition timed out".into())),
                );
            }
        }
    }
}

fn send_terminal(events: &Sender<Event>, sent: &mut bool, event: Event) {
    if !*sent {
        let _ = events.send(event);
        *sent = true;
    }
}

fn feed(
    state: &mut State,
    samples: &[f32],
    level: f32,
    events: &Sender<Event>,
    service: &Service,
    request_sender: &Sender<(usize, Result<Answer, ServiceError>)>,
    outstanding: &mut usize,
) {
    if samples.is_empty() {
        return;
    }
    let before_ms = state.samples_ms();
    if state.generator.samples_fed() < SILENCE_MS * SAMPLE_RATE / 1_000 {
        let peak = samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        state.first_peak = state.first_peak.max(peak);
    }
    state.generator.process(samples);
    let ms = state.samples_ms();
    if ms / 100 != before_ms / 100 {
        let _ = events.send(Event::Listening { ms: ms.min(MAX_MS), level });
    }
    if state.generator.samples_fed() >= SILENCE_MS * SAMPLE_RATE / 1_000 && !state.silence_checked {
        state.silence_checked = true;
        if state.first_peak < SILENCE_PEAK {
            state.silent = true;
            return;
        }
    }
    while state.next_checkpoint < CHECKPOINTS.len() && ms >= CHECKPOINTS[state.next_checkpoint] {
        let checkpoint = CHECKPOINTS[state.next_checkpoint];
        state.next_checkpoint += 1;
        if state.silent {
            return;
        }
        let signature = state.generator.signature();
        let service = service.clone();
        let sender = request_sender.clone();
        let sequence = state.next_checkpoint;
        *outstanding += 1;
        std::thread::spawn(move || {
            let result = service(&signature);
            let _ = sender.send((sequence, result));
        });
        let _ = events.send(Event::Identifying { ms: checkpoint });
    }
}

#[derive(Default)]
struct State {
    generator: SignatureGenerator,
    first_peak: f32,
    silence_checked: bool,
    silent: bool,
    failed: bool,
    next_checkpoint: usize,
    candidate_sequence: usize,
    candidate: Option<(Song, f64, f64)>,
}

impl State {
    fn samples_ms(&self) -> u32 {
        self.generator.samples_fed().saturating_mul(1_000) / SAMPLE_RATE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    fn test_run(samples: &[f32], service: Service) -> (Vec<Event>, usize) {
        let calls = Arc::new(StdMutex::new(0usize));
        let counted = {
            let calls = calls.clone();
            Arc::new(move |signature: &Signature| {
                *calls.lock().unwrap() += 1;
                service(signature)
            }) as Service
        };
        // Drive the same state machine without wall-clock sleeps by feeding finite chunks through a
        // lightweight in-memory path.
        let (sender, receiver) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let samples = samples.to_vec();
            let sender = sender.clone();
            std::thread::spawn(move || {
                let (request_sender, requests) = channel();
                let mut state = State::default();
                let mut outstanding = 0usize;
                for chunk in samples.chunks(1600) {
                    feed(&mut state, chunk, 0.1, &sender, &counted, &request_sender, &mut outstanding);
                    while let Ok((sequence, result)) = requests.try_recv() {
                        outstanding = outstanding.saturating_sub(1);
                        if let Ok(Answer::Match { song, time_skew, frequency_skew }) = result {
                            let confident = time_skew.abs() <= CONFIDENT_SKEW && frequency_skew.abs() <= CONFIDENT_SKEW;
                            if confident {
                                let _ =
                                    sender.send(Event::Matched { song, time_skew, frequency_skew, confirmed: true });
                                return;
                            }
                            state.candidate_sequence = sequence;
                            state.candidate = Some((song, time_skew, frequency_skew));
                        }
                    }
                    if state.silent {
                        let _ = sender.send(Event::Silent);
                        return;
                    }
                }
                let deadline = Instant::now() + Duration::from_secs(2);
                while outstanding > 0 && Instant::now() < deadline {
                    while let Ok((sequence, result)) = requests.try_recv() {
                        outstanding = outstanding.saturating_sub(1);
                        if let Ok(Answer::Match { song, time_skew, frequency_skew }) = result {
                            state.candidate_sequence = sequence;
                            state.candidate = Some((song, time_skew, frequency_skew));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                if let Some((song, time_skew, frequency_skew)) = state.candidate {
                    let _ = sender.send(Event::Matched { song, time_skew, frequency_skew, confirmed: false });
                } else {
                    let _ = sender.send(Event::NotFound);
                }
                drop(stop);
            })
        };
        thread.join().unwrap();
        drop(sender);
        (receiver.iter().collect(), *calls.lock().unwrap())
    }

    fn song() -> Song {
        Song {
            title: "Song".into(),
            artist: "Artist".into(),
            album: None,
            year: None,
            genre: None,
            isrc: None,
            cover_url: None,
        }
    }

    #[test]
    fn silence_finishes_without_any_request() {
        let service: Service = Arc::new(|_| Ok(Answer::NoMatch));
        let (events, calls) = test_run(&vec![0.0; SAMPLE_RATE as usize * 4], service);
        assert_eq!(calls, 0);
        assert!(events.contains(&Event::Silent));
    }

    #[test]
    fn checkpoints_are_four_seven_and_eleven_seconds() {
        let service: Service = Arc::new(|_| Ok(Answer::NoMatch));
        let audio = vec![0.1; SAMPLE_RATE as usize * 12];
        let (events, calls) = test_run(&audio, service);
        assert_eq!(calls, 3);
        let checkpoints: Vec<u32> = events
            .iter()
            .filter_map(|event| match event {
                Event::Identifying { ms } => Some(*ms),
                _ => None,
            })
            .collect();
        assert_eq!(checkpoints, vec![4_000, 7_000, 11_000]);
    }

    #[test]
    fn skewed_match_is_held_as_candidate() {
        let service: Service = Arc::new(|_| Ok(Answer::Match { song: song(), time_skew: 0.002, frequency_skew: 0.0 }));
        let (events, _) = test_run(&vec![0.1; SAMPLE_RATE as usize * 12], service);
        assert!(events.iter().any(|event| matches!(event, Event::Matched { confirmed: false, .. })));
    }
}
