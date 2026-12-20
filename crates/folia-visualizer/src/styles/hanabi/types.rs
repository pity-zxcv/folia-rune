// Original hanabi/types.ts: the shared contracts of the fireworks pack — profile (shot style)
// shapes, the text engine and MG parts interfaces, tuning. Three bodies of code meet only
// through these types: text/ (text + blocks + per-glyph animation), mg/ (fireworks, ornament
// parts, ambient particles, launch trails), scene.rs (assembles them per shot; the whole unit
// rises continuously).

// ─── Colour ────────────────────────────────────────────────────────────

/// The palette one shot uses. Resolved by color.rs from theme/tuning and the profile's
/// palette role. Channels are float rgb 0..1 in the Rust port (pixi's 0xRRGGBB upstream).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Text colour on the blocks.
    pub ink: [f32; 3],
    /// Contrast colour: outlines, text without blocks, paper white.
    pub paper: [f32; 3],
    /// Block colours behind text (cycled in order; 2–3).
    pub blocks: [[f32; 3]; 3],
    /// Fireworks and sparks (3–5; cycled).
    pub sparks: [[f32; 3]; 5],
    /// The MG ornaments' main colour.
    pub accent: [f32; 3],
    /// Halo / glow.
    pub glow: [f32; 3],
}

// ─── Text ──────────────────────────────────────────────────────────────

/// How a line sits inside the text region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextLayout {
    Center,
    Left,
    Right,
    Stagger,
    Diagonal,
    Scatter,
    Vertical,
    VerticalSplit,
    Arc,
}

/// The block behind glyphs. Blocks belong to the text engine, entering and exiting with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockStyle {
    None,
    Tile,
    Band,
    Slant,
    Double,
    Pill,
    Split,
    Ticket,
    Marker,
    Outline,
    Circle,
    Stair,
}

/// Per-glyph entrance animation (staggered one after another).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnterFx {
    Pop,
    Drop,
    Rise,
    Spin,
    Wipe,
    Type,
    Scramble,
    Stretch,
    Elastic,
    Split,
    Spiral,
    Flip,
    Glitch,
    Stamp,
    Wave,
    Zoom,
    Burst,
}

/// Emphasis while a glyph is sung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SingFx {
    None,
    Bounce,
    Flash,
    Swell,
    Shake,
    Jump,
    Glow,
    Underline,
    Color,
}

/// Exit animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExitFx {
    Ascend,
    Scatter,
    Shrink,
    Slide,
    Dissolve,
    Fall,
    Blink,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSpec {
    pub layout: TextLayout,
    /// Main font size as a fraction of the frame's short side (0.06–0.2).
    pub hero_size: f64,
    /// Size variation between words (0 = uniform, 1 = emphasis words up to 1.8×).
    pub emphasis: f64,
    /// Tilt of the whole text group, in radians.
    pub tilt: f64,
    pub block: BlockStyle,
    pub enter: EnterFx,
    pub sing: SingFx,
    pub exit: ExitFx,
    /// Per-glyph entrance stagger, in seconds.
    pub stagger: f64,
    /// Paper-coloured text outline.
    pub outline: bool,
    /// Offset solid shadow behind glyphs (the hard shadow of Japanese PVs).
    pub hard_shadow: bool,
}

/// One glyph's position and state at a moment (text-view local coordinates); MG ornaments
/// follow these anchors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphAnchor {
    pub x: f64,
    pub y: f64,
    /// Font size at that moment in pixels, including scale.
    pub size: f64,
    pub sung_at: f64,
    pub sung_end: f64,
    /// When this glyph finished entering.
    pub landed_at: f64,
    /// 0..1 current visibility.
    pub alpha: f64,
    pub blank: bool,
}

// ─── MG parts ──────────────────────────────────────────────────────────

/// Firework kinds (the Japanese classification).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BurstKind {
    Kiku,
    Botan,
    Yanagi,
    Kamuro,
    Senrin,
    Ring,
    Heart,
    Star,
    Palm,
    Crossette,
    Strobe,
    Hachi,
    WillowRing,
    Mine,
}

