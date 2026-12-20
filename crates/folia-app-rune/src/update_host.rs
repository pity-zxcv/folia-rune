//! Update checking — upstream's electron-updater flow (main.cjs
//! setupAutoUpdater/checkForUpdates): a check 4.5s after launch when the
//! setting allows, a manual check from the About settings page, and the
//! found version offered with its release page. What the port deliberately
//! does not carry is the download-and-install pipeline: upstream's is
//! electron-updater over NSIS, and this port ships unsigned portable
//! multi-file archives, so the update surface ends at "open the release
//! page" (update.installScope in the locale tables states this in-app).
//! The check itself is folia-update — the crate that already implements
//! the private-repository token chain, pagination and channel selection.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::state::AppState;

/// Upstream's startup delay (scheduleStartupUpdateCheck): the check rides
/// in 4.5 seconds after launch, never on the critical boot path.
const STARTUP_DELAY: Duration = Duration::from_millis(4500);

/// One in flight at a time, across manual and startup triggers.
static IN_FLIGHT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateStatus {
    Unchecked,
    Checking,
    UpToDate,
    Available { version: String, page_url: String },
    /// The failure is display text already: folia-update's errors are
    /// written to be UI-displayable.
    Failed(String),
}

pub struct UpdateState {
    pub status: UpdateStatus,
    /// When the app came up; the startup check measures its 4.5s from here.
    booted: Instant,
    startup_fired: bool,
}

impl UpdateState {
    pub fn new() -> Self {
        Self { status: UpdateStatus::Unchecked, booted: Instant::now(), startup_fired: false }
    }
}

fn channel(state: &AppState) -> folia_update::Channel {
    // The store documents stable or beta; beta is the prerelease channel.
    if state.settings.general.update_channel == "stable" {
        folia_update::Channel::Stable
    } else {
        folia_update::Channel::Nightly
    }
}

/// Spawns the check on its own thread with a minimal runtime — deliberately
/// independent of the online host, since updates must check even with no
/// online provider configured. The result lands through the same
/// `AppHandle::update` path the media bridges use: a paused idle window
/// must surface a found update exactly as it answers the lock screen.
fn spawn_check(chan: folia_update::Channel) {
    if IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(handle) = crate::debug_probe::handle() else {
        IN_FLIGHT.store(false, Ordering::SeqCst);
        return;
    };
    handle.update(|state: &mut AppState, _tx| {
        state.update.status = UpdateStatus::Checking;
    });
    std::thread::spawn(move || {
        let outcome = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())
            .and_then(|rt| {
                rt.block_on(folia_update::check_github(env!("CARGO_PKG_VERSION"), chan))
                    .map_err(|error| error.to_string())
            });
        let status = match outcome {
            Ok(folia_update::CheckOutcome::UpToDate) => UpdateStatus::UpToDate,
            Ok(folia_update::CheckOutcome::Available(release)) => {
                UpdateStatus::Available { version: release.version().map(|v| v.to_string()).unwrap_or(release.tag_name.clone()), page_url: release.page_url() }
            }
            Err(error) => {
                // Both the spawn and the check failure collapse into the
                // displayable failure row.
                UpdateStatus::Failed(error)
            }
        };
        handle.update(move |state: &mut AppState, _tx| {
            state.update.status = status;
        });
        IN_FLIGHT.store(false, Ordering::SeqCst);
    });
}

/// The manual check — the About page's check button.
pub fn check_now(state: &mut AppState) {
    let chan = channel(state);
    spawn_check(chan);
}

/// The startup trigger, called from the transport tick: fires once, 4.5
/// seconds after boot, only when the setting allows — upstream's exact
/// scheduleStartupUpdateCheck gates minus the packaged-build one (this
/// port has no packaged/unpacked split yet).
pub fn startup_tick(state: &mut AppState) {
    if state.update.startup_fired
        || !state.settings.general.auto_check_update
        || state.update.booted.elapsed() < STARTUP_DELAY
    {
        return;
    }
    state.update.startup_fired = true;
    let chan = channel(state);
    spawn_check(chan);
}
