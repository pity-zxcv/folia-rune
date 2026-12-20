//! State machine of `useThemeSyncAction` with sync execution and timers injected.

use serde_json::{Value, json};

pub const COMPLETE_STATE_HOLD_MS: f64 = 1600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeSyncState {
    Idle,
    Syncing,
    Complete,
}

impl ThemeSyncState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Syncing => "syncing",
            Self::Complete => "complete",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeSyncStart {
    AlreadySyncing,
    Unconfigured,
    Start,
}

pub struct ThemeSyncAction {
    state: ThemeSyncState,
    now_ms: f64,
    complete_deadline: Option<f64>,
}

impl Default for ThemeSyncAction {
    fn default() -> Self {
        Self { state: ThemeSyncState::Idle, now_ms: 0.0, complete_deadline: None }
    }
}

impl ThemeSyncAction {
    pub fn state(&self) -> ThemeSyncState {
        self.state
    }

    /// Starts a run. `Start` means the host must call sync with upstream's exact option object.
    pub fn start(&mut self, sync_configured: bool) -> ThemeSyncStart {
        if self.state == ThemeSyncState::Syncing {
            return ThemeSyncStart::AlreadySyncing;
        }
        if !sync_configured {
            return ThemeSyncStart::Unconfigured;
        }
        self.complete_deadline = None;
        self.state = ThemeSyncState::Syncing;
        ThemeSyncStart::Start
    }

    pub fn sync_options() -> Value {
        json!({"syncThemes":true,"applyRemoteSettings":false,"pushSettings":false})
    }

    pub fn unconfigured_status() -> Value {
        json!({"type":"info","text":"commandPalette.syncNotConfigured"})
    }

    /// Applies the sync promise's boolean result at the current injected time.
    pub fn finish(&mut self, result: bool) {
        if result {
            self.state = ThemeSyncState::Complete;
            self.complete_deadline = Some(self.now_ms + COMPLETE_STATE_HOLD_MS);
        } else {
            self.state = ThemeSyncState::Idle;
            self.complete_deadline = None;
        }
    }

    pub fn advance(&mut self, elapsed_ms: f64) {
        self.now_ms += elapsed_ms;
        if self.complete_deadline.is_some_and(|deadline| self.now_ms >= deadline) {
            self.state = ThemeSyncState::Idle;
            self.complete_deadline = None;
        }
    }
}
