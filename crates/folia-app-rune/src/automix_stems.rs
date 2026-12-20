//! The automix stem-window preparation: port of the iced shell's
//! `playback/automix.rs` window cache and arming logic. Upstream truths:
//! - windows are asked for minutes ahead (the tail at track start, the
//!   pair when the plan is scheduled) because a window is seconds of
//!   htdemucs and the transition's deadline is hard;
//! - only what is already separated may join the plan — waiting for a
//!   window would hold the preload past the transition it is for, and
//!   what is not ready falls back to the master crossfade exactly as
//!   upstream does when separation does not finish;
//! - the cache keeps the pair a transition is coming for and the pair
//!   one just used (MAX_WINDOWS), re-keyed on read so a window read by
//!   every transition does not age out behind one nobody touches.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Upstream MAX_WINDOWS.
pub const MAX_STEM_WINDOWS: usize = 4;

#[derive(Default)]
pub struct StemWindowCache {
    windows: HashMap<String, Arc<folia_core::StemWindow>>,
    order: VecDeque<String>,
}

impl StemWindowCache {
    pub fn get(&mut self, key: &str) -> Option<Arc<folia_core::StemWindow>> {
        let found = self.windows.get(key).cloned()?;
        self.order.retain(|candidate| candidate != key);
        self.order.push_back(key.to_owned());
        Some(found)
    }

    pub fn put(&mut self, key: String, window: Arc<folia_core::StemWindow>, wanted: &[String]) {
        self.windows.remove(&key);
        self.order.retain(|candidate| *candidate != key);
        self.windows.insert(key.clone(), window);
        self.order.push_back(key.clone());
        while self.windows.len() > MAX_STEM_WINDOWS {
            // The oldest window nobody is waiting on goes first — upstream
            // measured age alone evicting the tail of the track playing
            // right now for a dead result that finished late.
            let victim = self
                .order
                .iter()
                .find(|candidate| !wanted.contains(*candidate))
                .cloned()
                .or_else(|| self.order.front().cloned());
            let Some(victim) = victim else { break };
            self.windows.remove(&victim);
            self.order.retain(|candidate| *candidate != victim);
        }
    }

    /// The pair a transition would use, when both are already separated.
    pub fn pair(&mut self, outgoing_key: &str, incoming_key: &str) -> Option<folia_player::automix::stem_voice::StemWindowPair> {
        match (self.get(outgoing_key), self.get(incoming_key)) {
            (Some(outgoing), Some(incoming)) => {
                Some(folia_player::automix::stem_voice::StemWindowPair { outgoing, incoming })
            }
            _ => None,
        }
    }
}

/// Upstream's cache key shape: `{audio identity}:{role}`.
pub fn stem_key(path: &std::path::Path, role: &str) -> String {
    format!("audio:{}:{role}", path.display())
}
