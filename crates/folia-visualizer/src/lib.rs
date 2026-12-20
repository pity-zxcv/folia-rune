// Lyric animation styles drawn through the host-independent visualizer core. A frame is playback time plus the current audio frame.

mod anim;
mod background;
pub mod beat_clock;
pub mod cinema;
pub mod clock;
pub mod color_math;
mod common;
pub mod driver;

pub use folia_visualizer_core as vcore;
mod cover_color;
pub mod custom_packs;
pub mod folium_metadata;
#[cfg(any(feature = "style-hanabi", feature = "style-lumiere"))]
mod gpu_bloom;
mod hits;
mod image_background;
mod latent;
#[cfg(feature = "style-machi")]
mod math3d;
pub mod monet_background;
pub mod nomand;
mod preview;
mod quick;
mod registry;
pub mod seed_hash;
mod sora;
pub mod styles;
#[cfg(any(feature = "style-fume", feature = "style-pendolo"))]
mod text_typeset;
mod theme_icons;
mod tuning;

pub use anim::{Ease, keyframes, spring, tween};
pub use background::Background;
pub use common::{Ground, common_cover_image, drift, follow_spring};
pub use cover_color::{
    PALETTE_CAP, PaletteStore, SAMPLE_SIDE, accept_art, cover_colors, cover_palette, resample_cover,
};
pub use latent::{
    ColorMode as LatentColors, Driven as LatentDriven, LayerMode as LatentLayers, Motion as LatentMotion,
    ShaderColors, Tuning as LatentTuning, Uniforms as LatentUniforms, mesh_spots, resolve_colors, shader_budget,
};
#[cfg(feature = "dev")]
pub use latent::{budget_texture_size, live_targets};
pub use preview::{
    Frozen, POSTER_TIME, PREVIEW_LOOP, Pictures, Playing, RESERVED_LOOP, STAGE_HEIGHT, STAGE_WIDTH, preview_lyrics,
    preview_reserved,
};
pub use quick::{QuickControl, QuickKind, apply_quick, quick_controls};
pub use registry::Style;
pub use sora::Tuning as SoraTuning;
#[cfg(feature = "dev")]
pub use sora::live_targets as sora_targets;
pub use tuning::{Group, Item, Manifest, NumberFormat, Values};

#[cfg(feature = "style-monet")]
use std::cell::Cell;
#[cfg(any(
    feature = "style-cadenza",
    feature = "style-cappella",
    feature = "style-claddagh",
    feature = "style-classic",
    feature = "style-fume",
    feature = "style-lumiere",
    feature = "style-monet",
    feature = "style-partita",
    feature = "style-tilt"
))]
use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::Arc as Rc;

use folia_core::{AudioFrame, Line, Lyrics, Rgb, Theme};
use folia_visualizer_core::core::{self as cc, Color, Font, Point, Rectangle, Size, Vector, mouse};
use folia_visualizer_core::{Frame, Geometry, Text, canvas};
use folia_visualizer_core::core::image::Handle;

/// The portrait's horizontal offset after a drag on the hanger, `-150..=0` pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortraitOffset(pub f32);

/// What an interactive lyric surface asks of the shell: Monet's portrait moved, or a lyric line was clicked to play from there.
pub use hits::{lyric_hit_at, push_wallpaper_wheel};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LyricEvent {
    Portrait(PortraitOffset),
    /// Seek to this lyric-clock position in seconds; the shell converts it to media time.
    Seek(f64),
}

impl From<PortraitOffset> for LyricEvent {
    fn from(offset: PortraitOffset) -> Self {
        LyricEvent::Portrait(offset)
    }
}

pub(crate) const BOLD: Font = Font { weight: cc::font::Weight::Bold, ..Font::DEFAULT };

/// Font overrides and alternate text shared by every lyric renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    pub family: Option<cc::font::Family>,
    pub weight: Option<cc::font::Weight>,
    pub subtitle: Option<Font>,
    pub subtitle_weight: Option<cc::font::Weight>,
    pub subtitle_scale: f32,
    pub subtitle_mode: folia_core::SubtitleContentMode,
    pub hide_subtitle: bool,
}
impl Default for Typography {
    fn default() -> Self {
        Self {
            family: None,
            weight: None,
            subtitle: None,
            subtitle_weight: None,
            subtitle_scale: 1.0,
            subtitle_mode: folia_core::SubtitleContentMode::Translation,
            hide_subtitle: false,
        }
    }
}
impl Typography {
    pub fn font(self, default: Font) -> Font {
        Font { family: self.family.unwrap_or(default.family), weight: self.weight.unwrap_or(default.weight), ..default }
    }

