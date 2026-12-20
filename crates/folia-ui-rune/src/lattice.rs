//! The Lattice queue-collage surface — the poster wall of the play queue.
//! Line-by-line port of upstream `src/components/app/lattice/PosterWall.tsx`
//! + `LatticePoster.tsx` + `latticeModel.ts` over the verified wall geometry
//! (`crate::lattice_wall` / `crate::wall_fixed` / `crate::wall_motion`).
//!
//! Constants and structure follow upstream exactly: METRICS 128/8, OVERSCAN
//! 500, CAMERA_HOME (34, 80), scale breakpoints 640/1100 → 0.52/0.64/0.76,
//! entrance wave stagger 0.03/cell-step max 0.34s lift 90 scale 0.88, exit
//! reverse-wave 0.28s cubic-bezier(0.4,0,1,1), expansion reflow spring
//! 300/34, controls reveal 140ms+240ms rise 12px, camera pan 0.42s
//! cubic-bezier(0.22,1,0.36,1).

use std::time::Instant;

use rune::{Color, El, TextStyle, el, text, row, col};

use crate::lattice_wall::{
    self, Bounds, Geometry, Instance, Metrics, Rect,
};

/// `METRICS` upstream: CELL_SIZE 128, GAP 8.
pub const LATTICE_METRICS: Metrics = Metrics { cell_size: 128.0, gap: 8.0 };
/// `OVERSCAN`.
pub const OVERSCAN: f64 = 500.0;
/// `CAMERA_HOME` — where the wall's top left stands when it opens with
/// nothing to go to: under the wall's buttons.
pub const CAMERA_HOME: (f64, f64) = (34.0, 80.0);
/// `ENTRANCE_STAGGER` / `ENTRANCE_MAX_DELAY` / `ENTRANCE_WINDOW` — the
/// metro-tile landing wave.
pub const ENTRANCE_STAGGER: f64 = 0.03;
pub const ENTRANCE_MAX_DELAY: f64 = 0.34;
pub const ENTRANCE_WINDOW_MS: u64 = 1100;
/// `ENTRANCE_LIFT` — how far above its slot a landing tile starts, world
/// units.
pub const ENTRANCE_LIFT: f64 = 90.0;
/// Exit wave: 0.28s cubic-bezier(0.4, 0, 1, 1), scale 0.88.
pub const EXIT_DURATION: f64 = 0.28;
/// `EXPANDED_SIZE` — longest edge the gear expansion hands a card:
/// 6 * (128 + 8) - 8 = 808.
pub const EXPANDED_SIZE: f64 = 6.0 * (128.0 + 8.0) - 8.0;
/// `MAX_RESERVED_VIEWPORTS` — how much of the flight path may stay rendered
/// while the camera travels, in viewports.
pub const MAX_RESERVED_VIEWPORTS: f64 = 3.0;

/// `getScale` — camera scale follows the width breakpoints.
pub fn camera_scale_for_width(width: f64) -> f64 {
    if width < 640.0 {
        0.52
    } else if width < 1100.0 {
        0.64
    } else {
        0.76
    }
}

/// `LatticeSection` — a tile's position relative to the playhead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Played,
    Now,
    Upcoming,
}

/// `LatticeTile['kind']` — the queue wall's tiles are songs; the variant
/// exists because upstream's radio-wall model filters collection tiles out
/// of the radio row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatticeTileKind {
    Song,
    Collection,
}

/// `LatticeSongTile` — one tile of the queue wall (the queue is the only
/// source of truth; collection payloads are N/A in the local port, but the
/// kind discriminator is part of the upstream model).
#[derive(Debug, Clone, PartialEq)]
pub struct LatticeTile {
    pub id: String,
    pub queue_index: usize,
    pub title: String,
    pub artist: String,
    pub section: Section,
    pub kind: LatticeTileKind,
}

/// `buildLatticeTiles` — marks each entry relative to the playhead; the
/// queue is already de-duplicated by the queue controller. `current_index`
/// is the playhead's position in the queue (`queueIndexOf`).
pub fn build_lattice_tiles(entries: &[(String, String, String)], current_index: Option<usize>) -> Vec<LatticeTile> {
    entries
        .iter()
        .enumerate()
        .map(|(index, (id, title, artist))| {
            let section = match current_index {
                Some(current) if index == current => Section::Now,
                Some(current) if index < current => Section::Played,
                _ => Section::Upcoming,
            };
            LatticeTile {
                id: id.clone(),
                queue_index: index,
                title: title.clone(),
                artist: artist.clone(),
                section,
                kind: LatticeTileKind::Song,
            }
        })
        .collect()
}

/// `fallbackBackground` — the coverless gradient: hue from the tile id's
/// char codes, linear-gradient(145deg, hsl(hue 68% 58%), hsl((hue+52)%360 62% 18%)).
pub fn fallback_hue(id: &str) -> (f64, f64) {
    let hue = id.chars().map(|c| c as u64).sum::<u64>() % 360;
    (hue as f64, ((hue as u64 + 52) % 360) as f64)
}

/// hsl → rgb for the fallback gradient stops (CSS hsl, s/l in percent).
pub fn hsl_color(hue: f64, saturation: f64, lightness: f64, alpha: f32) -> Color {
    let h = hue / 60.0;
    let s = saturation / 100.0;
    let l = lightness / 100.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color { r: (r + m) as f32, g: (g + m) as f32, b: (b + m) as f32, a: alpha }
}

/// The camera: `screen = camera + world * scale` (upstream LatticeCamera).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatticeCamera {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

/// `getWorldBounds` — the world rect the viewport shows.
pub fn world_bounds(camera: LatticeCamera, viewport: (f64, f64)) -> Bounds {
    Bounds {
        left: -camera.x / camera.scale,
        top: -camera.y / camera.scale,
        right: (viewport.0 - camera.x) / camera.scale,
        bottom: (viewport.1 - camera.y) / camera.scale,
    }
}

/// World point the viewport is centred on (`getViewportCenter`).
pub fn viewport_center(camera: LatticeCamera, viewport: (f64, f64)) -> (f64, f64) {
    (
        (viewport.0 / 2.0 - camera.x) / camera.scale,
        (viewport.1 / 2.0 - camera.y) / camera.scale,
    )
}

/// The pan target that centres the viewport on a world rect
/// (useWallCameraPan's `panTo` target computation).
pub fn pan_target(camera: LatticeCamera, viewport: (f64, f64), rect: Rect) -> LatticeCamera {
    LatticeCamera {
        x: viewport.0 / 2.0 - (rect.x + rect.width / 2.0) * camera.scale,
        y: viewport.1 / 2.0 - (rect.y + rect.height / 2.0) * camera.scale,
        scale: camera.scale,
    }
}

