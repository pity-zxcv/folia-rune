//! The Ponder scene DSL types of upstream `src/types/ponder.ts`: target registration, scene scripts,
//! compile products. Scenes are data here exactly as they are object literals upstream; serde field
//! names match the TS shapes camelCase-verbatim so a scene could round-trip as JSON. DOM, animejs and
//! React never appear — the same constraint upstream documents for its own node-environment unit tests.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A pixel rectangle. `radius` is a CSS length/percentage verbatim, as upstream hands it to CSS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PonderRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<String>,
}

/// A rectangle in viewport proportions, for elements not in the DOM when the lesson starts.
/// `anchor_x`/`anchor_y` decide whether left/top name an edge or the center.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderViewportRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// height ÷ width locking the shape: when present the height derives from the width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_x: Option<AnchorEdgeX>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_y: Option<AnchorEdgeY>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnchorEdgeX {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnchorEdgeY {
    Top,
    Center,
    Bottom,
}

/// A point anchored on a skeleton frame: normalized coordinates + pixel offset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderAnchorPoint {
    pub anchor: String,
    /// 0..1, default 0.5
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// 0..1, default 0.5
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<PonderAnchorOffset>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderAnchorOffset {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
}

/// A rectangle in the 0..1 coordinate system of its source rect, CSS inset + aspect-square semantics.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PonderRelativeRect {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub square: Option<bool>,
    /// height = pixel width × aspect; square is the aspect-1 special case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<f64>,
}

