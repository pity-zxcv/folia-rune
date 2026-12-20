//! Port of upstream `utils/playerOverlayGeometry.ts` + the host-agnostic core of
//! `services/playerOverlayLayout.ts`: how native player chrome registers itself as
//! obstacles so mods and overlays know where they cannot go. DOM measurement,
//! ResizeObserver and the 80ms debounce timer are host concerns; the geometry,
//! keyed-merge semantics and the measure memo are verbatim here.

/// A layout rect in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl LayoutRect {
    fn right(&self) -> f64 { self.left + self.width }
    fn bottom(&self) -> f64 { self.top + self.height }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObstacleRole {
    Control,
    /// Other roles upstream are free-form strings in the contract; the host
    /// roles in use are 'control'-ish. Extended as needed.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObstacleKind {
    Control,
    RevealArea,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerObstacle {
    pub role: &'static str,
    pub kind: ObstacleKind,
    pub rect: LayoutRect,
}

/// One registered obstacle with its host key (native identity stays in the host,
/// even when two controls share a public role).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeObstacle {
    pub key: &'static str,
    pub obstacle: PlayerObstacle,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlayerInsets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerLayout {
    pub bounds: LayoutRect,
    pub insets: PlayerInsets,
    /// Sorted by key, one entry per key, frozen semantics (value equality only).
    pub obstacles: Vec<PlayerObstacle>,
}

/// `clipPlayerLayoutRect` verbatim: clipped to the player's viewport bounds;
/// non-finite or empty clips drop out.
pub fn clip_player_layout_rect(rect: LayoutRect, bounds: LayoutRect) -> Option<LayoutRect> {
    if ![rect.left, rect.top, rect.width, rect.height].iter().all(|v| v.is_finite()) {
        return None;
    }
    let left = bounds.left.max(rect.left);
    let top = bounds.top.max(rect.top);
    let right = (bounds.left + bounds.width).min(rect.right());
    let bottom = (bounds.top + bounds.height).min(rect.bottom());
    if right <= left || bottom <= top {
        return None;
    }
    Some(LayoutRect { left, top, width: right - left, height: bottom - top })
}

/// `freezePlayerLayout` verbatim: keyed controls may coexist while an old instance
/// exits — both are reserved as their union until it unmounts. Obstacles sort by key;
/// insets clamp into the bounds.
pub fn freeze_player_layout(bounds: LayoutRect, obstacles: &[NativeObstacle], insets: PlayerInsets) -> PlayerLayout {
    let mut by_key: std::collections::BTreeMap<&str, PlayerObstacle> = std::collections::BTreeMap::new();
    for native in obstacles {
        let Some(rect) = clip_player_layout_rect(native.obstacle.rect, bounds) else { continue };
        let merged = match by_key.get(native.key) {
            Some(previous) => {
                let left = previous.rect.left.min(rect.left);
                let top = previous.rect.top.min(rect.top);
                LayoutRect {
                    left,
                    top,
                    width: previous.rect.right().max(rect.right()) - left,
                    height: previous.rect.bottom().max(rect.bottom()) - top,
                }
            }
            None => rect,
        };
        by_key.insert(native.key, PlayerObstacle { role: native.obstacle.role, kind: native.obstacle.kind, rect: merged });
    }
    let inset = |value: f64, limit: f64| if value.is_finite() { value.clamp(0.0, limit) } else { 0.0 };
    let top = inset(insets.top, bounds.height);
    let left = inset(insets.left, bounds.width);
    PlayerLayout {
        bounds,
        insets: PlayerInsets {
            top,
            left,
            right: inset(insets.right, bounds.width - left),
            bottom: inset(insets.bottom, bounds.height - top),
        },
        obstacles: by_key.into_values().collect(),
    }
}

/// `samePlayerLayout` verbatim — value equality over bounds, insets and the
/// ordered obstacles (role/kind/rect).
pub fn same_player_layout(left: Option<&PlayerLayout>, right: Option<&PlayerLayout>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => {
            left.bounds == right.bounds && left.insets == right.insets && left.obstacles == right.obstacles
        }
        _ => false,
    }
}

/// The registry's measure memo: entries are host-registered rect readers; `measure`
/// produces the frozen layout only when the root is live and non-empty, and the
/// memo reports whether the snapshot actually changed (upstream's measure/notify
/// split — subscribers are the host's concern).
#[derive(Default)]
pub struct OverlayRegistry {
    entries: Vec<Box<dyn Fn(LayoutRect) -> Option<NativeObstacle>>>,
    snapshot: Option<PlayerLayout>,
}

impl OverlayRegistry {
    pub fn register(&mut self, read: Box<dyn Fn(LayoutRect) -> Option<NativeObstacle>>) -> usize {
        self.entries.push(read);
        self.entries.len() - 1
    }

    /// Upstream's dispose-by-token: the entry slot is dropped.
    pub fn dispose(&mut self, token: usize) {
        if token < self.entries.len() {
            self.entries.remove(token);
        }
    }

    /// `measure` verbatim: null unless the bounds are live and non-empty; true when
    /// the snapshot changed. `bounds_live` stands in for `root.isConnected`.
    pub fn measure(&mut self, bounds: Option<LayoutRect>, insets: PlayerInsets) -> bool {
        let next = match bounds {
            Some(bounds) if bounds.width > 0.0 && bounds.height > 0.0 => {
                let obstacles: Vec<NativeObstacle> = self.entries.iter().filter_map(|read| read(bounds)).collect();
                Some(freeze_player_layout(bounds, &obstacles, insets))
            }
            _ => None,
        };
        if same_player_layout(self.snapshot.as_ref(), next.as_ref()) {
            return false;
        }
        self.snapshot = next;
        true
    }

    pub fn get(&self) -> Option<&PlayerLayout> {
        self.snapshot.as_ref()
    }
}
