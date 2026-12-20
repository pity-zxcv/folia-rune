//! The cinema's room acoustics wiring for the rune shell — a port of the iced
//! shell's `scene_sound.rs` (258 lines) with the same semantics:
//!
//! - The simulation runs only while the cinema scene is selected, the room
//!   sound toggle is on, and the player window is the now-playing surface.
//!   Upstream's `playing_page` distinguishes routes inside the player window;
//!   the rune shell has no routes — its single window IS the now-playing
//!   surface, so that conjunct maps to `true` here (documented mapping).
//! - The key is `(seat, output, sample_rate)`: any change re-renders the
//!   impulse response; deactivation releases the convolver with the player's
//!   650 ms fade, then `finish_room_change` sweeps the tail — upstream re-arms
//!   a 100 ms timer, the per-frame poll here is finer and equivalent.
//! - The render itself is expensive (Steam Audio ray tracing, seconds on a
//!   cold cache) so it runs on a worker thread; the SQLite cache makes
//!   re-renders of a known key cheap, exactly like upstream.
//!
//! `folia_acoustics::Engine`'s async surface needs no runtime — its worker is
//! a plain thread and tokio's mpsc/oneshot are runtime-agnostic — so the
//! worker here drives it with a minimal hand-rolled `block_on`.

use std::future::Future;
use std::sync::mpsc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use folia_core::RoomOutput;
use folia_player::{Player, RoomConvolver};

struct Parker(std::thread::Thread);

impl Wake for Parker {
    fn wake(self: std::sync::Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(std::sync::Arc::new(Parker(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[derive(PartialEq, Eq)]
struct Key {
    seat: Option<String>,
    output: RoomOutput,
    rate: u32,
}

pub struct RoomSoundHost {
    engine: Option<folia_acoustics::Engine>,
    engine_rx: Option<mpsc::Receiver<Result<folia_acoustics::Engine, String>>>,
    current: Option<Key>,
    generation: u64,
    ready_rx: Option<mpsc::Receiver<(u64, Result<Box<RoomConvolver>, String>)>>,
    /// The release fade deadline after the convolver was dropped — upstream's
    /// 650 ms timer before the release sweep starts.
    release_at: Option<Instant>,
    pub loading: bool,
    pub error: Option<String>,
}

impl RoomSoundHost {
    /// Starts engine initialization on a background thread, mirroring the iced
    /// shell's startup task: the Steam Audio library ships beside the
    /// executable; without it the feature is simply unavailable.
    pub fn new(cache_dir: std::path::PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("folia-room-init".into())
            .spawn(move || {
                let result = (|| {
                    let path = folia_acoustics::library_path().map_err(|error| format!("{error}"))?;
                    if !path.is_file() {
                        return Err("Steam Audio library is not installed for this build".into());
                    }
                    folia_acoustics::Engine::new(path, cache_dir.join("room_sound.sqlite"))
                        .map_err(|error| format!("{error}"))
                })();
                let _ = tx.send(result);
            })
            .ok();
        Self {
            engine: None,
            engine_rx: Some(rx),
            current: None,
            generation: 0,
            ready_rx: None,
            release_at: None,
            loading: false,
            error: None,
        }
    }

    /// The per-frame sync, called from the engine adapter's pump. `active` is
    /// the rune mapping of upstream's `playing_page && scene_id.is_some() &&
    /// scene_room_sound` — the caller ANDs the scene selection and toggle.
    pub fn sync(&mut self, player: &mut Player, active: bool, seat: Option<&str>, output: RoomOutput) {
        if let Some(rx) = &self.engine_rx {
            if let Ok(result) = rx.try_recv() {
                self.engine_rx = None;
                match result {
                    Ok(engine) => self.engine = Some(engine),
                    Err(error) => self.error = Some(error),
                }
            }
        }

        // The release sweep: once the fade deadline passes, collect the
        // convolver tail every frame until the player reports completion.
        if let Some(deadline) = self.release_at {
            if Instant::now() >= deadline && player.finish_room_change() {
                self.release_at = None;
            }
        }

        let wanted = active.then(|| Key {
            seat: seat.map(str::to_string),
            output,
            rate: player.sample_rate(),
        });
        let same = match (&wanted, &self.current) {
            (None, None) => true,
            (Some(wanted), Some(current)) => wanted == current,
            _ => false,
        };
        if same {
            self.poll_ready(player);
            return;
        }
        self.current = wanted;
        self.generation = self.generation.wrapping_add(1);
        self.ready_rx = None;
        self.loading = false;
        let Some(key) = self.current.as_ref() else {
            // Deactivation: drop the convolver and arm the release fade.
            if let Err(error) = player.set_room(None) {
                tracing::warn!(error = &error as &dyn std::error::Error, "room sound could not be disabled");
            }
            self.release_at = Some(Instant::now() + Duration::from_millis(650));
            return;
        };
        let Some(engine) = self.engine.clone() else {
            // Engine not initialized yet (or unavailable): when it arrives the
            // key comparison above re-fires because `current` is already set —
            // so force a re-evaluation then by leaving current in place but
            // polling engine arrival each frame. The next sync after the
            // engine lands finds same == true and never renders; handle that
            // by clearing current so the key re-arms.
            if self.engine_rx.is_some() {
                self.current = None;
            }
            return;
        };
        let seat = key.seat.clone();
        let rate = key.rate;
        let output = key.output;
        let generation = self.generation;
        self.loading = true;
        self.error = None;
        let (tx, rx) = mpsc::channel();
        self.ready_rx = Some(rx);
        std::thread::Builder::new()
            .name("folia-room-render".into())
            .spawn(move || {
                let result = (|| {
                    let world = folia_visualizer::cinema::acoustic_world().map_err(|error| format!("{error}"))?;
                    let listener = folia_visualizer::cinema::listener(seat.as_deref());
                    let reference = folia_visualizer::cinema::listener(None);
                    let request = folia_core::RoomRequest {
                        world,
                        speakers: folia_visualizer::cinema::SPEAKERS,
                        listener,
                        output,
                        sample_rate: rate,
                    };
                    let impulse = block_on(engine.render(request, reference)).map_err(|error| {
                        tracing::warn!(error = &error as &dyn std::error::Error, "scene room simulation failed");
                        format!("{error}")
                    })?;
                    // The convolver construction is CPU-heavy (FFT planning):
                    // upstream pushes it into spawn_blocking — it already is on
                    // a worker thread here.
                    RoomConvolver::new(&impulse).map(Box::new).map_err(|error| format!("{error}"))
                })();
                let _ = tx.send((generation, result));
            })
            .ok();
    }

    fn poll_ready(&mut self, player: &mut Player) {
        let Some(rx) = &self.ready_rx else {
            return;
        };
        let Ok((generation, result)) = rx.try_recv() else {
            return;
        };
        self.ready_rx = None;
        self.loading = false;
        if generation != self.generation {
            return;
        }
        match result {
            Ok(prepared) => {
                if let Err(error) = player.set_room(Some(prepared)) {
                    self.error = Some(format!("{error}"));
                    if let Err(error) = player.set_room(None) {
                        tracing::warn!(error = &error as &dyn std::error::Error, "room sound could not be disabled");
                    }
                    self.release_at = Some(Instant::now() + Duration::from_millis(650));
                }
            }
            Err(error) => self.error = Some(error),
        }
    }
}