/// `cubic-bezier(0.22, 1, 0.36, 1)` — the camera pan ease (framer's
/// easeOut-ish bezier). Evaluated as browsers do.
/// The expansion reflow spring (upstream WALL_REFLOW_SPRING: stiffness 300,
/// damping 34, mass 1 — damping ratio ≈ 0.98, nearly critically damped, no
/// overshoot). Normalized progress is distance-independent because the
/// system is linear, so one curve serves every axis of every tile.
/// Analytic solution of the underdamped spring from rest:
/// x(t) = 1 - e^(-zwt) * (cos(wd t) + (zw/wd) sin(wd t)).
pub fn reflow_spring_progress(t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    let omega = 300.0f64.sqrt();
    let zeta = 34.0 / (2.0 * omega);
    let wd = omega * (1.0 - zeta * zeta).sqrt();
    let zw = zeta * omega;
    let decay = (-zw * t).exp();
    let x = 1.0 - decay * ((wd * t).cos() + (zw / wd) * (wd * t).sin());
    // Framer rests the spring when the value and velocity both sit inside
    // epsilon of the target; the tail of this curve is indistinguishable
    // past 1.2s (|1-x| < 0.002), so clamp there.
    if t >= 1.2 {
        1.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

/// The grown card's controls reveal (upstream WALL_REFLOW_CONTROLS_REVEAL):
/// 140ms after the card starts, the row fades in over 240ms rising 12px.
pub const CONTROLS_REVEAL_DELAY: f64 = 0.140;
pub const CONTROLS_REVEAL_DURATION: f64 = 0.240;
pub const CONTROLS_REVEAL_RISE: f64 = 12.0;

pub fn pan_ease(progress: f64) -> f64 {
    crate::collection::cubic_bezier(0.22, 1.0, 0.36, 1.0, progress as f32) as f64
}

/// The exit-wave ease: cubic-bezier(0.4, 0, 1, 1).
pub fn exit_ease(progress: f64) -> f64 {
    crate::collection::cubic_bezier(0.4, 0.0, 1.0, 1.0, progress as f32) as f64
}

/// Entrance wave delay for a rect: steps measured in cells from the
/// viewport's top-left (`getEntranceDelay`).
pub fn entrance_delay(rect_x: f64, rect_y: f64, bounds: Bounds) -> f64 {
    let steps = (rect_x - bounds.left).max(0.0) + (rect_y - bounds.top).max(0.0);
    ((steps / (LATTICE_METRICS.cell_size + LATTICE_METRICS.gap)) * ENTRANCE_STAGGER).min(ENTRANCE_MAX_DELAY)
}

/// Exit wave delay: the reverse of the entrance order
/// (`ENTRANCE_MAX_DELAY - entrance`).
pub fn exit_delay(rect_x: f64, rect_y: f64, bounds: Bounds) -> f64 {
    ENTRANCE_MAX_DELAY - entrance_delay(rect_x, rect_y, bounds)
}

/// The wall's dressing inputs (upstream useLatticeSettingsStore + the theme
/// variables wall.css reads).
pub struct LatticeDressing {
    pub vignette: bool,
    pub lights_on: bool,
    pub tint_enabled: bool,
    pub tint_custom: bool,
    pub tint_color: Color,
    pub tint_intensity: f32,
    pub accent: Color,
    pub secondary: Color,
    pub background: Color,
    pub daylight: bool,
}

/// What the lattice surface reads and mutates on app state.
pub trait LatticeScreen {
    /// The wall's tiles in queue order.
    fn lattice_tiles(&self) -> &[LatticeTile];
    /// The viewport size in points.
    fn lattice_viewport(&self) -> (f64, f64);
    /// Report outward whether the playing song's poster is currently visible
    /// on the wall — the input to upstream `showsCapsule`, which hides the
    /// floating player capsule on the lattice view while it is. Called during
    /// view build, so implementations must use interior mutability.
    fn lattice_report_current_poster_visible(&self, _visible: bool) {}
    /// The live camera.
    fn lattice_camera(&self) -> LatticeCamera;
    fn lattice_set_camera(&mut self, camera: LatticeCamera);
    /// The pan animation: start instant + from/to cameras while flying.
    fn lattice_pan(&self) -> Option<(Instant, LatticeCamera, LatticeCamera)>;
    fn lattice_set_pan(&mut self, pan: Option<(Instant, LatticeCamera, LatticeCamera)>);
    /// The grown poster's instance id, if any.
    fn lattice_active(&self) -> Option<String>;
    fn lattice_set_active(&mut self, instance_id: Option<String>);
    /// The keyboard-focused instance id.
    fn lattice_focused(&self) -> Option<String>;
    fn lattice_set_focused(&mut self, instance_id: Option<String>);
    /// When the wall opened (the entrance wave's clock).
    fn lattice_opened_at(&self) -> Option<Instant>;
    /// Whether reduced motion is on for the lattice surface.
    fn lattice_reduced_motion(&self) -> bool;
    /// The wall handoff session resolved for the lattice side (upstream
    /// useLatticeWallHandoff's session+role), None outside a handoff.
    fn lattice_wall_handoff(&self) -> Option<crate::wall_handoff::WallHandoffView> {
        None
    }
    /// `latticeBadgeCurrentOnly` (#930).
    fn lattice_badge_current_only(&self) -> bool;
    /// The wall's dressing: vignette/lights/tint toggles and theme colours.
    fn lattice_dressing(&self) -> LatticeDressing;
    /// The cover art for a tile, if loaded (path into the image cache).
    fn lattice_cover(&self, tile_id: &str) -> Option<&std::path::Path>;
    fn lattice_image_cache(&self) -> Option<&rune::ImageCache>;
    fn window_scale(&self) -> f32;

    // --- actions ---
    /// Play the tile's song with the queue as context (single click on an
    /// expanded non-current tile, double-click, Enter).
    fn lattice_play_tile(&mut self, queue_index: usize, tx: &mut rune::Tx);
    /// A tile's own static duration in seconds (upstream tile.song.durationMs
    /// / 1000) — shown on non-current tiles' chrome.
    fn lattice_tile_duration(&self, queue_index: usize) -> f64;
    /// Double-click semantics (#834): never pauses the playing song.
    fn lattice_play_from_wall(&mut self, queue_index: usize, tx: &mut rune::Tx);
    /// Toggle playback of the current song.
    fn lattice_toggle_playback(&mut self, tx: &mut rune::Tx);
    /// Navigate to the player surface.
    fn lattice_open_player(&mut self, tx: &mut rune::Tx);
    /// Leave the wall (back).
    fn lattice_back(&mut self, tx: &mut rune::Tx);
    /// Seek the current song (expanded tile's seek bar).
    fn lattice_seek(&mut self, time: f64, tx: &mut rune::Tx);
    /// Grow the tile at `queue_index` on the seat nearest the viewport
    /// centre and fly the camera to its expanded rect (upstream
    /// expandPoster/focusTile: layout.nearest + layout.grown + panTo).
    fn lattice_expand(&mut self, queue_index: usize, tx: &mut rune::Tx);
    /// Drag panning: incremental deltas of one drag event chain (rune Drag
    /// dx/dy are cumulative per gesture). Implemented in the app with a
    /// DragPan scratch, exactly like HexWall::wall_drag.
    fn lattice_drag(&mut self, phase: rune::Phase, dx: f32, dy: f32);
    /// LatticeQuickActions' scratchpad button: collect the tile's song with
    /// the queue origin label.
    fn lattice_collect(&mut self, queue_index: usize);
    /// The corner locate button / locator answer: grow the playing song's
    /// tile and take the camera to it (upstream focusTile).
    fn lattice_locate_playing(&mut self, tx: &mut rune::Tx);
    /// Whether the playing song's lyrics carry any visible text — upstream
    /// LatticeLyrics' `enabled` gate (lines.some(fullText.trim())); without
    /// it the lyric scene never readies and the copy stays bottom-left.
    fn lattice_lyrics_available(&self) -> bool;
    /// The reflow animation's start position for an instance, when one is
    /// in flight: the rect it animates from plus the clock the whole wave
    /// shares (upstream runs the spring per poster from the same render).
    fn lattice_reflow_from(&self, instance_id: &str) -> Option<(std::time::Instant, lattice_wall::Rect)>;
    /// When the expansion state last changed — the chrome reveal's clock.
    fn lattice_expansion_since(&self) -> Option<std::time::Instant>;
    /// The hovered poster's instance id (hover disclosure drives the pop
    /// scale, the tint lift and the chrome reveal upstream).
    fn lattice_hovered(&self) -> Option<String>;
    fn lattice_set_hovered(&mut self, id: Option<String>);
    /// Transport for the expanded chrome: (playing, position, duration) of
    /// the live playback — read only by the grown card, as upstream
    /// subscribes the transport context only there.
    fn lattice_transport(&self) -> (bool, f64, f64);
    /// Collapse the grown poster (Escape / a press on the bare wall).
    fn lattice_collapse(&mut self, tx: &mut rune::Tx);
    /// Move the keyboard focus one step in a direction (upstream moveFocus:
    /// the first press only adopts what is on screen).
    fn lattice_move_focus(&mut self, direction: u8, tx: &mut rune::Tx);
    /// A wheel event: `precise` deltas (trackpad) write straight into the
    /// camera per upstream; notched wheel steps accumulate into the pending
    /// displacement the per-frame smoothing chase consumes.
    fn lattice_wheel(&mut self, dx: f32, dy: f32, precise: bool);
    /// LatticeExtraControls: the configured slot pair + prev/next inline
    /// after the play button (playerControlSlotActions resolution). The FM
    /// filtering and the dislike button are N/A — the radio wall is out of
    /// the local-files port's scope.
    fn lattice_slot_primary(&self) -> crate::slots::SlotAction {
        crate::slots::DEFAULT_SLOT_PRIMARY
    }
    fn lattice_slot_secondary(&self) -> crate::slots::SlotAction {
        crate::slots::DEFAULT_SLOT_SECONDARY
    }
    fn lattice_slot_context(&self) -> crate::slots::SlotContext;
    fn lattice_slot_activate(&mut self, action: crate::slots::SlotAction, tx: &mut rune::Tx);
    /// The chrome details wipe: 0 hidden → 1 disclosed. Upstream animates
    /// grid-template-columns 0fr→1fr over 180ms with a 150ms opacity fade;
    /// rune has no clip primitive for the width wipe, so the port fades
    /// the buttons only — the divergence is documented in the audit.
    fn lattice_details_wipe(&self) -> f32 {
        1.0
    }

    // --- WallTools surface (src/components/wall/, shared with bravais) ---
    /// The tools panel open state (ephemeral, upstream useState).
    fn lattice_tools_open(&self) -> bool;
    fn lattice_set_tools_open(&mut self, open: bool);
    /// The queue island preference (persisted in lattice settings as
    /// `wallToolsQueueIslandOpen` — the port already stores it).
    fn lattice_island_open(&self) -> bool;
    fn lattice_set_island_open(&mut self, open: bool);
    /// The quick actions' host snapshot pieces the panel composes from
    /// (upstream wallToolsHost): shuffle availability is "not stage" in
    /// the port (no external stage playback), theme generation is N/A
    /// until theme-park — the cell renders disabled with its reason.
    fn lattice_tools_shuffle(&mut self, tx: &mut rune::Tx);
    /// Volume row: shown value (0 when muted), raw volume, mute state.
    fn lattice_volume_state(&self) -> (f64, bool);
    /// Preview write while dragging (upstream host.previewVolume — live
    /// without persisting); commit on release.
    fn lattice_volume_write(&mut self, value: f64, commit: bool);
    fn lattice_toggle_mute(&mut self);
    /// The wall's own entries: lights on/off + poster tint toggles.
    fn lattice_toggle_lights(&mut self);
    fn lattice_toggle_poster_tint(&mut self);
    /// The destination cell (Lattice → go home).
    fn lattice_go_home(&mut self, tx: &mut rune::Tx);
    fn lattice_open_settings(&mut self, tx: &mut rune::Tx);

    // --- queue island data + actions ---
    /// One island row: queue index, title, artist, whether it is the
    /// display song (current marker) or the internal playing song.
    fn lattice_queue_rows(&self) -> Vec<(usize, String, String, bool, bool)>;
    /// The display song's row within the island rows (-1 when absent).
    fn lattice_queue_current_row(&self) -> i64;
    fn lattice_queue_play(&mut self, index: usize, tx: &mut rune::Tx);
    fn lattice_queue_play_next(&mut self, index: usize);
    fn lattice_queue_move_to_end(&mut self, index: usize);
    fn lattice_queue_remove(&mut self, index: usize);
    fn lattice_queue_move(&mut self, from: usize, to: usize);
    fn lattice_queue_clear(&mut self);
    /// The drag session for reordering — ephemeral pointer state.
    fn lattice_queue_drag(&self) -> Option<crate::queue_drag_geometry::QueueDragState>;
    fn lattice_set_queue_drag(&mut self, drag: Option<crate::queue_drag_geometry::QueueDragState>);
}

/// One poster of the wall. `rect` is the slot the card is heading for in
/// world units (the reflow target while expanded).
#[allow(clippy::too_many_arguments)]
pub fn poster<S: LatticeScreen + 'static>(
    instance: &Instance,
    tile: &LatticeTile,
    rect: Rect,
    camera: LatticeCamera,
    expanded: bool,
    focused: bool,
    entrance: Option<f64>,
    badge_current_only: bool,
    cover: Option<&std::path::Path>,
    flip: Option<crate::wall_handoff::FlipRender>,
    s: &S,
) -> El {
    // The reflow spring (upstream WALL_REFLOW_SPRING, x/y/width/height all
    // on the same curve): while a wave is in flight the rendered rect lerps
    // from the snapshot the wave started with.
    let rect = match s.lattice_reflow_from(&instance.instance_id) {
        Some((started, from)) => {
            let progress = reflow_spring_progress(started.elapsed().as_secs_f64());
            if progress >= 1.0 {
                rect
            } else {
                Rect {
                    x: from.x + (rect.x - from.x) * progress,
                    y: from.y + (rect.y - from.y) * progress,
                    width: from.width + (rect.width - from.width) * progress,
                    height: from.height + (rect.height - from.height) * progress,
                }
            }
        }
        None => rect,
    };

    let gap = LATTICE_METRICS.gap;
    // Pop scale: every edge grows outward by exactly one layout gap
    // (independent ratios per axis), hover/focus only, never expanded.
    let hovered = s.lattice_hovered().as_deref() == Some(instance.instance_id.as_str());
    let popped = !expanded && (focused || hovered);
    let pop_x = if popped && rect.width > 0.0 { (rect.width + gap * 2.0) / rect.width } else { 1.0 };
    let pop_y = if popped && rect.height > 0.0 { (rect.height + gap * 2.0) / rect.height } else { 1.0 };

    // screen = camera + world * scale, pop scaling about the card's centre.
    let width = rect.width * camera.scale * pop_x;
    let height = rect.height * camera.scale * pop_y;
    let cx = (rect.x + rect.width / 2.0) * camera.scale + camera.x;
    let cy = (rect.y + rect.height / 2.0) * camera.scale + camera.y;
    let mut sx = cx - width / 2.0;
    let mut sy = cy - height / 2.0;

    // Entrance wave: lift 90 world units above the slot, scale 0.88,
    // opacity 0 — evaluated at `entrance` progress (Some during the wave).
    let mut opacity = 1.0_f32;
    let mut scale = 1.0_f64;
    if let Some(progress) = entrance {
        if progress < 1.0 {
            let inv = 1.0 - progress;
            sy -= ENTRANCE_LIFT * camera.scale * inv;
            scale = 0.88 + 0.12 * progress;
            opacity = progress as f32;
        }
    }
    let width = width * scale;
    let height = height * scale;
    sx = cx - width / 2.0;
    let sy_final = if entrance.is_some() && entrance.unwrap() < 1.0 {
        cy - height / 2.0 - ENTRANCE_LIFT * camera.scale * (1.0 - entrance.unwrap())
    } else {
        cy - height / 2.0
    };

    let is_current = tile.section == Section::Now;
    // The badge: queue number zero-padded, "now ·" prefix when playing.
    let badge = if is_current {
        format!("now · {:02}", tile.queue_index + 1)
    } else {
        format!("{:02}", tile.queue_index + 1)
    };
    let show_badge = !badge_current_only || is_current;

    // The poster body: cover fill or the fallback gradient, shade, badge,
    // title + artist. The expanded controls land in a follow-up slice
    // (LatticePlaybackControls); the expansion geometry and pan are here.
    let ink = Color { r: 0.96, g: 0.96, b: 0.98, a: 1.0 };
    let mut card = el()
        .key(format!("lattice_poster_{}", instance.instance_id.replace(':', "_")))
        .absolute(sx as f32, sy_final as f32)
        .w(width as f32)
        .h(height as f32)
        .radius(8.0)
        .clip_x()
        .clip_y()
        .opacity(opacity);

    // The flip wave's rotateY (upstream handoffTransform: perspective
    // 1400px at the poster's own centre — rune's default origin IS the
    // centre). The angle is evaluated per frame from the wave clock, so the
    // change must land instantly rather than spring.
    if let Some(flip) = flip {
        let angle = match flip {
            crate::wall_handoff::FlipRender::Upright => 0.0,
            crate::wall_handoff::FlipRender::Hold => -90.0_f64.to_radians(),
            crate::wall_handoff::FlipRender::Angle(radians) => radians,
        };
        if angle != 0.0 {
            card = card
                .rotate_y(angle as f32)
                .perspective(crate::wall_handoff::WALL_HANDOFF_PERSPECTIVE_PX as f32)
                .rotate_y_motion(rune::Anim::INSTANT);
        }
    }

    // Fallback gradient first, the decoded cover over it (production
    // layering: the image layers over the fallback when it arrives).
    let (h1, _h2) = fallback_hue(&tile.id);
    card = card.fill(hsl_color(h1, 68.0, 58.0, 1.0));
    if let (Some(cache), Some(path)) = (s.lattice_image_cache(), cover) {
        let image = cache.file_scaled(path, width.max(height) as f32, s.window_scale().max(1.0));
        card = card.pixels(image.pixels());
    }

    // The shade (upstream `.lattice-poster-shade`):
    // linear-gradient(180deg, shade/5% 34%, shade/24% 56%, shade/92% 100%),
    // the expanded card's own two-gradient band. `shade` is black at night
    // and white in daylight (--lattice-shade-rgb).
    let dressing = s.lattice_dressing();
    let shade_rgb = if dressing.daylight { 1.0 } else { 0.0 };
    let shade = |alpha: f32| Color { r: shade_rgb, g: shade_rgb, b: shade_rgb, a: alpha };
    let shade_el = if expanded {
        // Upstream stacks two gradients on the grown card:
        // linear-gradient(0deg, 86% 0%, 62% 14%, 26% 30%, 0% 46%) — the bottom
        // band that keeps the playback chrome readable (CSS 0deg starts at the
        // BOTTOM) — over linear-gradient(90deg, 88%, 50% 52%, 8%) — the
        // leftward darkening behind the copy column. rune angles share the CSS
        // convention, so 0.0 is the bottom band and FRAC_PI_2 left-to-right.
        el()
            .key("shade")
            .absolute(0.0, 0.0)
            .w(width as f32)
            .h(height as f32)
            .linear_gradient(0.0, [
                (0.0, shade(0.86)),
                (0.14, shade(0.62)),
                (0.30, shade(0.26)),
                (0.46, shade(0.0)),
                (1.0, shade(0.0)),
            ])
            .child(
                el()
                    .key("shade_side")
                    .absolute(0.0, 0.0)
                    .w(width as f32)
                    .h(height as f32)
                    .linear_gradient(std::f32::consts::FRAC_PI_2, [
                        (0.0, shade(0.88)),
                        (0.52, shade(0.50)),
                        (1.0, shade(0.08)),
                    ]),
            )
    } else {
        el()
            .key("shade")
            .absolute(0.0, 0.0)
            .w(width as f32)
            .h(height as f32)
            .linear_gradient(std::f32::consts::PI, [
                (0.0, shade(0.0)),
                (0.34, shade(0.05)),
                (0.56, shade(0.24)),
                (1.0, shade(0.92)),
            ])
    };
    card = card.child(shade_el);

    // The poster tint (upstream `.lattice-poster-tint`): theme-derived
    // 145deg gradient — or the flat custom colour — at the intensity's
    // opacity (x0.72 in daylight), lifted on the current and the focused
    // card. The hover lift is the documented approximation: rune views do
    // not read hover at build time, so the tint stays until focus.
    let tint_lifted = is_current || focused || expanded || hovered;
    if dressing.tint_enabled && !tint_lifted {
        let daylight_scale = if dressing.daylight { 0.72 } else { 1.0 };
        let alpha = (dressing.tint_intensity * daylight_scale).clamp(0.0, 1.0);
        let tint = if dressing.tint_custom {
            el()
                .key("tint")
                .absolute(0.0, 0.0)
                .w(width as f32)
                .h(height as f32)
                .fill(Color { a: alpha, ..dressing.tint_color })
        } else {
            // color-mix(in srgb, bg 78%, accent) to color-mix(bg 84%, secondary)
            let mix = |theme: Color, share: f32| Color {
                r: dressing.background.r * (1.0 - share) + theme.r * share,
                g: dressing.background.g * (1.0 - share) + theme.g * share,
                b: dressing.background.b * (1.0 - share) + theme.b * share,
                a: alpha,
            };
            el()
                .key("tint")
                .absolute(0.0, 0.0)
                .w(width as f32)
                .h(height as f32)
                .linear_gradient(145.0f32.to_radians(), [
                    (0.0, mix(dressing.accent, 0.22)),
                    (1.0, mix(dressing.secondary, 0.16)),
                ])
        };
        card = card.child(tint);
    }

    // Lights-out (upstream `.lattice-poster-lights-out`): black over the
    // complete poster, copy included, at 0.82 on every card but the playing
    // one. The 260ms fade is a transition upstream; the wall redraws every
    // frame here, so the alpha applies directly.
    if !dressing.lights_on && !is_current {
        card = card.child(
            el()
                .key("lights_out")
                .absolute(0.0, 0.0)
                .w(width as f32)
                .h(height as f32)
                .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.82 }),
        );
    }

    // The playing card's accent stroke (upstream `.is-current::before` —
    // 2px accent with the hairline and glow; the glow slots are the CSS
    // box-shadow the port approximates with the plain border).
    if is_current {
        card = card.border(2.0, dressing.accent);
    }
    // Keyboard focus ring (upstream `.is-focused` box-shadow ring: 4px ink
    // ring with hairlines — drawn as rune's ring).
    if focused && !is_current {
        card = card.border(4.0, if dressing.daylight {
            Color { r: 0.1, g: 0.09, b: 0.09, a: 1.0 }
        } else {
            Color { r: 0.97, g: 0.96, b: 0.93, a: 1.0 }
        });
    }

    if show_badge {
        card = card.child(
            el()
                .key("badge")
                .absolute(8.0, 6.0)
                .child(
                    text(badge)
                        .font(TextStyle::new(10.5, 600.0))
                        .color(Color { a: if is_current { 0.95 } else { 0.6 }, ..ink }),
                ),
        );
    }

    // The expanded current poster's lyric scene (upstream mounts
    // `LatticeLyrics` once the expansion settles, replacing the copy block):
    // the effect slot covers the `.lattice-lyrics` inset box — 128/24/110 of
    // the 808-unit expanded card, scaled with the poster.
    let expansion_settled = match s.lattice_reflow_from(&instance.instance_id) {
        None => true,
        Some((started, _)) => reflow_spring_progress(started.elapsed().as_secs_f64()) >= 1.0,
    };
    let lyrics_mounted = expanded && is_current && expansion_settled && s.lattice_lyrics_available();
    // Upstream `@media (max-width: 640px)`: the lyric box drops to
    // top 160 / bottom 164 and the metadata copy to top 112 / right 32.
    let narrow = s.lattice_viewport().0 <= 640.0;
    if lyrics_mounted {
        let inset_top = height * if narrow { 160.0 } else { 128.0 } / EXPANDED_SIZE;
        let inset_side = width * 24.0 / EXPANDED_SIZE;
        let inset_bottom = height * if narrow { 164.0 } else { 110.0 } / EXPANDED_SIZE;
        card = card.child(
            el()
                .key("lattice_lyrics")
                .absolute(inset_side as f32, inset_top as f32)
                .w((width - inset_side * 2.0).max(1.0) as f32)
                .h((height - inset_top - inset_bottom).max(1.0) as f32)
                .effect(5),
        );
    }

    // Title + artist (upstream `.lattice-poster-copy`): bottom-left while
    // the card is small; once the lyric scene is ready the SAME element
    // reclasses to `.lattice-lyric-metadata` — top 74 / right 100 of the
    // expanded card, 22px title over 13px artist.
    // Typography (upstream wall.css): the expanded title is display type —
    // clamp(48px, 6vw, 82px) in the poster's 808-unit reference frame,
    // line-height 0.95 — and the compact title clamp(22px, 2vw, 36px) in
    // pure viewport units with NO card reference frame (the camera's world
    // scaling applies to it as to everything inside the field). The artist
    // line is 13px at weight 650 / opacity 0.78 on every card but the grown
    // one's 17px; strong is bold throughout, letter-spacing -0.045em has no
    // rune equivalent (documented residual).
    let copy_scale = height / EXPANDED_SIZE;
    let vw = s.lattice_viewport().0 as f64;
    let expanded_title_units = (0.06 * vw).clamp(48.0, 82.0);
    let compact_title_units = (0.02 * vw).clamp(22.0, 36.0);
    let (title_px, artist_px, copy_gap) = if lyrics_mounted {
        (22.0, 13.0, 2.0)
    } else if expanded {
        (
            (expanded_title_units * copy_scale) as f32,
            (17.0 * copy_scale) as f32,
            (5.0 * copy_scale) as f32,
        )
    } else {
        (compact_title_units as f32, 13.0, 5.0)
    };
    let copy = rune::col()
        .key("copy_rows")
        .gap(copy_gap)
        .child(
            text(tile.title.clone())
                .font(TextStyle::new(title_px, 700.0))
                .color(ink),
        )
        .child(
            text(tile.artist.clone())
                .font(TextStyle::new(artist_px, 650.0))
                .color(Color { a: 0.78, ..ink }),
        );
    if lyrics_mounted {
        // Upstream the reclassed element keeps `.lattice-poster-copy` and adds
        // `.lattice-lyric-metadata`: the expanded insets' left 32 stays, the
        // metadata rule overrides top 74 / right 100 / bottom auto — so the copy
        // is LEFT-anchored at 32 and stretched to right 100 (top 112 / right 32
        // under the narrow media query), scaled out of the 808-unit frame.
        let meta_top = height * if narrow { 112.0 } else { 74.0 } / EXPANDED_SIZE;
        let meta_left = width * 32.0 / EXPANDED_SIZE;
        let meta_right = width * if narrow { 32.0 } else { 100.0 } / EXPANDED_SIZE;
        card = card.child(
            el()
                .key("copy")
                .absolute(meta_left as f32, meta_top as f32)
                .w((width - meta_left - meta_right).max(1.0) as f32)
                .child(copy),
        );
    } else if expanded {
        // Upstream `.is-expanded .lattice-poster-copy`: right 32 / bottom 152 /
        // left 32 of the 808-unit frame — the copy block's bottom edge rides
        // 152 units above the card bottom, clear of the transport chrome (a
        // grown collection's single button pulls it to bottom 100 — N/A here,
        // the explore wall is unported). rune anchors top-left, so the bottom
        // anchor uses the two-line title estimate.
        let pad = 32.0 * copy_scale;
        let bottom = 152.0 * copy_scale;
        let est_block = (title_px as f64 * 0.95 * 2.0) + copy_gap as f64 + artist_px as f64;
        card = card.child(
            el()
                .key("copy")
                .absolute(pad as f32, (height - bottom - est_block).max(4.0) as f32)
                .w((width - pad * 2.0).max(1.0) as f32)
                .child(copy),
        );
    } else {
        // Compact copy: right/bottom/left 17 world units (wall.css
        // `.lattice-poster-copy`), bottom-anchored by a two-line estimate at
        // the 0.96 line-height — rune anchors top-left and does not measure.
        let est_block = (title_px as f64 * 0.96 * 2.0) + copy_gap as f64 + artist_px as f64;
        card = card.child(
            el()
                .key("copy")
                .absolute(17.0, (height - 17.0 - est_block).max(4.0) as f32)
                .w((width - 34.0).max(1.0) as f32)
                .child(copy),
        );
    }

    let queue_index = tile.queue_index;
    let is_now = tile.section == Section::Now;
    // The expanded chrome (upstream LatticePlaybackControls + the
    // `.lattice-poster-controls` shell): right 24 / bottom 28 / left 32,
    // revealed 140ms after the expansion starts over 240ms rising 12px.
    // `revealed` upstream is hover/touch/keyboard driven; the transport
    // row itself is always mounted — what `revealed` gates is the detail
    // slots and the time readout.
    if expanded {
        let since = s.lattice_expansion_since().map(|at| at.elapsed().as_secs_f64()).unwrap_or(f64::MAX);
        let reveal_t = if s.lattice_reduced_motion() {
            1.0
        } else {
            ((since - CONTROLS_REVEAL_DELAY) / CONTROLS_REVEAL_DURATION).clamp(0.0, 1.0)
        };
        let revealed = hovered || focused;
        let rise = (1.0 - reveal_t) * CONTROLS_REVEAL_RISE;
        let (playing, position, duration) = s.lattice_transport();
        // Only the playing poster's controls are live (upstream
        // canControlCurrent): others show the static duration and a
        // disabled seek, and their play button starts the tile.
        let can_control = is_current;
        // Non-current tiles show their own static duration (upstream:
        // Math.max(0, tile.song.durationMs / 1000)); the seek stays inert.
        let shown_duration = if can_control { duration } else { s.lattice_tile_duration(queue_index) };
        let shown_position = if can_control { position } else { 0.0 };

        let chrome_width = (width as f32 - 32.0 - 24.0).max(120.0).min(480.0);
        let chrome_y = height as f32 - 28.0 - 44.0 - 10.0 - 14.0 + rise as f32;

        // Transport row: 44px play/pause, time readout at the trailing end,
        // the open-player arrow after it (upstream order: play, details,
        // time, arrow — the extra-controls slot is its own slice).
        let play_label = if can_control && playing { "\u{23f8}" } else { "\u{25b6}" };
        let play_button = el()
            .key("chrome_play")
            .w(44.0)
            .h(44.0)
            .child(
                text(play_label)
                    .font(TextStyle::new(18.0, 400.0))
                    .color(ink),
            )
            .on_press(move |state: &mut S, tx: &mut rune::Tx| {
                if can_control {
                    state.lattice_toggle_playback(tx);
                } else {
                    state.lattice_play_tile(queue_index, tx);
                }
            });
        let minutes = (shown_position / 60.0).floor();
        let seconds = (shown_position % 60.0).floor();
        let total_minutes = (shown_duration / 60.0).floor();
        let total_seconds = (shown_duration % 60.0).floor();
        let time_text = format!("{}:{:02} / {}:{:02}", minutes, seconds, total_minutes, total_seconds);
        let time_readout = el()
            .key("chrome_time")
            .child(
                text(time_text)
                    .font(TextStyle::new(12.0, 400.0))
                    .color(Color { a: if revealed { 0.6 } else { 0.0 }, ..ink }),
            );
        let open_player = el()
            .key("chrome_open_player")
            .w(44.0)
            .h(44.0)
            .child(
                text("\u{2197}")
                    .font(TextStyle::new(18.0, 400.0))
                    .color(Color { a: 0.65, ..ink }),
            )
            .on_press(move |state: &mut S, tx: &mut rune::Tx| {
                state.lattice_open_player(tx);
            });
        // LatticeExtraControls: [prev, primary, secondary, next] inline after
        // play — 44px buttons, 20px glyphs, rest opacity 0.65, active 1.0,
        // disabled 0.25 (LatticeChrome.css), the whole row faded by the
        // details wipe. Interaction is inert unless revealed, and every
        // action requires the live card (upstream disabled = !canControlCurrent).
        let wipe = s.lattice_details_wipe() as f32;
        let slot_ctx = s.lattice_slot_context();
        let primary_action = s.lattice_slot_primary();
        let secondary_action = s.lattice_slot_secondary();
        let loop_mode = slot_ctx.loop_mode;
        let mut details_row = row().key("chrome_details").gap(8.0);
        for action in [
            crate::slots::SlotAction::Prev,
            primary_action,
            secondary_action,
            crate::slots::SlotAction::Next,
        ] {
            let resolved = crate::slots::resolve_slot(action, &slot_ctx);
            let disabled = !can_control || resolved.disabled || !revealed;
            let rest = if !can_control || resolved.disabled {
                0.25
            } else if resolved.active {
                1.0
            } else {
                0.65
            };
            let alpha = rest * wipe;
            details_row = details_row.child(
                el()
                    .key(format!("chrome_slot_{}", action.id()))
                    .w(44.0)
                    .h(44.0)
                    .child(
                        text(crate::slots::glyph_of(action, loop_mode))
                            .font(TextStyle::new(17.0, 400.0))
                            .color(Color { a: alpha, ..ink }),
                    )
                    .on_press(move |state: &mut S, tx: &mut rune::Tx| {
                        if disabled {
                            return;
                        }
                        state.lattice_slot_activate(action, tx);
                    }),
            );
        }
        let transport = row()
            .key("chrome_transport")
            .gap(8.0)
            .child(play_button)
            .child(details_row)
            .child(time_readout)
            .child(open_player);

        // The seek bar (upstream `.lattice-progress` over ProgressBar): a
        // 2px line, hit area 36px, ink at 20% for the track. Press/drag
        // seeks the fraction — only live on the playing card.
        let fraction = if shown_duration > 0.0 { (shown_position / shown_duration).clamp(0.0, 1.0) } else { 0.0 };
        let bar_width = chrome_width - 12.0;
        let seek_bar = el()
            .key("chrome_seek_hit")
            .w(bar_width)
            .h(36.0)
            .child(
                el()
                    .key("chrome_seek_track")
                    .absolute(0.0, 17.0)
                    .w(bar_width)
                    .h(2.0)
                    .fill(Color { a: 0.2, ..ink }),
            )
            .child(
                el()
                    .key("chrome_seek_fill")
                    .absolute(0.0, 17.0)
                    .w((bar_width * fraction as f32).max(0.0))
                    .h(2.0)
                    .fill(ink),
            )
            .on_drag(move |state: &mut S, drag: &mut rune::Drag, tx: &mut rune::Tx| {
                // ProgressBar semantics: press and drag both seek — the
                // fraction is the pointer's x over the track width, live
                // only on the playing card (upstream disabled otherwise).
                if !can_control {
                    return;
                }
                let fraction = (drag.x / drag.w.max(1.0)).clamp(0.0, 1.0) as f64;
                let (_, _, duration) = state.lattice_transport();
                if duration > 0.0 {
                    state.lattice_seek(fraction * duration, tx);
                }
            });

        card = card.child(
            el()
                .key("chrome")
                .absolute(32.0, chrome_y.max(0.0))
                .w(chrome_width)
                .opacity(reveal_t as f32)
                .child(
                    col()
                        .key("chrome_col")
                        .gap(10.0)
                        .child(transport)
                        .child(seek_bar),
                ),
        );
    }

    // LatticeQuickActions: the scratchpad collect button top-right, only on
    // posters wide enough to hold it (world width 120 upstream) and only
    // disclosed by hover/expansion. The playlist star is N/A — the playlist
    // domain is not part of the local-files port. 30x30, shade black at 62%,
    // top-right inset 14px (22 expanded), pen glyph centred.
    if rect.width >= 120.0 && (hovered || expanded) {
        // Inside the card everything scales with it: the inset and the 30px
        // button are world-space measures upstream, so they follow the
        // screen/world ratio of this frame's rect.
        let card_scale = if rect.width > 0.0 { width / rect.width } else { 1.0 };
        let inset = (if expanded { 22.0 } else { 14.0 }) * card_scale;
        let button = 30.0 * card_scale;
        let collect_queue = tile.queue_index;
        card = card.child(
            el()
                .key("quick_collect")
                .absolute((width - inset - button) as f32, inset as f32)
                .w(button as f32)
                .h(button as f32)
                .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.62 })
                .child(
                    text("\u{270e}")
                        .font(TextStyle::new((15.0 * card_scale) as f32, 400.0))
                        .color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.92 }),
                )
                .on_press(move |state: &mut S, _tx: &mut rune::Tx| {
                    state.lattice_collect(collect_queue);
                }),
        );
    }

    let instance_id = instance.instance_id.clone();
    let focus_id = instance.instance_id.clone();
    let hover_id = instance.instance_id.clone();
    let double_id = instance.instance_id.clone();
    card
        .on_hover_change(move |state: &mut S, inside: bool, _tx: &mut rune::Tx| {
            // useLatticeChromeDisclosure: pointer enter/leave is the mouse's
            // disclosure leg — tracked per poster, one at a time.
            if inside {
                state.lattice_set_hovered(Some(hover_id.clone()));
            } else if state.lattice_hovered().as_deref() == Some(hover_id.as_str()) {
                state.lattice_set_hovered(None);
            }
        })
        .on_press(move |state: &mut S, tx: &mut rune::Tx| {
            if expanded {
                // Upstream: a mouse click on the grown poster's body does
                // nothing — the chrome discloses on hover (touch taps are the
                // toggle, and the pointer type is not distinguishable in
                // rune's press). Enter/Space carry the keyboard semantics.
                let _ = (is_now, queue_index, tx);
            } else {
                state.lattice_set_focused(Some(focus_id.clone()));
                state.lattice_set_active(Some(instance_id.clone()));
                // The expansion pans the card to the middle of the window
                // (upstream expandPoster → panTo of the grown rect).
                state.lattice_expand(queue_index, tx);
            }
        })
        .on_double_press(move |state: &mut S, tx: &mut rune::Tx| {
            // #834: the double click does what Enter pressed twice does —
            // except on the playing song, which it resumes when paused and
            // never pauses.
            let _ = double_id;
            if is_now {
                let (playing, _, _) = state.lattice_transport();
                if !playing {
                    state.lattice_toggle_playback(tx);
                }
            } else {
                state.lattice_play_tile(queue_index, tx);
            }
        })
}