/// How a skeleton frame is drawn: its role decides border, inner texture and label placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PonderAnchorRole {
    Surface,
    Control,
    Rail,
    Marker,
    /// Geometry only — highlight fills and pointing targets, the frame itself invisible.
    Region,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PonderLabelPlacement {
    Above,
    Below,
    Inside,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderAnchorCommon {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<PonderAnchorRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_placement: Option<PonderLabelPlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_hidden: Option<bool>,
    /// The frame's corner radius, handed to CSS verbatim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<String>,
}

/// Where a skeleton frame comes from: measured DOM, viewport proportions, another rect's relative
/// geometry, or a derivation (expand or point-and-size) of another anchor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PonderAnchorSource {
    #[serde(rename_all = "camelCase")]
    Dom {
        selector: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback: Option<PonderViewportRect>,
        #[serde(flatten)]
        common: PonderAnchorCommon,
    },
    #[serde(rename_all = "camelCase")]
    Synthetic {
        rect: PonderViewportRect,
        #[serde(flatten)]
        common: PonderAnchorCommon,
    },
    #[serde(rename_all = "camelCase")]
    Relative {
        from: String,
        rect: PonderRelativeRect,
        #[serde(flatten)]
        common: PonderAnchorCommon,
    },
    #[serde(rename_all = "camelCase")]
    Derived {
        from: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expand: Option<PonderExpand>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<PonderAnchorPoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<PonderSize>,
        #[serde(flatten)]
        common: PonderAnchorCommon,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderExpand {
    #[serde(default)]
    pub left: f64,
    #[serde(default)]
    pub right: f64,
    #[serde(default)]
    pub top: f64,
    #[serde(default)]
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderSize {
    pub width: f64,
    pub height: f64,
}

impl PonderAnchorSource {
    pub fn common(&self) -> &PonderAnchorCommon {
        match self {
            Self::Dom { common, .. } | Self::Synthetic { common, .. } | Self::Relative { common, .. } | Self::Derived { common, .. } => common,
        }
    }
}

/// The scene primitives. `with_previous` starts the step with the previous sequential one instead of
/// after it; `keyframe` marks its start on the progress rail. `pause` is upstream's pausePoint: a short
/// dwell that continues by itself and is always a keyframe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PonderStep {
    #[serde(rename_all = "camelCase")]
    Caption {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with_previous: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyframe: Option<bool>,
        text_key: String,
        duration_ms: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point_to: Option<PonderPointTo>,
    },
    #[serde(rename_all = "camelCase")]
    Cursor {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with_previous: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyframe: Option<bool>,
        to: PonderAnchorPoint,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<PonderAnchorPoint>,
        duration_ms: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ease: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        press: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Drag {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with_previous: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyframe: Option<bool>,
        from: PonderAnchorPoint,
        to: PonderAnchorPoint,
        duration_ms: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ease: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Keypress {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with_previous: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyframe: Option<bool>,
        keys: Vec<String>,
        /// An anchor point or the literal "bottom" — kept as raw JSON, as upstream's union is.
        at: serde_json::Value,
        duration_ms: f64,
    },
    #[serde(rename_all = "camelCase")]
    Highlight {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with_previous: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyframe: Option<bool>,
        anchor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        intensity: Option<[f64; 2]>,
        duration_ms: f64,
    },
    #[serde(rename_all = "camelCase")]
    Reveal {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with_previous: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyframe: Option<bool>,
        anchor: String,
        duration_ms: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transition: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    SurfaceState {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with_previous: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyframe: Option<bool>,
        anchor: String,
        state: String,
        duration_ms: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transition: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Pause {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with_previous: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyframe: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dwell_ms: Option<f64>,
    },
}

impl PonderStep {
    pub fn id(&self) -> &str {
        match self {
            Self::Caption { id, .. }
            | Self::Cursor { id, .. }
            | Self::Drag { id, .. }
            | Self::Keypress { id, .. }
            | Self::Highlight { id, .. }
            | Self::Reveal { id, .. }
            | Self::SurfaceState { id, .. }
            | Self::Pause { id, .. } => id,
        }
    }

    pub fn with_previous(&self) -> bool {
        let value = match self {
            Self::Caption { with_previous, .. }
            | Self::Cursor { with_previous, .. }
            | Self::Drag { with_previous, .. }
            | Self::Keypress { with_previous, .. }
            | Self::Highlight { with_previous, .. }
            | Self::Reveal { with_previous, .. }
            | Self::SurfaceState { with_previous, .. }
            | Self::Pause { with_previous, .. } => with_previous,
        };
        value.unwrap_or(false)
    }

    pub fn keyframe(&self) -> bool {
        let value = match self {
            Self::Caption { keyframe, .. }
            | Self::Cursor { keyframe, .. }
            | Self::Drag { keyframe, .. }
            | Self::Keypress { keyframe, .. }
            | Self::Highlight { keyframe, .. }
            | Self::Reveal { keyframe, .. }
            | Self::SurfaceState { keyframe, .. }
            | Self::Pause { keyframe, .. } => keyframe,
        };
        value.unwrap_or(false)
    }

    pub fn is_pause(&self) -> bool {
        matches!(self, Self::Pause { .. })
    }

    pub fn is_caption(&self) -> bool {
        matches!(self, Self::Caption { .. })
    }

    /// The caption's pointed anchor, when it is a caption that points.
    pub fn caption_anchor(&self) -> Option<&str> {
        match self {
            Self::Caption { point_to: Some(point), .. } => Some(point.anchor.as_str()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderPointTo {
    pub anchor: String,
}

/// The default pause dwell, left for reading the caption.
pub const PONDER_DEFAULT_DWELL_MS: f64 = 1400.0;
/// The auto-advance countdown after a chapter ends.
pub const PONDER_AUTO_ADVANCE_MS: f64 = 2000.0;
/// Highlight fill opacity ceiling: DSL intensity 0..1 multiplies this.
pub const PONDER_HIGHLIGHT_MAX_OPACITY: f64 = 0.3;

/// One chapter: a flattened scene script. `is_available` upstream is a closure evaluated on entry;
/// here availability is a host decision before compile, so the field does not exist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderSceneScript {
    pub id: String,
    pub title_key: String,
    pub anchors: BTreeMap<String, PonderAnchorSource>,
    pub steps: Vec<PonderStep>,
}

/// `compilePonderScene`'s product: the flattened timeline, free of any animation-library concept.
#[derive(Debug, Clone, PartialEq)]
pub struct PonderTimelineEntry {
    pub step: PonderStep,
    pub at_ms: f64,
    pub duration_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PonderKeyframe {
    pub step_id: String,
    pub at_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PonderTimelinePlan {
    pub total_ms: f64,
    pub entries: Vec<PonderTimelineEntry>,
    pub keyframes: Vec<PonderKeyframe>,
}
