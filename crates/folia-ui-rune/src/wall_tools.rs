//! WallTools panel domain model — the wall-shared tools surface
//! (src/components/wall/, bravais + lattice both host it). This module is
//! the pure composition layer: which quick actions exist, their
//! enabled/disabled/status semantics, and the volume row — ported from
//! useWallToolsCommonActions.ts. The UI shell (dock/button/rows/island)
//! consumes this model.
//!
//! Upstream semantics preserved:
//! - shuffle/theme/queue/player/settings five-grid; without a host the
//!   queue cell still renders (disabled) while the other four vanish.
//! - shuffle keeps the panel open (wash again), theme keeps it open (the
//!   busy state must be visible), queue keeps it open (the island layers
//!   above the panel).
//! - the volume slider unmutes on any change; its icon follows the
//!   shown value (0/muted, below half, rest) exactly like the player
//!   page's volume row.

/// One quick-action cell of the panel's grid.
#[derive(Debug, Clone, PartialEq)]
pub struct WallToolsQuickAction {
    pub id: &'static str,
    pub label_key: &'static str,
    pub disabled: bool,
    pub busy: bool,
    /// The status line explaining WHY an action is unavailable (upstream
    /// writes the reason rather than a generic note).
    pub status_key: Option<&'static str>,
    /// Whether the panel stays open after the action (shuffle/theme/queue).
    pub keep_open: bool,
    /// The queue cell's expanded state (the island is showing).
    pub expanded: Option<bool>,
}

/// The host snapshot the panel composes against (upstream wallToolsHost).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeGeneration {
    Ready,
    Busy,
    Unavailable,
}

#[derive(Debug, Clone, Copy)]
pub struct WallToolsSnapshot {
    pub theme_generation: ThemeGeneration,
    pub can_shuffle_queue: bool,
    pub has_host: bool,
    pub has_current_song: bool,
    /// Private FM disables the queue cell entirely (the preference is
    /// kept and the island reopens when FM ends). N/A in the port today —
    /// always false — but the gate is upstream semantics.
    pub is_fm_mode: bool,
    /// Stage playback makes shuffle unavailable with its own reason.
    pub is_stage_playback: bool,
}

/// Compose the five-grid exactly as useWallToolsCommonActions: order
/// shuffle → theme → queue → player → settings, cells vanishing without
/// a host except queue.
pub fn common_actions(snapshot: WallToolsSnapshot, island_open: bool) -> Vec<WallToolsQuickAction> {
    let mut cells = Vec::new();
    if snapshot.has_host {
        cells.push(WallToolsQuickAction {
            id: "shuffle-queue",
            label_key: "wallTools.shuffle",
            disabled: !snapshot.can_shuffle_queue,
            busy: false,
            status_key: if snapshot.can_shuffle_queue {
                None
            } else if snapshot.is_stage_playback {
                Some("wallTools.shuffleUnavailableInStage")
            } else {
                Some("wallTools.shuffleUnavailable")
            },
            keep_open: true,
            expanded: None,
        });
        let theme_busy = snapshot.theme_generation == ThemeGeneration::Busy;
        cells.push(WallToolsQuickAction {
            id: "generate-theme",
            label_key: "wallTools.theme",
            disabled: snapshot.theme_generation != ThemeGeneration::Ready,
            busy: theme_busy,
            status_key: if theme_busy {
                Some("wallTools.themeBusy")
            } else if snapshot.theme_generation == ThemeGeneration::Unavailable {
                Some("wallTools.themeUnavailable")
            } else {
                None
            },
            keep_open: true,
            expanded: None,
        });
    }
    // The queue cell renders even without a host — disabled.
    let queue_available = snapshot.has_host && !snapshot.is_fm_mode;
    let island_shown = queue_available && island_open;
    cells.push(WallToolsQuickAction {
        id: "queue",
        label_key: "wallTools.queue",
        disabled: !queue_available,
        busy: false,
        status_key: if snapshot.has_host && snapshot.is_fm_mode {
            Some("wallTools.queueUnavailableInFm")
        } else if queue_available {
            Some(if island_shown { "wallTools.queueHide" } else { "wallTools.queueShow" })
        } else {
            None
        },
        keep_open: true,
        expanded: if queue_available { Some(island_shown) } else { None },
    });
    if snapshot.has_host {
        cells.push(WallToolsQuickAction {
            id: "open-player",
            label_key: "wallTools.openPlayer",
            disabled: !snapshot.has_current_song,
            busy: false,
            status_key: if snapshot.has_current_song { None } else { Some("wallTools.openPlayerUnavailable") },
            keep_open: false,
            expanded: None,
        });
        cells.push(WallToolsQuickAction {
            id: "open-settings",
            label_key: "wallTools.openSettings",
            disabled: false,
            busy: false,
            status_key: None,
            keep_open: false,
            expanded: None,
        });
    }
    cells
}