    pub fn subtitle_font(self, default: Font) -> Font {
        let font = self.subtitle.unwrap_or_else(|| self.font(default));
        let explicit = self.subtitle_weight.or_else(|| self.subtitle.is_none().then_some(self.weight).flatten());
        Font { weight: explicit.unwrap_or(default.weight), ..font }
    }

    pub fn fingerprint(self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (
            self.family,
            self.weight,
            self.subtitle,
            self.subtitle_weight,
            self.subtitle_scale.to_bits(),
            self.subtitle_mode as u8,
            self.hide_subtitle,
        )
            .hash(&mut hash);
        hash.finish()
    }
}

/// The incoming song's half of a blend — upstream VisualizerSongHandoff's
/// text fields. The clock is the incoming deck's own media position.
#[derive(Clone)]
pub struct SceneHandoff<'a> {
    pub lyrics: &'a Lyrics,
    pub time: f64,
    pub seed: &'a str,
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
}

/// Everything a style needs to draw one frame.
#[derive(Clone)]
pub struct Scene<'a> {
    /// Global quality after resolving this style's optional overrides.
    pub render_quality: folia_core::LyricRenderQuality,
    pub static_mode: bool,
    pub typography: Typography,
    pub style: Style,
    pub lyrics: &'a Lyrics,
    /// Playback position in seconds.
    pub time: f64,
    /// Whole song duration in seconds when the host knows it. Styles use it only for long-range
    /// program compilation; lyrics and render hints remain authoritative when they run later.
    pub duration: Option<f64>,
    pub theme: &'a Theme,
    pub daylight: bool,
    pub smart_beat: folia_core::SmartBeat<'a>,
    /// Stops local environment physics while lyric seeks can still redraw the current text.
    pub paused: bool,
    pub font_scale: f32,
    /// Song id. Lumiere casts light positions from this string, matching the original program seed.
    pub seed: &'a str,
    /// Draws as on a stage this large, scaled down to cover the widget; `None` draws at the widget size.
    pub stage: Option<Size>,
    /// The style's saved tuning. An empty value reads as that style's defaults.
    pub tuning: Values,
    /// Fills the theme background before the style. A shader behind the canvas turns this off.
    pub backdrop: bool,
    /// Song title, artist and album. Empty strings fall back to "Monet" inside that style.
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Cover or uploaded portrait, already decoded.
    pub portrait: Option<Handle>,
    /// Automix song-handoff progress while a blend runs. `None` is the default no-handoff state;
    /// a future host automix engine supplies `Some(0.0..=1.0)` and removes it when the handoff ends.
    pub automix_handoff_progress: Option<f64>,
    /// The incoming song's text state during a blend — upstream
    /// VisualizerSongHandoff. Only Monet consumes it upstream (the other
    /// styles never switch lyric text mid-blend): at the audio crossover
    /// (progress >= 0.5) the rail starts reading the incoming song's own
    /// lyrics, clock and names. The theme is not carried: the port's theme
    /// is a single app-wide config, not per-song (documented adaptation).
    pub handoff: Option<SceneHandoff<'a>>,
    /// Style-picker and workbench pictures use Monet's static spectrum. Playback reads `audio`.
    pub preview: bool,
    /// Loudness for this frame. Bands are 0–255, the same scale as the original byte analyser.
    pub audio: &'a AudioFrame,
    /// The player page background is transparent: styles painting their own paper
    /// (metaphor) leave the paper out and draw only the ink over what shows through.
    pub transparent: bool,
    /// Rows reserved for the shared top harmony overlay, in logical pixels.
    /// Only grid-like styles consume it; zero means no reservation.
    pub harmony_reserve_top: f32,
    /// Host-loaded Cappella uploads in persisted order. `None` and empty packs both use the
    /// built-in pack unless the tuning selects `custom`, exactly the renderer contract.
    pub cappella_custom: Option<custom_packs::CustomPacks>,
}

impl Scene<'_> {
    pub fn shows_shared_background(&self) -> bool {
        self.style.shows_shared_background()
            || self.style == Style::Nebbia && self.tuning.choice(self.style.manifest(), "behind") == "backdrop"
    }

    pub fn layout_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.theme.hash(&mut hash);
        self.harmony_reserve_top.to_bits().hash(&mut hash);
        hash.finish() ^ self.typography.fingerprint() ^ self.tuning.fingerprint()
    }
}