/// The lattice wall screen: poster field with camera, culling, entrance
/// wave, expansion reflow, and the chrome (back disc + focus disc).
/// Structure follows PosterWall.tsx; the explore-wall pieces (sections,
/// headings, finder) are N/A — online services.
pub fn lattice_screen<S: LatticeScreen + 'static>(key: &'static str, s: &S) -> El {
    let viewport = s.lattice_viewport();
    let tiles = s.lattice_tiles();
    let total = tiles.len();
    let camera = s.lattice_camera();
    // Apply a running pan: linear interpolation over 0.42s with the
    // cubic-bezier(0.22,1,0.36,1) ease, or the target when reduced motion
    // (upstream framer `animate` onUpdate chain).
    let camera = match s.lattice_pan() {
        Some((start, from, to)) => {
            let elapsed = start.elapsed().as_secs_f64();
            let progress = (elapsed / 0.42).min(1.0);
            let eased = if s.lattice_reduced_motion() { 1.0 } else { pan_ease(progress) };
            if progress >= 1.0 {
                to
            } else {
                LatticeCamera {
                    x: from.x + (to.x - from.x) * eased,
                    y: from.y + (to.y - from.y) * eased,
                    scale: from.scale,
                }
            }
        }
        None => camera,
    };
    let bounds = world_bounds(camera, viewport);
    let geometry = lattice_wall::get_lattice_geometry(total.max(1), LATTICE_METRICS);
    let active_id = s.lattice_active();
    let focused_id = s.lattice_focused();

    // Culled instances (layoutLattice over the widened viewport).
    let instances = lattice_wall::layout_lattice(geometry, total, bounds, OVERSCAN, LATTICE_METRICS);

    // The expansion reflow: only the block holding the open card re-gears.
    let active_instance = active_id
        .as_deref()
        .and_then(|id| instances.iter().find(|instance| &instance.instance_id == id).cloned()
            .or_else(|| {
                // The grown card may have been culled: rebuild it by id —
                // instanceId is `cellSlot:repeatX:repeatY`.
                let parts: Vec<&str> = id.split(':').collect();
                if parts.len() != 3 {
                    return None;
                }
                let cell_slot: usize = parts[0].parse().ok()?;
                let repeat_x: i32 = parts[1].parse().ok()?;
                let repeat_y: i32 = parts[2].parse().ok()?;
                let block_in_cell = cell_slot / lattice_wall::SLOTS_PER_BLOCK;
                let slot_index = cell_slot % lattice_wall::SLOTS_PER_BLOCK;
                let local_column = (block_in_cell as i32) % geometry.blocks_per_row;
                let local_row = (block_in_cell as i32) / geometry.blocks_per_row;
                lattice_wall::locate_instance_at(
                    geometry,
                    total,
                    repeat_x * geometry.blocks_per_row + local_column,
                    repeat_y * geometry.block_rows + local_row,
                    slot_index,
                    LATTICE_METRICS,
                )
            }));
    let grown: std::collections::HashMap<String, Rect> = match &active_instance {
        Some(active) => lattice_wall::layout_expanded_block(geometry, total, active, LATTICE_METRICS).into_iter().collect(),
        None => std::collections::HashMap::new(),
    };

    // Entrance wave clock. Upstream suppresses the entrance wave whenever
    // the wall mounts as the arriving side of a handoff (the flip or the
    // whole-layer fade replaces it) — suppressEntrance in useLatticeWallHandoff.
    let handoff = s.lattice_wall_handoff();
    let handoff_suppresses_entrance = handoff
        .map(|h| h.role == crate::wall_handoff::WallHandoffRole::In)
        .unwrap_or(false);
    let wave_elapsed = s.lattice_opened_at().map(|opened| opened.elapsed().as_secs_f64()).unwrap_or(f64::MAX);
    let entrance_done = wave_elapsed * 1000.0 >= ENTRANCE_WINDOW_MS as f64
        || s.lattice_reduced_motion()
        || handoff_suppresses_entrance;
    // The flip wave's clock shares the store's epoch-ms timebase.
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0);
    let pitch_px = lattice_wall::get_pitch(LATTICE_METRICS) * camera.scale;

    let mut posters = Vec::new();
    for instance in &instances {
        let Some(tile) = tiles.get(instance.queue_index) else { continue };
        let expanded = active_id.as_deref() == Some(instance.instance_id.as_str());
        let rect = grown.get(&instance.instance_id).copied().unwrap_or(Rect {
            x: instance.x,
            y: instance.y,
            width: instance.width,
            height: instance.height,
        });
        let focused = focused_id.as_deref() == Some(instance.instance_id.as_str());
        // Entrance wave progress for this tile: delay by distance from the
        // viewport's top-left, then a 0.42s-ish spring (approximated as a
        // linear progress over the remaining window — the spring solver is
        // the documented follow-up with the framer runtime).
        let entrance = if entrance_done {
            None
        } else {
            let delay = entrance_delay(rect.x, rect.y, bounds);
            let progress = (wave_elapsed - delay).max(0.0) / 0.42;
            Some(progress.min(1.0))
        };
        // The flip wave: the tile's screen-space rect decides its schedule
        // (upstream measures client rects; this surface is fullscreen, so
        // client coordinates are window coordinates).
        let flip = handoff.as_ref().map(|h| {
            let screen_rect = crate::wall_handoff::WallHandoffRect {
                x: rect.x * camera.scale + camera.x,
                y: rect.y * camera.scale + camera.y,
                width: rect.width * camera.scale,
                height: rect.height * camera.scale,
            };
            crate::wall_handoff::poster_flip_in_wave(h, &screen_rect, pitch_px, viewport, now_ms)
        });
        posters.push(poster::<S>(
            instance,
            tile,
            rect,
            camera,
            expanded,
            focused,
            entrance,
            s.lattice_badge_current_only(),
            s.lattice_cover(&tile.id),
            flip,
            s,
        ));
    }

    // Upstream `showsCapsule` (AppOverlays.tsx): the floating player capsule
    // hides on the lattice view while the playing song's poster is visible on
    // the wall (`isCurrentSongPosterVisible`, tracked there from the poster's
    // client rect against the viewport). Here the same answer falls out of the
    // culling pass: the now-tile's rect (its grown rect while expanded)
    // intersecting the viewport's world bounds. Culled-out tiles fail the
    // intersection by construction; the overscan-widened instance list makes
    // the test exact rather than the cull's approximation.
    let current_poster_visible = instances.iter().any(|instance| {
        let Some(tile) = tiles.get(instance.queue_index) else { return false };
        if tile.section != Section::Now {
            return false;
        }
        let rect = grown.get(&instance.instance_id).copied().unwrap_or(Rect {
            x: instance.x,
            y: instance.y,
            width: instance.width,
            height: instance.height,
        });
        rect.x < bounds.right
            && rect.x + rect.width > bounds.left
            && rect.y < bounds.bottom
            && rect.y + rect.height > bounds.top
    });
    s.lattice_report_current_poster_visible(current_poster_visible);

    // The wall field: drag pans the camera, wheel goes through the
    // classifier/smoothing chain (wheel_smoothing in wall_motion).
    let wall = el()
        .key("lattice_field")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .clip_x()
        .clip_y()
        .on_drag(|s: &mut S, drag: &mut rune::Drag, _tx| {
            s.lattice_drag(drag.phase, drag.dx, drag.dy);
        })
        .on_wheel_handler(rune::WheelHandler::new(|s: &mut S, event, _tx| {
            s.lattice_wheel(event.dx, event.dy, event.precise);
            true
        }))
        .children(posters);

    // Chrome: back disc top-left, focus-playing disc bottom-right. The full
    // chrome row (transport, quick actions) is the follow-up slice.
    let ink = Color { r: 0.92, g: 0.92, b: 0.94, a: 1.0 };
    let accent = Color { r: 0.45, g: 0.65, b: 1.0, a: 1.0 };
    // WallBackButton is blur(8px) upstream — same chaining rationale as below.
    let back = crate::collection::disc::<S>("lattice_back", "‹", ink, accent, false, |s, tx| s.lattice_back(tx))
        .backdrop_blur(8.0)
        .absolute(24.0, 22.0);
    // GridLocateButton is backdrop-blur-md upstream — blur(12px), the CSS
    // parameter being the gaussian sigma. Chained on the plain disc rather
    // than the disc_with_blur helper so this file compiles independent of
    // the sweep stream's uncommitted collection.rs helper.
    let focus = crate::collection::disc::<S>("lattice_focus", "⌖", ink, accent, false, |s, tx| {
        // Locate the playing song: grow its tile and take the camera to it
        // (upstream LatticeFocusButton → useLatticePlaybackFocus focusTile).
        s.lattice_locate_playing(tx);
    })
    .backdrop_blur(12.0)
    .absolute((viewport.0 - 66.0).max(0.0) as f32, (viewport.1 - 66.0).max(0.0) as f32);

    // The wall's ground (upstream `.lattice-root` background): the theme bg
    // with the accent/secondary radial glows at 14%/12% and 86%/82%.
    let dressing = s.lattice_dressing();
    let glow = |theme: Color, share: f32| Color {
        r: theme.r * share,
        g: theme.g * share,
        b: theme.b * share,
        a: share,
    };
    let ground = el()
        .key("lattice_ground")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(dressing.background)
        .child(
            el()
                .key("glow_accent")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radial_gradient([0.14, 0.12], viewport.0.max(viewport.1) as f32 * 0.35, [
                    (0.0, glow(dressing.accent, 0.16)),
                    (1.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }),
                ]),
        )
        .child(
            el()
                .key("glow_secondary")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radial_gradient([0.86, 0.82], viewport.0.max(viewport.1) as f32 * 0.38, [
                    (0.0, glow(dressing.secondary, 0.20)),
                    (1.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }),
                ]),
        );

    // The vignette (upstream `.has-vignette::before`): radial ellipse,
    // transparent to 78%, black 0.52 at the edge — 0.16 in daylight.
    let vignette_layer = if dressing.vignette {
        let edge = if dressing.daylight { 0.16 } else { 0.52 };
        el()
            .key("lattice_vignette")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .radial_gradient([0.5, 0.5], [viewport.0 as f32 * 0.62, viewport.1 as f32 * 0.62], [
                (0.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }),
                (0.78, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }),
                (1.0, Color { r: 0.0, g: 0.0, b: 0.0, a: edge }),
            ])
    } else {
        el().key("lattice_vignette_off")
    };

    el()
        .key(key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(ground)
        .child(wall)
        .child(vignette_layer)
        .child(back)
        .child(focus)
}