/// The volume row's icon tier — 0/muted, below half, the rest (same tiers
/// as the player page's volume row).
pub fn volume_icon_tier(shown_value: f64) -> u8 {
    if shown_value == 0.0 {
        0
    } else if shown_value < 0.5 {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostless_composition() {
        let cells = common_actions(
            WallToolsSnapshot {
                theme_generation: ThemeGeneration::Unavailable,
                can_shuffle_queue: false,
                has_host: false,
                has_current_song: false,
                is_fm_mode: false,
                is_stage_playback: false,
            },
            false,
        );
        // Only the queue cell renders, disabled, no status.
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].id, "queue");
        assert!(cells[0].disabled);
        assert_eq!(cells[0].status_key, None);
    }

    #[test]
    fn fm_gates_queue_but_keeps_preference() {
        let cells = common_actions(
            WallToolsSnapshot {
                theme_generation: ThemeGeneration::Ready,
                can_shuffle_queue: true,
                has_host: true,
                has_current_song: true,
                is_fm_mode: true,
                is_stage_playback: false,
            },
            true,
        );
        let queue = cells.iter().find(|cell| cell.id == "queue").expect("queue cell");
        assert!(queue.disabled);
        assert_eq!(queue.status_key, Some("wallTools.queueUnavailableInFm"));
        // expanded None — the island does not show under FM even with the
        // preference open.
        assert_eq!(queue.expanded, None);
    }

    #[test]
    fn stage_shuffle_reason() {
        let cells = common_actions(
            WallToolsSnapshot {
                theme_generation: ThemeGeneration::Ready,
                can_shuffle_queue: false,
                has_host: true,
                has_current_song: true,
                is_fm_mode: false,
                is_stage_playback: true,
            },
            false,
        );
        let shuffle = cells.iter().find(|cell| cell.id == "shuffle-queue").expect("shuffle");
        assert_eq!(shuffle.status_key, Some("wallTools.shuffleUnavailableInStage"));
        assert!(shuffle.keep_open);
    }

    #[test]
    fn theme_busy_status() {
        let cells = common_actions(
            WallToolsSnapshot {
                theme_generation: ThemeGeneration::Busy,
                can_shuffle_queue: true,
                has_host: true,
                has_current_song: true,
                is_fm_mode: false,
                is_stage_playback: false,
            },
            false,
        );
        let theme = cells.iter().find(|cell| cell.id == "generate-theme").expect("theme");
        assert!(theme.busy && theme.disabled);
        assert_eq!(theme.status_key, Some("wallTools.themeBusy"));
    }

    #[test]
    fn volume_tiers() {
        assert_eq!(volume_icon_tier(0.0), 0);
        assert_eq!(volume_icon_tier(0.49), 1);
        assert_eq!(volume_icon_tier(0.5), 2);
        assert_eq!(volume_icon_tier(1.0), 2);
    }
}