/// Draws between fresh Monet text atlases: one minute at 60 fps.
#[cfg(feature = "style-monet")]
const MONET_ATLAS_FRAMES: u32 = 3600;

/// Per-widget state: measured line layouts survive between frames.
#[derive(Default)]
pub struct SceneState {
    #[cfg(feature = "style-cadenza")]
    cadenza: RefCell<styles::cadenza::Cache>,
    #[cfg(feature = "style-cappella")]
    cappella: RefCell<styles::cappella::draw::Cache>,
    #[cfg(feature = "style-fume")]
    fume: RefCell<styles::fume::draw::Cache>,
    #[cfg(feature = "style-claddagh")]
    claddagh: RefCell<styles::claddagh::Cache>,
    #[cfg(feature = "style-classic")]
    classic: RefCell<LayoutCache<styles::classic::LineLayout>>,
    #[cfg(feature = "style-partita")]
    partita: RefCell<LayoutCache<styles::partita::PartitaLayout>>,
    #[cfg(feature = "style-tilt")]
    tilt: RefCell<LayoutCache<styles::tilt::TiltLayout>>,
    #[cfg(feature = "style-lumiere")]
    lumiere: RefCell<styles::lumiere::Cache>,
    #[cfg(feature = "style-monet")]
    monet: RefCell<styles::monet::Cache>,
    #[cfg(feature = "style-monet")]
    monet_ink: RefCell<canvas::Cache>,
    #[cfg(feature = "style-monet")]
    monet_draws: Cell<u32>,
    #[cfg(feature = "style-still")]
    still: styles::still::StillCache,
}

/// The canvas of a canvas style. It hands the geometry iced draws to the glass blur source when `capture` is set.
pub struct Stage<'a, Message> {
    scene: Scene<'a>,
    capture: bool,
    _message: PhantomData<Message>,
}

impl<'a, Message> Stage<'a, Message> {
    pub fn new(scene: Scene<'a>) -> Self {
        Self { scene, capture: false, _message: PhantomData }
    }
}

/// Monet publishes the dragged portrait offset and lyric-line seeks, so the message type must take its event.
impl<Message: From<LyricEvent>> canvas::Program<Message> for Stage<'_, Message> {
    type State = SceneState;

    fn draw(&self, state: &SceneState, _theme: &(), bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let _perf = folia_render::perf::Timer::new(folia_render::perf::Scope::VisualizerGeometry);
        let under = common::take_blur();
        let geometry = self.scene.render(state, bounds.size());
        if self.capture {
            // Cached geometry keeps its text out of reach, so the cached styles hand over a fresh frame for the blur.
            let fresh = if matches!(self.scene.style, Style::Monet | Style::Still) && folia_render::blur_wanted() {
                Some(self.scene.live_geometry(state, bounds.size()))
            } else {
                None
            };
            let top: &[Geometry] = match &fresh {
                Some(geometry) => std::slice::from_ref(geometry),
                None => &geometry,
            };
            if !self.scene.backdrop && self.scene.shows_shared_background() && !under.is_empty() {
                folia_render::capture_layers(&[&under, top]);
            } else {
                folia_render::capture_canvas(top);
            }
        }
        geometry
    }

    #[cfg(feature = "style-monet")]
    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if self.scene.style != Style::Monet || self.scene.stage.is_some() {
            return None;
        }
        let (size, place) = self.scene.placement(bounds.size());
        let at = cursor.position_in(bounds).map(|point| place.to_stage(point));
        styles::monet::update(&self.scene, &mut state.monet.borrow_mut(), event, size, at)
    }

    #[cfg(not(feature = "style-monet"))]
    fn update(
        &self,
        _state: &mut Self::State,
        _event: &canvas::Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        None
    }

    #[cfg(feature = "style-monet")]
    fn mouse_interaction(&self, state: &SceneState, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if self.scene.style != Style::Monet || self.scene.stage.is_some() {
            return mouse::Interaction::None;
        }
        let (size, place) = self.scene.placement(bounds.size());
        let at = cursor.position_in(bounds).map(|point| place.to_stage(point));
        styles::monet::interaction(&self.scene, &state.monet.borrow(), size, at)
    }

    #[cfg(not(feature = "style-monet"))]
    fn mouse_interaction(&self, _state: &SceneState, _bounds: Rectangle, _cursor: mouse::Cursor) -> mouse::Interaction {
        mouse::Interaction::None
    }
}