impl BurstKind {
    /// The original TypeScript union member, used in seed strings.
    pub fn as_str(self) -> &'static str {
        match self {
            BurstKind::Kiku => "kiku",
            BurstKind::Botan => "botan",
            BurstKind::Yanagi => "yanagi",
            BurstKind::Kamuro => "kamuro",
            BurstKind::Senrin => "senrin",
            BurstKind::Ring => "ring",
            BurstKind::Heart => "heart",
            BurstKind::Star => "star",
            BurstKind::Palm => "palm",
            BurstKind::Crossette => "crossette",
            BurstKind::Strobe => "strobe",
            BurstKind::Hachi => "hachi",
            BurstKind::WillowRing => "willow-ring",
            BurstKind::Mine => "mine",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BurstSpec {
    pub kind: BurstKind,
    /// Particle count for the whole effect (tuning.sparkAmount multiplies again).
    pub count: u32,
    /// Radius as a fraction of the frame's short side.
    pub radius: f64,
    /// Seconds from bloom to fully extinguished.
    pub duration: f64,
    /// Indices into the palette sparks (cycled). Variable length in the original data, 2–4.
    pub colors: Vec<u32>,
    /// 0..1 trail length.
    pub trail: f64,
    /// 0..1 twinkle intensity.
    pub twinkle: f64,
}

/// Allocate the identity token for one burst-event object. The TypeScript layer keys plans by
/// object identity; Rust values are cloned into per-frame active lists, so the token travels
/// with clones while independently constructed events — even byte-identical ones — stay distinct.
pub fn next_burst_instance() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Debug, Clone, PartialEq)]
pub struct BurstEvent {
    pub x: f64,
    pub y: f64,
    pub at: f64,
    pub spec: BurstSpec,
    /// The original string seed, consumed verbatim by the shared FNV-1a/mulberry32 helper.
    pub seed: String,
    /// Instance-identity token used by the fireworks plan cache (see next_burst_instance).
    pub instance: u64,
    /// Radius multiplier.
    pub scale: f64,
    /// Ellipse squash for ring kinds (1 = circle) and rotation.
    pub squash: f64,
    pub rotation: f64,
}

/// A launch trail: sways upward from from→to, arriving at at+duration.
#[derive(Debug, Clone, PartialEq)]
pub struct LaunchEvent {
    pub from_x: f64,
    pub from_y: f64,
    pub to_x: f64,
    pub to_y: f64,
    pub at: f64,
    pub duration: f64,
    /// 0xRRGGBB, consistent with the palette pipeline.
    pub color: u32,
    /// The original string seed, hashed only where the original hashes it.
    pub seed: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrnamentKind {
    Ring,
    Spokes,
    Sparkle,
    Orbit,
    Chevrons,
    Brackets,
    Cross,
    Zigzag,
    Wave,
    Halftone,
    Confetti,
    Shards,
    DashCircle,
    Squares,
    Streaks,
    Petals,
    Stamp,
    Rays,
    Underline,
    DotsLine,
    Glints,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrnamentPlacement {
    Glyphs,
    Around,
    Behind,
    Corners,
    LineStart,
    LineEnd,
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrnamentSpec {
    pub kind: OrnamentKind,
    pub placement: OrnamentPlacement,
    /// 0..1 quantity / density.
    pub density: f64,
    /// Size multiplier.
    pub scale: f64,
    /// Which palette colour group to use.
    pub color: OrnamentColor,
    /// Delay relative to the text entrance, in seconds (may be negative).
    pub delay: f64,
    /// In front of or behind the text.
    pub layer: OrnamentLayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrnamentColor {
    Spark,
    Accent,
    Block,
    Paper,
    Glow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrnamentLayer {
    Back,
    Front,
}

// ─── Profiles (shot styles) ────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteRole {
    Night,
    Festival,
    Pastel,
    Mono,
    Gold,
    Neon,
    Sakura,
    Ocean,
    Kawaii,
}

/// The profile mood: quiet / neutral / loud — the compiler picks by paragraph kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mood {
    Quiet,
    Neutral,
    Loud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BurstAt {
    Behind,
    Above,
    Sides,
    Sky,
}

/// Ornament list length is data-dependent; profiles are built per program compile, so plain
/// Vecs are fine — this is compile-time data, not per-frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub kind: &'static str,
    /// Chinese display name from the original interface.
    pub label: &'static str,
    pub family: &'static str,
    pub mood: Mood,
    pub text: TextSpec,
    /// The text region as frame fractions: centre plus width/height.
    pub region: Region,
    /// The main burst opening as the text enters; None = none.
    pub burst: Option<BurstSpec>,
    pub burst_at: BurstAt,
    /// Small bursts on each sung glyph.
    pub sung_burst: Option<BurstSpec>,
    pub ornaments: Vec<OrnamentSpec>,
    /// Launch trail rising from the frame bottom before the shot starts.
    pub launch: bool,
    pub palette: PaletteRole,
    pub camera: CameraSpec,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraSpec {
    /// World rise across the shot boundary as a fraction of frame height, 0.2–0.9.
    pub rise: f64,
    /// Push-in across the shot (1 + push).
    pub push: f64,
    /// Roll sway inside the shot, in radians.
    pub roll: f64,
    /// Camera punch as the text enters, 0..1.
    pub punch: f64,
}
