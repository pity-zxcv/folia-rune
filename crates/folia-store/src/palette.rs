// Command-palette usage learning: the durable MRU list and frequency table.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Domain;

/// Upstream `MAX_TRACKED_COMMANDS` (commandFrequency.ts:27).
const MAX_TRACKED_COMMANDS: usize = 64;
/// Upstream `MAX_COUNT` (commandFrequency.ts:23).
const MAX_COUNT: f64 = 32.0;
/// Upstream `MIN_KEPT_COUNT` (commandFrequency.ts:29).
const MIN_KEPT_COUNT: f64 = 0.5;
/// Upstream `HALF_LIFE_MS` and `DECAY_INTERVAL_MS`, in seconds (commandFrequency.ts:19-21).
const HALF_LIFE_SECS: f64 = 14.0 * 24.0 * 60.0 * 60.0;
const DECAY_INTERVAL_SECS: i64 = 24 * 60 * 60;
/// Upstream `MAX_RECENT_COMMANDS` (recentCommands.ts:7).
const MAX_RECENT_COMMANDS: usize = 10;

/// One command's durable use count and most recent activation, as Unix seconds.
/// The count is fractional because the upstream fourteen-day half-life decays it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandUse {
    pub count: f64,
    pub last_used: i64,
}

/// Usage for static palette commands. Dynamic track rows deliberately do not learn here.
///
/// This combines the upstream `command_palette_recent_functional_v1` MRU list and
/// `command_palette_frequency_v1` table in one Folia store file. Their semantics stay separate:
/// `recent` is a strict insertion-ordered MRU, while `commands` is the frequency table whose counts
/// decay only when a use is recorded, never while ranking.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteUsage {
    pub commands: BTreeMap<String, CommandUse>,
    /// Most recently recorded command first, upstream `command_palette_recent_functional_v1`.
    pub recent: Vec<String>,
    /// Last frequency-decay checkpoint, upstream `anchor`; zero means the pre-migration table has none.
    pub frequency_anchor: i64,
}

impl Domain for PaletteUsage {
    const FILE: &'static str = "command_palette.toml";
    const SCHEMA_VERSION: u32 = 1;
}

impl PaletteUsage {
    /// Records one activation at `now` in Unix seconds, upstream `recordRecentCommandId` plus
    /// `recordCommandUse` (recentCommands.ts:49, commandFrequency.ts:132).
    pub fn record(&mut self, id: &str, now: i64) {
        if id.is_empty() {
            return;
        }

        self.recent.retain(|current| current != id);
        self.recent.insert(0, id.to_owned());
        self.recent.truncate(MAX_RECENT_COMMANDS);

        // An old table (or a brand-new one) has no anchor. Upstream creates an empty state anchored
        // at read time, so the first write starts from `now` rather than decaying existing counts to dust.
        let mut anchor = if self.frequency_anchor == 0 { now } else { self.frequency_anchor };
        let elapsed = now.saturating_sub(anchor);
        if elapsed >= DECAY_INTERVAL_SECS {
            let factor = 0.5f64.powf(elapsed as f64 / HALF_LIFE_SECS);
            self.commands.retain(|_, use_| {
                use_.count *= factor;
                use_.count >= MIN_KEPT_COUNT
            });
            anchor = now;
        }

        let entry = self.commands.entry(id.to_owned()).or_default();
        entry.count = (entry.count + 1.0).min(MAX_COUNT);
        entry.last_used = entry.last_used.max(now);
        self.frequency_anchor = anchor;

        // Upstream keeps the strongest sixty-four counts. Ties are not significant to ranking;
        // removing the lowest-count id preserves the same bounded shape.
        while self.commands.len() > MAX_TRACKED_COMMANDS {
            let Some(weakest) = self
                .commands
                .iter()
                .min_by(|(a_id, a), (b_id, b)| a.count.total_cmp(&b.count).then_with(|| a_id.cmp(b_id)))
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.commands.remove(&weakest);
        }
    }

    /// Legacy deterministic frecency boost retained for store callers outside the ranking port.
    pub fn boost(&self, id: &str, now: i64) -> i32 {
        let Some(use_) = self.commands.get(id) else { return 0 };
        let frequency = (use_.count.min(12.0) as i32) * 3;
        let age = now.saturating_sub(use_.last_used).max(0);
        let recency = if age < 3_600 {
            24
        } else if age < 86_400 {
            18
        } else if age < 7 * 86_400 {
            12
        } else if age < 30 * 86_400 {
            6
        } else {
            2
        };
        frequency + recency
    }
}