impl Scene<'_> {
    /// The stage this scene lays out on: its own `stage`, or the widget size.
    fn stage_size(&self, target: Size) -> Size {
        match self.stage {
            Some(stage) if stage.width > 0.0 && stage.height > 0.0 => stage,
            _ => target,
        }
    }

    /// The stage size and how it maps onto a widget of `target`: scaled to cover it, centred.
    fn placement(&self, target: Size) -> (Size, Place) {
        let size = self.stage_size(target);
        let scale = (target.width / size.width).max(target.height / size.height);
        let offset =
            Vector::new((target.width - size.width * scale) / 2.0, (target.height - size.height * scale) / 2.0);
        (size, Place { offset, scale })
    }

    /// Monet keeps its own text atlas, renewed every `MONET_ATLAS_FRAMES` draws before it fragments.
    #[cfg(feature = "style-monet")]
    fn monet_geometry(&self, state: &SceneState, target: Size) -> Geometry {
        let draws = state.monet_draws.get().wrapping_add(1);
        state.monet_draws.set(draws);
        let mut ink = state.monet_ink.borrow_mut();
        if draws.is_multiple_of(MONET_ATLAS_FRAMES) {
            *ink = canvas::Cache::new();
        } else {
            ink.clear();
        }
        ink.draw(target, |frame| self.paint(state, frame, target))
    }

    pub(crate) fn render(&self, state: &SceneState, target: Size) -> Vec<Geometry> {
        #[cfg(feature = "style-still")]
        if self.style == Style::Still {
            return vec![styles::still::draw(self, state, target)];
        }
        #[cfg(feature = "style-monet")]
        if self.style == Style::Monet {
            return vec![self.monet_geometry(state, target)];
        }
        vec![self.live_geometry(state, target)]
    }

    /// One frame of fresh canvas geometry, away from any `canvas::Cache`.
    pub(crate) fn live_geometry(&self, state: &SceneState, target: Size) -> Geometry {
        let mut frame = Frame::new(target);
        self.paint(state, &mut frame, target);
        frame.into_geometry()
    }

    /// Fills `target` with the theme background, then draws the stage scaled down to cover it.
    #[allow(unreachable_patterns)]
    pub(crate) fn paint(&self, _state: &SceneState, frame: &mut Frame, target: Size) {
        let (size, place) = self.placement(target);
        if self.backdrop {
            frame.fill_rectangle(Point::ORIGIN, target, color(self.theme.background, 1.0));
        }
        if (place.scale - 1.0).abs() > f32::EPSILON {
            frame.translate(place.offset);
            frame.scale(place.scale);
        }
        match self.style {
            #[cfg(feature = "style-partita")]
            Style::Partita => styles::partita::draw(self, &mut _state.partita.borrow_mut(), frame, size),
            #[cfg(feature = "style-tilt")]
            Style::Tilt => styles::tilt::draw(self, &mut _state.tilt.borrow_mut(), frame, size),
            #[cfg(feature = "style-claddagh")]
            Style::Claddagh => styles::claddagh::draw(self, &mut _state.claddagh.borrow_mut(), frame, size),
            #[cfg(feature = "style-cadenza")]
            Style::Cadenza => styles::cadenza::draw(self, &mut _state.cadenza.borrow_mut(), frame, size),
            #[cfg(feature = "style-lumiere")]
            Style::Lumiere => styles::lumiere::draw(self, &mut _state.lumiere.borrow_mut(), frame, size),
            #[cfg(feature = "style-still")]
            Style::Still => styles::still::draw_stage(self, frame, size),
            #[cfg(feature = "style-classic")]
            Style::Classic => styles::classic::draw(self, &mut _state.classic.borrow_mut(), frame, size),
            #[cfg(feature = "style-cappella")]
            Style::Cappella => styles::cappella::draw::draw_with_custom(
                self,
                &mut _state.cappella.borrow_mut(),
                frame,
                size,
                self.cappella_custom.as_ref(),
            ),
            #[cfg(feature = "style-fume")]
            Style::Fume => styles::fume::draw::draw(self, &mut _state.fume.borrow_mut(), frame, size),
            #[cfg(feature = "style-metaphor")]
            Style::Metaphor => styles::metaphor::view::draw(self, frame, size),
            #[cfg(feature = "style-pendolo")]
            Style::Pendolo => styles::pendolo::view::draw(self, frame, size),
            #[cfg(feature = "style-sonnet")]
            Style::Sonnet => styles::sonnet::view::draw_fallback(self, frame, size),
            #[cfg(feature = "style-tempera")]
            Style::Tempera => styles::tempera::view::draw_fallback(self, frame, size),
            #[cfg(feature = "style-hanabi")]
            Style::Hanabi => styles::hanabi::view::draw_fallback(self, frame, size),
            #[cfg(feature = "style-diorama")]
            Style::Diorama => styles::diorama::view::draw_fallback(self, frame, size),
            #[cfg(feature = "style-machi")]
            Style::Machi => styles::machi::view::draw_fallback(self, frame, size),
            #[cfg(feature = "style-tune")]
            Style::Tune => styles::tune::view::draw_fallback(self, frame, size),
            #[cfg(feature = "style-nebbia")]
            Style::Nebbia => styles::nebbia::draw(self, frame, size),
            #[cfg(feature = "style-monet")]
            Style::Monet => styles::monet::draw(self, &mut _state.monet.borrow_mut(), frame, size, place),
            _ => draw_unavailable(self, frame, size),
        }
    }
}

