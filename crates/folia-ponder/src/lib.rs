//! Ponder (思索) tutorial system core, ported from upstream `src/types/ponder.ts` and
//! `src/utils/ponder/`. Pure logic only — scene DSL types, timeline compilation, anchor resolution,
//! focus-frame beats, keyframe seeking, stage layout, skeleton fitting, seen records, hint gating,
//! index filtering. DOM measurement, animejs, React and storage writes are host-injected at the same
//! boundaries upstream injects them (readRect, localStorage, viewport).
//!
//! Note for the migration record: upstream Ponder is NOT an AI feature — it is the interactive
//! tutorial system. The reevaluation's "prompt/schema/session/cache" phrasing mapped onto it is, in
//! reality: the scene DSL schema (types.rs), timeline/session semantics (compile/keyframes/session),
//! and the seen-record persistence (session.rs). The AI text client (`electron/aiTextClient.cjs` +
//! `shared/ai/`) is a separate feature family already partially present in `folia-ai` (theme
//! generation); Ponder itself never calls it.

mod anchors;
pub mod bravais;
pub mod bravais_seam;
pub mod hints;
pub mod motion;
mod compile;
mod focus;
mod keyframes;
mod session;
mod stage;
pub mod types;

pub use anchors::{anchor_point_to_px, relative_rect_to_px, resolve_ponder_anchors, viewport_rect_to_px};
pub use compile::compile_ponder_scene;
pub use focus::{PonderCaptionWindow, PonderFocusBeat, PonderFocusBox, caption_windows, focus_beats, focus_frame_box};
pub use keyframes::{keyframe_index_at, keyframe_settle_at, keyframe_ticks, next_keyframe_at, prev_keyframe_at};
pub use session::{
    HasPonderId, PonderHintVisibility, PonderIndexFilter, filter_ponder_index, parse_ponder_seen, serialize_ponder_seen,
    should_offer_ponder_hint, with_ponder_seen,
};
pub use stage::{FitChrome, PonderStageScreen, fit_rects_to_stage, ponder_stage_screen};
pub use types::{
    PONDER_AUTO_ADVANCE_MS, PONDER_DEFAULT_DWELL_MS, PONDER_HIGHLIGHT_MAX_OPACITY, PonderAnchorPoint, PonderAnchorRole,
    PonderAnchorSource, PonderKeyframe, PonderRect, PonderRelativeRect, PonderSceneScript, PonderStep, PonderTimelineEntry,
    PonderTimelinePlan, PonderViewportRect,
};
