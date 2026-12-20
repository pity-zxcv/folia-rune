// Original sonnet/types.ts: renderer-independent contracts for the deterministic Sonnet PV program.
use folia_core::Line;
use folia_lyrics::IndexedGrapheme;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParagraphKind {
    Breath,
    Verse,
    Lift,
    Chorus,
    Break,
    Outro,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParagraphBoundary {
    SongStart,
    TimeGap,
    Metadata,
    DurationCap,
    LineCap,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShotKind {
    EditorialColumn,
    TypeImpact,
    FragmentCollage,
    TrackingRibbon,
    MaskReveal,
    PosterBlocks,
    QuietTableau,
}
pub const SHOT_KINDS: [ShotKind; 7] = [
    ShotKind::EditorialColumn,
    ShotKind::TypeImpact,
    ShotKind::FragmentCollage,
    ShotKind::TrackingRibbon,
    ShotKind::MaskReveal,
    ShotKind::PosterBlocks,
    ShotKind::QuietTableau,
];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    FastBlur,
    MonoGlitch,
    CameraPull,
}
pub const TRANSITION_KINDS: [TransitionKind; 3] =
    [TransitionKind::FastBlur, TransitionKind::MonoGlitch, TransitionKind::CameraPull];
#[derive(Debug, Clone)]
pub struct SemanticSegment {
    pub text: String,
    pub start_offset: usize,
    pub end_offset: usize,
    pub start_time: f64,
    pub end_time: f64,
    pub word_indices: Vec<usize>,
    pub graphemes: Vec<IndexedGrapheme>,
    pub is_word_like: bool,
}
#[derive(Debug, Clone)]
pub struct CompiledLine {
    pub source_index: usize,
    pub line: Line,
    pub render_end_time: f64,
    pub segments: Vec<SemanticSegment>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueKind {
    Enter,
    Hold,
    Exit,
    Accent,
}
#[derive(Debug, Clone, Copy)]
pub struct AnimationCue {
    pub at: f64,
    pub duration: f64,
    pub kind: CueKind,
    pub segment_start: usize,
    pub segment_end: usize,
}
#[derive(Debug, Clone, Copy)]
pub struct ShotCamera {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
    pub rotation: f64,
}
#[derive(Debug, Clone)]
pub struct Shot {
    pub id: String,
    pub kind: ShotKind,
    pub start_time: f64,
    pub end_time: f64,
    pub line_indices: Vec<usize>,
    pub cues: Vec<AnimationCue>,
    pub camera: ShotCamera,
}
#[derive(Debug, Clone, Copy)]
pub struct Transition {
    pub kind: TransitionKind,
    pub start_time: f64,
    pub end_time: f64,
}
#[derive(Debug, Clone)]
pub struct Paragraph {
    pub id: String,
    pub kind: ParagraphKind,
    pub boundary: ParagraphBoundary,
    pub start_time: f64,
    pub end_time: f64,
    pub lines: Vec<CompiledLine>,
    pub shots: Vec<Shot>,
    pub transition_out: Option<Transition>,
}
#[derive(Debug, Clone)]
pub struct Program {
    pub version: u32,
    pub seed: String,
    pub paragraph_gap_threshold: f64,
    pub paragraphs: Vec<Paragraph>,
}