fn draw_unavailable(scene: &Scene<'_>, frame: &mut Frame, size: Size) {
    if scene.lyrics.lines.is_empty() {
        return;
    }
    let index = scene.lyrics.line_at(scene.time).unwrap_or(0);
    let Some(line) = scene.lyrics.lines.get(index) else { return };
    if line.text.trim().is_empty() {
        return;
    }
    let font_size = 40.0 * scene.font_scale;
    frame.fill_text(Text {
        content: line.text.clone(),
        position: Point::new(size.width / 2.0, size.height / 2.0),
        max_width: (size.width - 64.0).max(1.0),
        color: color(scene.theme.primary, 1.0),
        size: font_size.into(),
        font: scene.typography.font(BOLD),
        align_x: cc::text::Alignment::Center,
        align_y: cc::alignment::Vertical::Center,
        ..Text::default()
    });
}

/// Stage-to-widget transform of a scene's frame. `Frame::with_clip` drafts start untransformed, so a style that clips
/// maps its regions through this and applies it again inside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub offset: Vector,
    pub scale: f32,
}

impl Place {
    pub fn to_widget(self, rect: Rectangle) -> Rectangle {
        Rectangle {
            x: self.offset.x + rect.x * self.scale,
            y: self.offset.y + rect.y * self.scale,
            width: rect.width * self.scale,
            height: rect.height * self.scale,
        }
    }

    pub fn to_stage(self, point: Point) -> Point {
        Point::new((point.x - self.offset.x) / self.scale, (point.y - self.offset.y) / self.scale)
    }

    /// Draws `draw` in stage coordinates, clipped to the stage rectangle `region`.
    pub fn clip(self, frame: &mut Frame, region: Rectangle, draw: impl FnOnce(&mut Frame)) {
        frame.with_clip(self.to_widget(region), |inner| {
            inner.translate(self.offset);
            inner.scale(self.scale);
            draw(inner);
        });
    }
}

/// Keeps the layouts of the few lines on screen, keyed by line start, canvas size and font scale.
pub struct LayoutCache<T> {
    entries: Vec<(LayoutKey, Rc<T>)>,
}

#[derive(Clone, Copy, PartialEq)]
struct LayoutKey {
    start: u64,
    width: u32,
    height: u32,
    font_scale: u32,
    salt: u64,
}

impl<T> Default for LayoutCache<T> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<T> LayoutCache<T> {
    const CAPACITY: usize = 8;

    pub fn get_or_insert(
        &mut self,
        line: &Line,
        size: Size,
        font_scale: f32,
        salt: u64,
        build: impl FnOnce() -> Rc<T>,
    ) -> Rc<T> {
        let key = LayoutKey {
            start: line.start.to_bits(),
            width: size.width.to_bits(),
            height: size.height.to_bits(),
            font_scale: font_scale.to_bits(),
            salt,
        };
        if let Some((_, layout)) = self.entries.iter().find(|(k, _)| *k == key) {
            return layout.clone();
        }
        let layout = build();
        if self.entries.len() == Self::CAPACITY {
            self.entries.remove(0);
        }
        self.entries.push((key, layout.clone()));
        layout
    }
}

pub(crate) fn uses_shader(style: Style) -> bool {
    match style {
        #[cfg(feature = "style-tune")]
        Style::Tune => true,
        #[cfg(feature = "style-nebbia")]
        Style::Nebbia => true,
        #[cfg(feature = "style-lumiere")]
        Style::Lumiere => true,
        #[cfg(feature = "style-metaphor")]
        Style::Metaphor => true,
        #[cfg(feature = "style-pendolo")]
        Style::Pendolo => true,
        #[cfg(feature = "style-sonnet")]
        Style::Sonnet => true,
        #[cfg(feature = "style-tempera")]
        Style::Tempera => true,
        #[cfg(feature = "style-hanabi")]
        Style::Hanabi => true,
        #[cfg(feature = "style-diorama")]
        Style::Diorama => true,
        #[cfg(feature = "style-machi")]
        Style::Machi => true,
        _ => false,
    }
}

impl Scene<'_> {
    pub(crate) fn publishes_blur(&self) -> bool {
        !self.preview && self.render_quality.normalized() == folia_core::LyricRenderQuality::default()
    }
}

pub fn color(rgb: Rgb, alpha: f32) -> Color {
    Color::from_rgba8(rgb.r, rgb.g, rgb.b, alpha.clamp(0.0, 1.0))
}

/// Size of `content` set in `font` at `size` pixels, wrapping at word boundaries past `max_width`.
pub fn measure(content: &str, size: f32, font: Font, max_width: f32) -> Size {
    let paragraph = cc::text::Paragraph::with_text(cc::text::Text {
        content,
        bounds: Size::new(max_width, f32::INFINITY),
        size: size.into(),
        line_height: cc::text::LineHeight::Relative(1.22),
        font,
        align_x: cc::text::Alignment::Default,
        align_y: cc::alignment::Vertical::Top,
        shaping: cc::text::Shaping::Advanced,
        wrapping: cc::text::Wrapping::Word,
    });
    paragraph.min_bounds()
}

/// `content` cut with an ellipsis so it wraps to at most `lines` lines of `width`, like `-webkit-line-clamp`.
pub fn clamp_lines(content: &str, size: f32, font: Font, width: f32, lines: usize) -> String {
    let fits = |text: &str| {
        let bounds = measure(text, size, font, width);
        bounds.width <= width + 0.5 && (bounds.height / (size * 1.22)).round() as usize <= lines
    };
    if fits(content) {
        return content.to_owned();
    }
    let ends: Vec<usize> = content.char_indices().map(|(at, _)| at).collect();
    let cut = |count: usize| format!("{}\u{2026}", content[..ends[count]].trim_end());
    let (mut fitting, mut overflowing) = (0, ends.len());
    while overflowing - fitting > 1 {
        let middle = (fitting + overflowing) / 2;
        if fits(&cut(middle)) {
            fitting = middle;
        } else {
            overflowing = middle;
        }
    }
    cut(fitting)
}

/// Serialises the GPU readback tests: several styles now render through real device pipelines
/// in one test binary, and parallel readback buffer mapping contends for the queue — a test
/// infrastructure concern only, never a renderer correctness one.
#[cfg(test)]
pub(crate) fn gpu_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub mod url_background;
pub mod export_render;

/// Framework-free poster painting for the textured backgrounds: decodes the
/// cover bytes, runs the verified CPU pipeline (`monet_background::paint` or
/// `common_cover_image`) and returns plain RGBA pixels. Hosts outside the
/// iced shell (the rune compositor) use this so `image`/`iced` types never
/// cross the crate boundary.
pub fn paint_monet_poster(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    theme: &folia_core::Theme,
    tuning: monet_background::Tuning,
) -> Option<(u32, u32, Vec<u8>)> {
    let source = image::RgbaImage::from_raw(width, height, rgba)?;
    Some(handle_pixels(monet_background::paint(&source, theme, tuning)))
}

/// The common mode cover poster: `size` is the window's physical pixel size
/// (the blur radius scales with its width).
pub fn paint_common_poster(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    theme: &folia_core::Theme,
    size: [f32; 2],
) -> Option<(u32, u32, Vec<u8>)> {
    let source = image::RgbaImage::from_raw(width, height, rgba)?;
    let size = folia_visualizer_core::core::Size::new(size[0], size[1]);
    Some(handle_pixels(common_cover_image(&source, theme, size)))
}

fn handle_pixels(handle: folia_visualizer_core::core::image::Handle) -> (u32, u32, Vec<u8>) {
    match handle {
        folia_visualizer_core::core::image::Handle::Rgba { width, height, pixels, .. } => (width, height, pixels.as_ref().to_vec()),
        _ => (1, 1, vec![0, 0, 0, 0]),
    }
}
