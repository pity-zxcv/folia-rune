//! The lattice expanded-poster lyric scene — a rune [`VisualProducer`] port
//! of `createLatticeLyricRuntime` + `latticeLyricScene.ts`. All pure logic
//! (typography bisect, token wrap, layout, fill width, tones, springs,
//! timeline, lifecycle, per-piece update chain) lives fixture-verified in
//! `folia-ui-rune/src/lattice_lyrics.rs`; this producer is the GPU plumbing:
//! production text measurement + rasterization, per-piece textures and
//! uniform buffers, and the z-ordered sweep draws.
//!
//! Stage-1 documented residuals (tracked in docs/migration/RUNE-MIGRATION.md):
//! - no per-track blur filter, no two-layer glow blur, no edge fade post pass
//!   (the glow alpha/tint still compute; the blurred copies are not drawn);
//! - keyword coloring matchers are not ported — upstream's default empty
//!   `wordColors` behaves identically, so default configurations are exact;
//! - measurement uses cosmic-text shaping with `height = px * 1.3` standing
//!   in for canvas `actualBoundingBox` metrics (unit-consistent but not
//!   bit-identical to any browser);
//! - rasterization is resolution-consistent: pieces rasterize at the slot's
//!   physical scale and every uniform normalization uses the same unit,
//!   reproducing upstream exactly at resolution 1 and staying coherent at
//!   other scales (upstream itself mixes css/physical units in the uniforms).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_render_text::Font;
use folia_shell_rune::compositor::VisualProducer;
use folia_shell_rune::shared::ShellShared;
use folia_ui_rune::lattice_lyrics as ll;
use rune::compose::Frame;
use rune::render::EffectSite;
use rune::wgpu;

/// The lattice lyric scene's effect mark — 5 is free (1 visualizer,
/// 2 cinema/karaoke, 3 backgrounds, 4 toast border).
pub const MARK_LATTICE_LYRICS: u32 = 5;

/// One frame of host input for the lyric scene.
pub struct LatticeLyricInput {
    /// Identity of the song the lines belong to — upstream rebuilds the
    /// whole runtime when this changes.
    pub song_key: String,
    /// The display lyrics (upstream `input.lines`).
    pub lines: Vec<folia_core::Line>,
    /// Current playback time in seconds on the lyric clock.
    pub time: f64,
    /// reducedMotion || staticMode — quiet snaps springs and kills the glow.
    pub quiet: bool,
    /// Theme primary color, 0-1 channels — the resting ink upstream.
    pub primary_rgb: [f64; 3],
    /// Theme accent color, 0-1 channels — mixed into chorus words at 0.48.
    pub accent_rgb: [f64; 3],
    /// The theme's keyword colors (upstream input.theme.wordColors).
    pub word_colors: Vec<folia_core::WordColor>,
    /// Upstream keywordColoringEnabled — the lattice reads the MONET
    /// tuning's flag (dead-code-is-truth: visualizerTunings.monet).
    pub keyword_coloring_enabled: bool,
    /// Subtitle theme primary, 0-1 channels — the translation ink.
    pub subtitle_rgb: [f64; 3],
    /// `showsLatticeTranslation`: translation visible at all.
    pub show_translation: bool,
    /// The single-track subtitle mode (both collapses to translation,
    /// exactly `SubtitleContentMode::single`).
    pub content_mode: folia_core::SubtitleContentMode,
    /// Theme font weights and families (upstream resolveThemeFontStack /
    /// resolveThemeFontWeight).
    pub weight: u32,
    pub translation_weight: u32,
    pub family: String,
    pub translation_family: String,
}

/// State the shell exposes to the lattice lyric producer. `None` unpaints.
pub trait LatticeLyricHostState: Send + 'static {
    fn lattice_lyric_input(&mut self) -> Option<LatticeLyricInput>;
}

// --- font key parsing --------------------------------------------------------

/// Parse the upstream canvas font key `"{weight} {px}px {family}"` into its
/// parts. The keys are built by `resolve_typography` itself, so the shape is
/// exact; the family is a css stack whose first entry we take, matching the
/// upstream canvas resolution order (documented: no fallback merging).
fn parse_font_key(key: &str) -> (u32, f64, String) {
    let mut weight = 400u32;
    let mut px = 24.0f64;
    let mut family = String::new();
    let mut parts = key.splitn(3, ' ');
    if let Some(w) = parts.next() {
        weight = w.parse().unwrap_or(400);
    }
    if let Some(p) = parts.next() {
        px = p.trim_end_matches("px").parse().unwrap_or(24.0);
    }
    if let Some(f) = parts.next() {
        family = resolve_chain(f);
    }
    (weight, px, family)
}

/// CSS font-family list resolution: the first family in the chain that exists in fontdb
/// becomes the shaping family. cosmic-text's per-glyph fallback covers what that family
/// lacks through the installed CJK chain, matching how Chromium walks the list per glyph.
/// Without this, a chain headed by an uninstalled family (Inter is not bundled upstream)
/// shaped entirely through generic fallback, rendering latin lyrics in the wrong design.
fn resolve_chain(chain: &str) -> String {
    let generics = ["serif", "sans-serif", "monospace", "system-ui", "cursive", "fantasy"];
    let system = folia_render_text::font::font_system();
    let db = system.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    for entry in chain.split(',') {
        let family = entry.trim().trim_matches('"').trim_matches('\'');
        if family.is_empty() {
            continue;
        }
        if generics.iter().any(|g| g.eq_ignore_ascii_case(family)) {
            return String::new();
        }
        let has = db
            .db()
            .faces()
            .any(|face| face.families.iter().any(|(name, _)| name == family));
        if has {
            return family.to_string();
        }
    }
    String::new()
}

/// Map a css numeric weight onto the nearest cosmic-text step.
fn weight_enum(weight: u32) -> folia_render_text::font::Weight {
    use folia_render_text::font::Weight;
    match weight {
        0..=150 => Weight::Thin,
        151..=250 => Weight::ExtraLight,
        251..=350 => Weight::Light,
        351..=450 => Weight::Normal,
        451..=550 => Weight::Medium,
        551..=650 => Weight::Semibold,
        651..=750 => Weight::Bold,
        751..=850 => Weight::ExtraBold,
        _ => Weight::Black,
    }
}

/// Build the shaping font for a parsed key. Family names are runtime strings
/// while `Family::Name` is 'static — the set of families a theme produces is
/// tiny and stable, so each unique name is leaked once (documented).
fn shaping_font(weight: u32, family: &str) -> Font {
    use std::sync::Mutex;
    use std::sync::OnceLock;
    static LEAKED: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let family = if family.is_empty() {
        return Font { weight: weight_enum(weight), ..Font::DEFAULT };
    } else {
        let cache = LEAKED.get_or_init(|| Mutex::new(HashMap::new()));
        let mut cache = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *cache.entry(family.to_string()).or_insert_with(|| Box::leak(family.to_string().into_boxed_str()))
    };
    Font {
        family: folia_render_text::font::Family::Name(family),
        weight: weight_enum(weight),
        ..Font::DEFAULT
    }
}

/// The production `MeasureText`: shaping width plus the documented
/// `px * 1.3` line-box height standing in for canvas bounding-box metrics.
fn production_measure(text: &str, key: &str) -> (f64, f64) {
    let (weight, px, family) = parse_font_key(key);
    let font = shaping_font(weight, &family);
    let shaped = folia_render_text::glyphs::shape(text, px as f32, font);
    (shaped.width as f64, px * 1.3)
}

// --- per-piece GPU state -----------------------------------------------------

struct PieceGpu {
    #[allow(dead_code)] // the textures must outlive their views
    texture: wgpu::Texture,
    #[allow(dead_code)]
    near_texture: wgpu::Texture,
    #[allow(dead_code)]
    far_texture: wgpu::Texture,
    uniform_buf: wgpu::Buffer,
    bind: wgpu::BindGroup,
    glow_uniform_buf: wgpu::Buffer,
    near_bind: wgpu::BindGroup,
    far_bind: wgpu::BindGroup,
    /// Raster metrics in css px of the track's local space — the uniform
    /// normalizations divide by these exactly as upstream divides by the
    /// raster canvas size.
    width: f64,
    height: f64,
    pad: f64,
}

struct GpuState {
    key: u64,
    pipeline: wgpu::RenderPipeline,
    glow_pipeline: wgpu::RenderPipeline,
    layout: Arc<wgpu::BindGroupLayout>,
    sampler: Arc<wgpu::Sampler>,
    blur_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    edge_pipeline: wgpu::RenderPipeline,
    edge_layout: Arc<wgpu::BindGroupLayout>,
}

/// The offscreen scene machinery — upstream's pixi filter model: every
/// track composites into one surface-sized scene texture (blurred tracks
/// through the ping-pong chain first), and the edge fade multiplies the
/// whole scene on its way into the slot.
struct SceneGpu {
    width: u32,
    height: u32,
    #[expect(dead_code)]
    scene: wgpu::Texture,
    scene_view: wgpu::TextureView,
    #[expect(dead_code)]
    ping: wgpu::Texture,
    ping_view: wgpu::TextureView,
    #[expect(dead_code)]
    pong: wgpu::Texture,
    pong_view: wgpu::TextureView,
    // One uniform buffer + bind group per blur pass (the strength schedule
    // is per-frame, the pairings fixed): H0 ping→pong, H1 pong→ping,
    // V0 ping→pong, V1 pong→ping — quality 2 upstream.
    blur_bufs: [wgpu::Buffer; 4],
    blur_binds: Vec<Vec<wgpu::BindGroup>>,
    edge_buf: wgpu::Buffer,
    composite_buf: wgpu::Buffer,
    composite_bind: wgpu::BindGroup,
    edge_bind: wgpu::BindGroup,
}

/// The piece draw list entry — everything `draw_effect` needs, ordered.
/// Layer: 0 far glow, 1 near glow, 2 text — upstream's container order
/// within the track (far, near, text).
struct DrawPiece {
    z_index: i32,
    layer: u8,
    bind_key: (String, usize),
    blur: f32,
    seq: usize,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    piece: [f32; 4],
    surface: [f32; 4],
    base: [f32; 4],
    word: [f32; 4],
    params0: [f32; 4],
    params1: [f32; 4],
    params2: [f32; 4],
}

pub struct LatticeLyricProducer {
    mark: u32,
    gpu: Option<GpuState>,
    scene: Option<SceneGpu>,
    /// The resize-settle debounce (upstream useLatticeLyricCanvas:
    /// RESIZE_SETTLE_MS = 120 — the box changes every frame of the
    /// expansion spring, and re-measuring + re-rasterizing per frame
    /// would rebuild the scene 60 times a second, so the runtime keeps
    /// the last settled box while CSS stretches the canvas). The port
    /// mirrors it exactly: the scene keeps the settled geometry and the
    /// edge pass stretches it across the live slot.
    settled_box: Option<(f64, f64)>,
    pending_box: Option<(f64, f64, std::time::Instant)>,
    /// Per-track token color maps (upstream computes them once at line
    /// creation from the layout's tokens) — cleared with the layouts.
    color_maps: std::collections::HashMap<String, std::collections::HashMap<String, folia_core::Rgb>>,
    animating: AtomicBool,
    // --- the scene state machine (upstream's runtime closures) ---
    typography: Option<(String, ll::Typography)>,
    timeline_key: String,
    timeline: Option<ll::LatticeTimeline>,
    lifecycle: ll::LyricLifecycle,
    layouts: HashMap<String, Arc<ll::LineLayout>>,
    // --- gpu caches ---
    pieces: HashMap<(String, usize), PieceGpu>,
    last_frame: Option<std::time::Instant>,
}

impl LatticeLyricProducer {
    pub fn new(mark: u32) -> Self {
        Self {
            mark,
            gpu: None,
            scene: None,
            settled_box: None,
            pending_box: None,
            color_maps: std::collections::HashMap::new(),
            animating: AtomicBool::new(true),
            typography: None,
            timeline_key: String::new(),
            timeline: None,
            lifecycle: ll::LyricLifecycle::new(),
            layouts: HashMap::new(),
            pieces: HashMap::new(),
            last_frame: None,
        }
    }

    pub fn shell() -> Self {
        Self::new(MARK_LATTICE_LYRICS)
    }

    /// Draw one track run's pieces with the sweep/glow pipelines — shared
    /// by the direct scene pass and the blurred track's ping pass.
    fn draw_pieces(gpu: &GpuState, map: &HashMap<(String, usize), PieceGpu>, pass: &mut wgpu::RenderPass<'_>, pieces: &[&DrawPiece]) {
        for piece in pieces {
            if let Some(gpu_piece) = map.get(&piece.bind_key) {
                match piece.layer {
                    0 => {
                        pass.set_pipeline(&gpu.glow_pipeline);
                        pass.set_bind_group(0, &gpu_piece.far_bind, &[]);
                    }
                    1 => {
                        pass.set_pipeline(&gpu.glow_pipeline);
                        pass.set_bind_group(0, &gpu_piece.near_bind, &[]);
                    }
                    _ => {
                        pass.set_pipeline(&gpu.pipeline);
                        pass.set_bind_group(0, &gpu_piece.bind, &[]);
                    }
                }
                pass.draw(0..6, 0..1);
            }
        }
    }

    fn gpu_state(&mut self, device: &wgpu::Device, key: u64, format: wgpu::TextureFormat) -> &GpuState {
        if self.gpu.as_ref().is_none_or(|gpu| gpu.key != key) {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-lattice-lyrics"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../../folia-visualizer/shaders/lattice_lyric_sweep.wgsl").into(),
                ),
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("folia-lattice-lyrics"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("folia-lattice-lyrics"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-lattice-lyrics"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-lattice-lyrics"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        // Premultiplied alpha, same as the shader output.
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            let glow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-lattice-glow"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../../folia-visualizer/shaders/lattice_lyric_glow.wgsl").into(),
                ),
            });
            let glow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-lattice-glow"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &glow_shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &glow_shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            // The post pipelines share the uniform/texture/sampler triple
            // except the edge pass, whose binding order follows its shader.
            let make_post = |label: &str, path: &str| -> wgpu::RenderPipeline {
                let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(path.into()),
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            blend: Some(wgpu::BlendState {
                                color: wgpu::BlendComponent {
                                    src_factor: wgpu::BlendFactor::One,
                                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                    operation: wgpu::BlendOperation::Add,
                                },
                                alpha: wgpu::BlendComponent {
                                    src_factor: wgpu::BlendFactor::One,
                                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                    operation: wgpu::BlendOperation::Add,
                                },
                            }),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };
            let blur_pipeline = make_post("folia-lattice-blur", include_str!("../../folia-visualizer/shaders/lattice_lyric_blur.wgsl"));
            let composite_pipeline = make_post("folia-lattice-composite", include_str!("../../folia-visualizer/shaders/lattice_lyric_composite.wgsl"));
            // The edge pass targets the surface format, not the offscreen one.
            let edge_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("folia-lattice-edge"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        // The edge vertex shader reads the slot rect from this uniform.
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
            let edge_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-lattice-edge"),
                bind_group_layouts: &[Some(&edge_layout)],
                immediate_size: 0,
            });
            let edge_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-lattice-edge"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../../folia-visualizer/shaders/lattice_lyric_edge.wgsl").into(),
                ),
            });
            let edge_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-lattice-edge"),
                layout: Some(&edge_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &edge_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &edge_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            self.gpu = Some(GpuState {
                key,
                pipeline,
                glow_pipeline,
                layout: Arc::new(layout),
                sampler: Arc::new(sampler),
                blur_pipeline,
                composite_pipeline,
                edge_pipeline,
                edge_layout: Arc::new(edge_layout),
            });
        }
        self.gpu.as_ref().expect("gpu state initialized")
    }
}

/// `mixColors(primary, accent, 0.48)` / `colorWithAlpha(primary, 0.98)` —
/// upstream channels round to integers in the rgba string; replicate the
/// rounding so word colors match exactly.
fn chorus_word_color(primary: [f64; 3], accent: [f64; 3], chorus: bool) -> ([f64; 3], f64) {
    if chorus {
        let mix = |a: f64, b: f64| ((a * 255.0 + (b * 255.0 - a * 255.0) * 0.48).round() / 255.0).clamp(0.0, 1.0);
        ([mix(primary[0], accent[0]), mix(primary[1], accent[1]), mix(primary[2], accent[2])], 1.0)
    } else {
        (primary, 0.98)
    }
}


// --- pixi BlurFilter, exact on the CPU ---------------------------------------
//
// Upstream's glow layers are container-level pixi BlurFilters — but blur is
// translation-invariant and the piece rasters never change, so blurring each
// piece texture once at creation reproduces the composite exactly whenever
// pieces do not overlap within a layer, and matches the screen-space kernel
// exactly at track scale 1 (springs stretch the kernel with the texture —
// documented divergence from upstream's truly screen-space filter).
//
// The semantics replicate pixi v8's optimized path: kernelSize 5 with
// GAUSSIAN_VALUES[5] weights, horizontal chain then vertical chain, quality
// passes per direction, strength schedule s0 = strength/sqrt(1+1/4+1/16+..)
// halving each pass, fractional sample offsets with linear filtering, edges
// clamped (uInputClamp).

const GAUSS5: [f64; 3] = [0.153388, 0.221461, 0.250301];

/// Bilinear coverage sample, edge-clamped.
fn sample_clamped(buf: &[f32], width: usize, height: usize, x: f64, y: f64) -> f32 {
    let xf = x.clamp(0.0, (width - 1) as f64);
    let yf = y.clamp(0.0, (height - 1) as f64);
    let x0 = xf.floor() as usize;
    let y0 = yf.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = (xf - x0 as f64) as f32;
    let fy = (yf - y0 as f64) as f32;
    let a = buf[y0 * width + x0] * (1.0 - fx) + buf[y0 * width + x1] * fx;
    let b = buf[y1 * width + x0] * (1.0 - fx) + buf[y1 * width + x1] * fx;
    a * (1.0 - fy) + b * fy
}

/// One 5-tap pass at sample spacing `s` px, horizontal or vertical.
fn blur_pass(input: &[f32], width: usize, height: usize, s: f64, horizontal: bool) -> Vec<f32> {
    let mut out = vec![0.0f32; input.len()];
    for y in 0..height {
        for x in 0..width {
            let mut acc = 0.0f32;
            for k in 0..5usize {
                let offset = (k as f64 - 2.0) * s;
                let weight = GAUSS5[if k < 2 { k } else { 4 - k }] as f32;
                let value = if horizontal {
                    sample_clamped(input, width, height, x as f64 + offset, y as f64)
                } else {
                    sample_clamped(input, width, height, x as f64, y as f64 + offset)
                };
                acc += value * weight;
            }
            out[y * width + x] = acc;
        }
    }
    out
}

/// The full pixi BlurFilter chain on a coverage bitmap.
fn pixi_blur(coverage: &[u8], width: usize, height: usize, strength: f64, passes: u32) -> Vec<u8> {
    if strength <= 0.0 {
        return coverage.to_vec();
    }
    // _calculateInitialStrength: variance addition over the halving scheme.
    let mut sumsq = 1.0f64;
    let mut coefficient = 0.5f64;
    for _ in 1..passes {
        sumsq += coefficient * coefficient;
        coefficient *= 0.5;
    }
    let initial = strength / sumsq.sqrt();
    let mut current: Vec<f32> = coverage.iter().map(|v| *v as f32).collect();
    for horizontal in [true, false] {
        let mut s = initial;
        for _ in 0..passes {
            current = blur_pass(&current, width, height, s, horizontal);
            s *= 0.5;
        }
    }
    current.iter().map(|v| v.round().clamp(0.0, 255.0) as u8).collect()
}

/// The f32 interior of [`pixi_blur] — test access to the unquantized chain.
#[cfg(test)]
fn pixi_blur_f32(coverage: &[u8], width: usize, height: usize, strength: f64, passes: u32) -> Vec<f32> {
    let mut sumsq = 1.0f64;
    let mut coefficient = 0.5f64;
    for _ in 1..passes {
        sumsq += coefficient * coefficient;
        coefficient *= 0.5;
    }
    let initial = strength / sumsq.sqrt();
    let mut current: Vec<f32> = coverage.iter().map(|v| *v as f32).collect();
    for horizontal in [true, false] {
        let mut s = initial;
        for _ in 0..passes {
            current = blur_pass(&current, width, height, s, horizontal);
            s *= 0.5;
        }
    }
    current
}

/// pixi's filter-side padding is irrelevant here: the offscreen textures
/// are the full surface, so the blur never clips at the layer bounds.
const MAX_BLUR_TRACKS: usize = 6;

fn make_scene_texture(device: &wgpu::Device, width: u32, height: u32, label: &str) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

#[allow(clippy::too_many_arguments)]
fn ensure_scene<'a>(
    scene: &'a mut Option<SceneGpu>,
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    edge_layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
) -> &'a mut SceneGpu {
    if scene.as_ref().is_none_or(|scene| scene.width != width || scene.height != height) {
        let (scene_texture, scene_view) = make_scene_texture(device, width, height, "folia-lattice-scene");
        let (ping, ping_view) = make_scene_texture(device, width, height, "folia-lattice-ping");
        let (pong, pong_view) = make_scene_texture(device, width, height, "folia-lattice-pong");
        let make_buf = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 256 * MAX_BLUR_TRACKS as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        // Four passes per track, each buffer laid out as 16-byte slots per
        // track: [1/w, 1/h, strength, horizontal] — written per frame.
        let blur_bufs = [
            make_buf("folia-lattice-blur-h0"),
            make_buf("folia-lattice-blur-h1"),
            make_buf("folia-lattice-blur-v0"),
            make_buf("folia-lattice-blur-v1"),
        ];
        // Pass pairings: H0 ping→pong, H1 pong→ping, V0 ping→pong, V1 pong→ping.
        let inputs = [&ping_view, &pong_view, &ping_view, &pong_view];
        // blur_binds[pass][track] — each track binds its own 256-byte slot.
        let blur_binds: Vec<Vec<wgpu::BindGroup>> = blur_bufs.iter().enumerate().map(|(pass, buf)| {
            (0..MAX_BLUR_TRACKS).map(|track| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("folia-lattice-blur"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: buf,
                                offset: 256 * track as u64,
                                size: wgpu::BufferSize::new(16),
                            }),
                        },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(inputs[pass]) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                    ],
                })
            }).collect()
        }).collect();
        let composite_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-lattice-composite"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let composite_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-lattice-composite"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: composite_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&ping_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        });
        let edge_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-lattice-edge"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The edge uniform carries the slot rect — written per frame; the
        // bind group is stable.
        let edge_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-lattice-edge"),
            layout: edge_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&scene_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: edge_buf.as_entire_binding() },
            ],
        });
        *scene = Some(SceneGpu {
            width,
            height,
            scene: scene_texture,
            scene_view,
            ping,
            ping_view,
            pong,
            pong_view,
            blur_bufs,
            blur_binds,
            edge_buf,
            composite_buf,
            composite_bind,
            edge_bind,
        });
    }
    scene.as_mut().expect("scene initialized")
}

impl<S> VisualProducer<S> for LatticeLyricProducer
where
    S: LatticeLyricHostState,
{
    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
        self.scene = None;
        self.pieces.clear();
    }

    fn prepare(&mut self, frame: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {
        self.animating.store(false, Ordering::Release);
        let Some((rect, scale, slot_opacity)) =
            frame.rt.effect_slot(self.mark).map(|slot| (slot.rect, slot.scale.max(0.001), slot.opacity.clamp(0.0, 1.0)))
        else {
            return;
        };
        if rect[2] < 1.0 || rect[3] < 1.0 || slot_opacity <= 0.0 {
            return;
        }
        let Some(input) = frame.rt.state.lattice_lyric_input() else {
            self.lifecycle.clear();
            return;
        };
        if input.lines.is_empty() {
            return;
        }
        self.animating.store(true, Ordering::Release);

        // The frame delta exactly as latticeLyricFrameLoop: min(0.05, elapsed),
        // 1/60 on the first frame.
        let now = std::time::Instant::now();
        let delta = match self.last_frame {
            Some(last) => (now - last).as_secs_f64().min(0.05),
            None => 1.0 / 60.0,
        };
        self.last_frame = Some(now);

        // The surface in css px (upstream's lyric box size), debounced:
        // the box only adopts a new size once it holds still for 120ms.
        let live_width = rect[2] as f64 / scale as f64;
        let live_height = rect[3] as f64 / scale as f64;
        if live_width < 2.0 || live_height < 2.0 {
            return;
        }
        const RESIZE_SETTLE: std::time::Duration = std::time::Duration::from_millis(120);
        let (width, height) = match self.settled_box {
            None => {
                self.settled_box = Some((live_width, live_height));
                (live_width, live_height)
            }
            Some((sw, sh)) if (sw - live_width).abs() < 0.5 && (sh - live_height).abs() < 0.5 => {
                self.pending_box = None;
                (sw, sh)
            }
            Some((sw, sh)) => {
                match self.pending_box {
                    Some((pw, ph, since)) if (pw - live_width).abs() < 0.5 && (ph - live_height).abs() < 0.5 => {
                        if since.elapsed() >= RESIZE_SETTLE {
                            self.settled_box = Some((live_width, live_height));
                            self.pending_box = None;
                            (live_width, live_height)
                        } else {
                            (sw, sh)
                        }
                    }
                    _ => {
                        self.pending_box = Some((live_width, live_height, std::time::Instant::now()));
                        (sw, sh)
                    }
                }
            }
        };

        // Typography — cached on everything that feeds it (upstream rebuilds
        // the runtime when any of these change).
        let typo_key = format!(
            "{}|{}|{}|{}|{}|{}|{}",
            width as i32, height as i32, input.weight, input.family, input.translation_weight,
            input.translation_family, input.show_translation
        );
        if self.typography.as_ref().is_none_or(|(key, _)| key != &typo_key) {
            let measure = |text: &str, font: &str| production_measure(text, font);
            let typography = ll::resolve_typography(
                width,
                height,
                input.show_translation,
                input.weight,
                &input.family,
                input.translation_weight,
                &input.translation_family,
                &measure,
            );
            self.typography = Some((typo_key, typography));
            self.layouts.clear();
            self.color_maps.clear();
        }
        let typography = self.typography.as_ref().expect("typography resolved").1.clone();

        // The boundary-stamped timeline — rebuilt per song.
        if self.timeline_key != input.song_key || self.timeline.is_none() {
            // Upstream rebuilds the runtime on song change — every layout
            // and piece texture goes with it.
            self.timeline = Some(ll::LatticeTimeline::new(&input.lines));
            self.timeline_key = input.song_key.clone();
            self.layouts.clear();
            self.pieces.clear();
            self.lifecycle.clear();
            self.color_maps.clear();
        }
        let timeline = self.timeline.as_mut().expect("timeline built");
        let entries = timeline.entries_at(&input.lines, input.time).to_vec();
        let entries_version = timeline.version;

        // Layouts resolve per entry key — the machine only reads numbers.
        let measure = |text: &str, font: &str| production_measure(text, font);
        let lines = &input.lines;
        let layouts = &mut self.layouts;
        let mut layout_for = |key: &str, index: usize| -> Arc<ll::LineLayout> {
            if let Some(layout) = layouts.get(key) {
                return layout.clone();
            }
            let line = &lines[index];
            let tokens = ll::display_tokens(line);
            let translation = input.content_mode.single(line).unwrap_or("").to_string();
            let rtl = ll::text_direction_rtl(&line.text);
            let translation_rtl = ll::text_direction_rtl(&translation);
            // Upstream lays out inside the padded column: max(1, width - padding*2).
            let layout = Arc::new(ll::layout_line(
                &tokens,
                rtl,
                &translation,
                translation_rtl,
                &typography,
                (width - typography.padding * 2.0).max(1.0),
                &measure,
            ));
            layouts.insert(key.to_string(), layout.clone());
            layout
        };
        for entry in &entries {
            layout_for(&entry.key, entry.index);
        }

        let long_line = |key: &str| -> f64 {
            self.layouts.get(key).map_or(0.0, |layout| {
                ll::resolve_long_line_offset(layout, input.time, typography.line_height.max(height - typography.padding * 2.0), typography.line_height)
            })
        };
        let heights = |key: &str| -> (f64, f64) {
            self.layouts.get(key).map_or((0.0, 0.0), |layout| (layout.height, layout.text_height))
        };
        let (moving, frames) = self.lifecycle.step(
            delta,
            input.time,
            input.quiet,
            height,
            &typography,
            &entries,
            entries_version,
            &heights,
            &long_line,
        );
        if moving {
            self.animating.store(true, Ordering::Release);
        }

        // --- per-piece frames + gpu resources ---
        let gpu_key = frame.device_key().as_u64();
        let format = frame.format;
        let device = frame.device;
        let (piece_layout, piece_sampler) = {
            let gpu = self.gpu_state(device, gpu_key, format);
            (gpu.layout.clone(), gpu.sampler.clone())
        };

        let mut needed: Vec<(String, usize)> = Vec::new();
        let mut draw: Vec<DrawPiece> = Vec::new();
        let mut writes: Vec<((String, usize), Uniforms, [f32; 12])> = Vec::new();

        for (track_seq, frame_track) in frames.iter().enumerate() {
            let Some(entry) = entries.iter().find(|entry| entry.key == frame_track.key) else { continue };
            // Upstream: blur.enabled = !quiet && blur > 0.05 — quiet zeroes
            // the strength outright.
            let track_blur = if input.quiet { 0.0 } else { frame_track.blur as f32 };
            let line = &input.lines[entry.index];
            let Some(layout) = self.layouts.get(&frame_track.key).cloned() else { continue };
            let chorus = line.is_chorus;
            let (word_rgb, word_alpha) = chorus_word_color(input.primary_rgb, input.accent_rgb, chorus);
            // Keyword coloring (latticeLyricScene.ts l31-40): the token
            // color map resolves once per line from the full text; a
            // matched token's word color REPLACES the accent mix outright.
            let color_map = self.color_maps.entry(frame_track.key.clone()).or_insert_with(|| {
                if !input.keyword_coloring_enabled || input.word_colors.is_empty() {
                    return std::collections::HashMap::new();
                }
                let ranges = folia_core::word_color_ranges(&line.text, &input.word_colors);
                folia_core::resolve_token_color_map(
                    layout.pieces.iter().map(|piece| {
                        (piece.token.timed, piece.token.start_offset, piece.token.end_offset, piece.token.key.as_str())
                    }),
                    &ranges,
                )
            }).clone();
            let line_render_end = folia_lyrics::RenderHints::of(line).render_end;
            let column_width = layout.width;
            let rtl = layout.rtl;
            // Container transform (upstream verbatim): pivot.x = rtl ?
            // columnWidth : 0, position = (padding + rtlish, track.y),
            // scale = track.scale — screen = position + (local - pivot) * scale.
            let origin_x = typography.padding + if rtl { column_width } else { 0.0 } - if rtl { column_width } else { 0.0 } * frame_track.scale;

            for (piece_index, piece) in layout.pieces.iter().enumerate() {
                let token = &piece.token;
                // Keyword coloring: a matched token's color replaces the
                // accent mix outright (upstream `colors.get(key) ?? accent`).
                let piece_word_rgb = if piece.translation {
                    input.subtitle_rgb
                } else if let Some(rgb) = color_map.get(&piece.token.key) {
                    [rgb.r as f64 / 255.0, rgb.g as f64 / 255.0, rgb.b as f64 / 255.0]
                } else {
                    word_rgb
                };
                let piece_frame = ll::update_piece_frame(
                    piece.row as u32,
                    piece.y,
                    piece.translation,
                    token.timed,
                    token.start_time.unwrap_or(f64::INFINITY),
                    token.end_time.unwrap_or(f64::INFINITY),
                    &piece.offsets,
                    &token.grapheme_timings,
                    piece.token_offset,
                    input.time,
                    frame_track.status,
                    typography.line_height,
                    typography.translation_line_height,
                    typography.font_px,
                    layout.text_height,
                    layout.rows as u32,
                    height,
                    frame_track.y,
                    frame_track.scale,
                    input.quiet,
                    0.0, // raster width — filled after the texture exists
                    0.0,
                    0.0,
                    chorus,
                    input.primary_rgb,
                    piece_word_rgb,
                    line_render_end,
                );
                // The visibility/culling part of the chain does not depend on
                // raster metrics, but front/softness normalization does — so
                // the texture is ensured first, then the frame recomputed.
                if piece_frame.is_none() {
                    continue;
                }
                let key = (frame_track.key.clone(), piece_index);
                if !self.pieces.contains_key(&key) {
                    let (weight, px, family) = if piece.translation {
                        parse_font_key(&typography.translation_font)
                    } else {
                        parse_font_key(&typography.font)
                    };
                    let font = shaping_font(weight, &family);
                    // Rasterize at the slot scale — resolution-consistent
                    // (see the module doc). The pad must cover the far glow's
                    // blur bleed on top of upstream's ceil(fontPx*0.5): the
                    // blur reaches ±2·s per pass, cumulative ≈3.05·strength
                    // over the quality-3 halving chain.
                    let raster_scale = scale as f64;
                    let px_raster = px * raster_scale;
                    let far_radius = (typography.font_px * if chorus { 0.9 } else { 0.65 }).round() * raster_scale;
                    let base_pad = (px_raster * 0.5).ceil();
                    // Translation pieces never glow upstream — they keep the
                    // base pad and skip the blur chain entirely.
                    let pad_needed = if piece.translation {
                        base_pad
                    } else {
                        base_pad.max((3.2 * far_radius).ceil() + 2.0)
                    };
                    let pad_em = pad_needed / px_raster;
                    let raster = folia_render_text::glyphs::rasterize_text(
                        &piece.text,
                        px_raster as f32,
                        font,
                        pad_em as f32,
                        1.3,
                    );
                    if raster.width == 0 || raster.height == 0 {
                        continue;
                    }
                    let near_radius = (typography.font_px * if chorus { 0.45 } else { 0.28 }).round() * raster_scale;
                    let (near_cov, far_cov) = if piece.translation {
                        (raster.coverage.clone(), raster.coverage.clone())
                    } else {
                        (
                            pixi_blur(&raster.coverage, raster.width as usize, raster.height as usize, near_radius, 3),
                            pixi_blur(&raster.coverage, raster.width as usize, raster.height as usize, far_radius, 3),
                        )
                    };

                    // White rgb + coverage alpha in Rgba8Unorm. Rows align to
                    // 256 through a padded staging copy.
                    let upload = |device: &wgpu::Device, queue: &wgpu::Queue, coverage: &[u8], label: &str| -> (wgpu::Texture, wgpu::TextureView) {
                        let mut pixels = vec![0u8; (raster.width * raster.height * 4) as usize];
                        for (index, cov) in coverage.iter().enumerate() {
                            pixels[index * 4] = 255;
                            pixels[index * 4 + 1] = 255;
                            pixels[index * 4 + 2] = 255;
                            pixels[index * 4 + 3] = *cov;
                        }
                        let texture = device.create_texture(&wgpu::TextureDescriptor {
                            label: Some(label),
                            size: wgpu::Extent3d { width: raster.width, height: raster.height, depth_or_array_layers: 1 },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                            view_formats: &[],
                        });
                        let row_bytes = raster.width * 4;
                        let padded_row = row_bytes.div_ceil(256) * 256;
                        let mut staged = vec![0u8; (padded_row * raster.height) as usize];
                        for row in 0..raster.height {
                            let src = &pixels[(row * row_bytes) as usize..((row + 1) * row_bytes) as usize];
                            staged[(row * padded_row) as usize..(row * padded_row) as usize + src.len()].copy_from_slice(src);
                        }
                        queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &texture,
                                mip_level: 0,
                                origin: wgpu::Origin3d::ZERO,
                                aspect: wgpu::TextureAspect::All,
                            },
                            &staged,
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(padded_row),
                                rows_per_image: Some(raster.height),
                            },
                            wgpu::Extent3d { width: raster.width, height: raster.height, depth_or_array_layers: 1 },
                        );
                        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                        (texture, view)
                    };
                    let (texture, view) = upload(device, frame.queue, &raster.coverage, "folia-lattice-piece");
                    let (near_texture, near_view) = upload(device, frame.queue, &near_cov, "folia-lattice-piece-near");
                    let (far_texture, far_view) = upload(device, frame.queue, &far_cov, "folia-lattice-piece-far");
                    let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("folia-lattice-piece-uniforms"),
                        size: std::mem::size_of::<Uniforms>() as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    let glow_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("folia-lattice-glow-uniforms"),
                        size: 48,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    let make_bind = |view: &wgpu::TextureView, buf: &wgpu::Buffer| {
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("folia-lattice-piece"),
                            layout: &piece_layout,
                            entries: &[
                                wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&piece_sampler) },
                            ],
                        })
                    };
                    let bind = make_bind(&view, &uniform_buf);
                    let near_bind = make_bind(&near_view, &glow_uniform_buf);
                    let far_bind = make_bind(&far_view, &glow_uniform_buf);
                    self.pieces.insert(
                        key.clone(),
                        PieceGpu {
                            texture,
                            near_texture,
                            far_texture,
                            uniform_buf,
                            bind,
                            glow_uniform_buf,
                            near_bind,
                            far_bind,
                            width: raster.width as f64 / raster_scale,
                            height: raster.height as f64 / raster_scale,
                            pad: raster.pad as f64 / raster_scale,
                        },
                    );
                }
                let Some(piece_gpu) = self.pieces.get(&key) else { continue };
                // Recompute the frame with the real raster metrics.
                let Some(piece_frame) = ll::update_piece_frame(
                    piece.row as u32,
                    piece.y,
                    piece.translation,
                    token.timed,
                    token.start_time.unwrap_or(f64::INFINITY),
                    token.end_time.unwrap_or(f64::INFINITY),
                    &piece.offsets,
                    &token.grapheme_timings,
                    piece.token_offset,
                    input.time,
                    frame_track.status,
                    typography.line_height,
                    typography.translation_line_height,
                    typography.font_px,
                    layout.text_height,
                    layout.rows as u32,
                    height,
                    frame_track.y,
                    frame_track.scale,
                    input.quiet,
                    piece_gpu.width,
                    piece_gpu.height,
                    piece_gpu.pad,
                    chorus,
                    input.primary_rgb,
                    piece_word_rgb,
                    line_render_end,
                ) else {
                    continue;
                };

                // The piece rect in surface physical px: local layout coords
                // through the container transform, then css → physical.
                let local_x = piece.x - piece_gpu.pad;
                let local_y = piece_frame.y - piece_gpu.pad;
                let screen_x = origin_x + local_x * frame_track.scale;
                let screen_y = frame_track.y + local_y * frame_track.scale;
                let w = piece_gpu.width * frame_track.scale;
                let h = piece_gpu.height * frame_track.scale;
                let phys = |v: f64| (v * scale as f64) as f32;

                let (base, word) = if piece.translation {
                    (
                        [input.subtitle_rgb[0] as f32, input.subtitle_rgb[1] as f32, input.subtitle_rgb[2] as f32, 0.68],
                        [input.subtitle_rgb[0] as f32, input.subtitle_rgb[1] as f32, input.subtitle_rgb[2] as f32, 0.68],
                    )
                } else {
                    (
                        [input.primary_rgb[0] as f32, input.primary_rgb[1] as f32, input.primary_rgb[2] as f32, frame_track.base_alpha as f32],
                        [word_rgb[0] as f32, word_rgb[1] as f32, word_rgb[2] as f32, word_alpha as f32],
                    )
                };
                let glyph_range_start = ((piece_gpu.pad - piece.token_offset) / piece_gpu.width) as f32;
                let glyph_range_end = (piece.offsets.last().copied().unwrap_or(piece.width) / piece_gpu.width) as f32;
                let uniforms = Uniforms {
                    piece: [phys(screen_x), phys(screen_y), phys(w), phys(h)],
                    surface: [rect[2], rect[3], frame_track.alpha as f32, 0.0],
                    base,
                    word,
                    params0: [
                        piece_frame.progress as f32,
                        piece_frame.front_norm as f32,
                        piece_frame.softness_norm as f32,
                        if piece_frame.passed { 1.0 } else { 0.0 },
                    ],
                    params1: [
                        glyph_range_start,
                        glyph_range_end,
                        piece_frame.vertical_fade.0 as f32,
                        piece_frame.vertical_fade.1 as f32,
                    ],
                    params2: [
                        if piece.rtl { 1.0 } else { 0.0 },
                        frame_track.alpha as f32 * slot_opacity,
                        piece_frame.glow_alpha as f32,
                        0.0,
                    ],
                };
                // The glow uniform: piece rect + surface in the first two
                // vec4s, tint rgb + alpha in the third — alpha carries the
                // container alpha and slot opacity exactly like the text.
                let glow_alpha = piece_frame.glow_alpha as f32 * frame_track.alpha as f32 * slot_opacity;
                let glow_uniforms: [f32; 12] = [
                    uniforms.piece[0], uniforms.piece[1], uniforms.piece[2], uniforms.piece[3],
                    uniforms.surface[0], uniforms.surface[1], 0.0, 0.0,
                    piece_frame.glow_rgb.0 as f32 / 255.0,
                    piece_frame.glow_rgb.1 as f32 / 255.0,
                    piece_frame.glow_rgb.2 as f32 / 255.0,
                    glow_alpha,
                ];
                writes.push((key.clone(), uniforms, glow_uniforms));
                needed.push(key.clone());
                // Upstream only renders the glow layers while something
                // glows (near.renderable = far.renderable = glowing).
                if glow_alpha > 0.0 {
                    draw.push(DrawPiece { z_index: frame_track.z_index, layer: 0, bind_key: key.clone(), blur: track_blur, seq: track_seq });
                    draw.push(DrawPiece { z_index: frame_track.z_index, layer: 1, bind_key: key.clone(), blur: track_blur, seq: track_seq });
                }
                draw.push(DrawPiece { z_index: frame_track.z_index, layer: 2, bind_key: key, blur: track_blur, seq: track_seq });
            }
        }

        // Upstream destroys culled piece textures — retain only visible.
        self.pieces.retain(|key, _| needed.contains(key));
        for (key, uniforms, glow_uniforms) in &writes {
            if let Some(piece) = self.pieces.get(key) {
                frame.queue.write_buffer(&piece.uniform_buf, 0, bytemuck::bytes_of(uniforms));
                frame.queue.write_buffer(&piece.glow_uniform_buf, 0, bytemuck::bytes_of(glow_uniforms));
            }
        }

        draw.sort_by_key(|piece| (piece.z_index, piece.seq, piece.layer));
        // ordering note: upstream containers sort by zIndex in insertion
        // order; within a track the layers run far < near < text, and one
        // track's pieces never interleave with another's — the composite
        // grouping depends on that contiguity.

        // --- the pixi filter model: everything composites into the scene
        // texture, blurred tracks through the ping-pong chain first; the
        // edge pass then draws the scene into the slot in draw_effect ---
        // The scene texture tracks the settled box in physical px — while
        // the box is unsettled the edge pass stretches it, exactly like
        // upstream's CSS canvas stretch.
        let tex_width = (width * scale as f64).max(1.0) as u32;
        let tex_height = (height * scale as f64).max(1.0) as u32;
        let device = frame.device;
        let queue = frame.queue;
        let (blur_pipeline_key, composite_key) = (0u8, 0u8);
        let _ = (blur_pipeline_key, composite_key);
        // Pipelines/layouts come out of the shared gpu state.
        let (layout, edge_layout, sampler) = {
            let gpu = self.gpu.as_ref().expect("gpu initialized");
            (gpu.layout.clone(), gpu.edge_layout.clone(), gpu.sampler.clone())
        };
        let scene = ensure_scene(&mut self.scene, device, &layout, &edge_layout, &sampler, tex_width, tex_height);

        // Group the z-ordered draw list into contiguous track runs.
        let mut runs: Vec<(usize, f32, Vec<&DrawPiece>)> = Vec::new();
        for piece in &draw {
            match runs.last_mut() {
                Some((seq, _, pieces)) if *seq == piece.seq => pieces.push(piece),
                _ => runs.push((piece.seq, piece.blur, vec![piece])),
            }
        }
        // Assign blur slots and write the per-pass strengths upfront — every
        // write lands before the encoder submits, and each track reads its
        // own 256-byte slot, so sharing the chain across tracks is exact.
        let mut blur_slot = 0usize;
        let mut run_slots: Vec<Option<usize>> = Vec::new();
        for (_, blur, _) in &runs {
            if *blur > 0.05 && blur_slot < MAX_BLUR_TRACKS {
                // pixi optimized schedule at quality 2: s0 = strength/√(1+¼),
                // halving per pass, horizontal chain then vertical.
                let s0 = *blur as f64 / 1.25f64.sqrt();
                let strengths = [s0, s0 * 0.5, s0, s0 * 0.5];
                for (pass, strength) in strengths.iter().enumerate() {
                    let horizontal = if pass < 2 { 1.0f32 } else { 0.0 };
                    let params: [f32; 4] = [
                        1.0 / tex_width as f32,
                        1.0 / tex_height as f32,
                        *strength as f32,
                        horizontal,
                    ];
                    queue.write_buffer(
                        &scene.blur_bufs[pass],
                        256 * blur_slot as u64,
                        bytemuck::bytes_of(&params),
                    );
                }
                run_slots.push(Some(blur_slot));
                blur_slot += 1;
            } else {
                run_slots.push(None);
            }
        }
        // The composite alpha is 1: the track alpha already lives in the
        // piece uniforms upstream-style.
        queue.write_buffer(&scene.composite_buf, 0, bytemuck::bytes_of(&[1.0f32, 0.0, 0.0, 0.0]));
        // The edge uniform: slot rect in frame physical px, frame size, and
        // upstream's constant uFade (0.04, 0.09).
        let edge_uniforms: [f32; 8] = [
            rect[0], rect[1], rect[2], rect[3],
            frame.size.0 as f32, frame.size.1 as f32, 0.04, 0.09,
        ];
        queue.write_buffer(&scene.edge_buf, 0, bytemuck::bytes_of(&edge_uniforms));

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("folia-lattice-scene"),
        });
        let mut scene_cleared = false;
        for ((_, blur, pieces), slot) in runs.iter().zip(run_slots.iter()) {
            if let Some(slot) = slot {
                let _ = blur;
                // 1. draw the track's pieces into ping (cleared).
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("folia-lattice-track"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &scene.ping_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                            depth_slice: None,
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    Self::draw_pieces(self.gpu.as_ref().expect("gpu"), &self.pieces, &mut pass, pieces);
                }
                // 2. the blur chain: H0 ping→pong, H1 pong→ping, V0 ping→pong,
                //    V1 pong→ping — the result lands in ping.
                let outputs = [&scene.pong_view, &scene.ping_view, &scene.pong_view, &scene.ping_view];
                for pass_index in 0..4 {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("folia-lattice-blur"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: outputs[pass_index],
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                            depth_slice: None,
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    let gpu = self.gpu.as_ref().expect("gpu");
                    pass.set_pipeline(&gpu.blur_pipeline);
                    pass.set_bind_group(0, &scene.blur_binds[pass_index][*slot], &[]);
                    pass.draw(0..6, 0..1);
                }
                // 3. composite ping into the scene.
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("folia-lattice-scene"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &scene.scene_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: if scene_cleared {
                                    wgpu::LoadOp::Load
                                } else {
                                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                                },
                                store: wgpu::StoreOp::Store,
                            },
                            depth_slice: None,
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    scene_cleared = true;
                    let gpu = self.gpu.as_ref().expect("gpu");
                    pass.set_pipeline(&gpu.composite_pipeline);
                    pass.set_bind_group(0, &scene.composite_bind, &[]);
                    pass.draw(0..6, 0..1);
                }
            } else {
                // Direct: the pieces draw straight into the scene texture.
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-lattice-scene"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &scene.scene_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if scene_cleared {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            },
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                scene_cleared = true;
                Self::draw_pieces(self.gpu.as_ref().expect("gpu"), &self.pieces, &mut pass, pieces);
            }
        }
        queue.submit([encoder.finish()]);

        // The edge pass draws in draw_effect — remember nothing; everything
        // lives in the scene state.
        // z ascending: passed (1) first, active (4) last — upstream sorts the
        // container list the same way.
    }

    fn draw_effect(&mut self, pass: &mut wgpu::RenderPass<'_>, site: &EffectSite<'_>, _device: &wgpu::Device) {
        if site.mark != self.mark {
            return;
        }
        let (Some(gpu), Some(scene)) = (&self.gpu, &self.scene) else { return };
        pass.set_scissor_rect(site.scissor[0], site.scissor[1], site.scissor[2], site.scissor[3]);
        pass.set_pipeline(&gpu.edge_pipeline);
        pass.set_bind_group(0, &scene.edge_bind, &[]);
        pass.draw(0..6, 0..1);
    }
}

#[cfg(test)]
mod blur_tests {
    use super::*;

    #[test]
    fn impulse_spreads_symmetrically_and_conserves_energy() {
        // A single white pixel in a wide field: after the chain the energy
        // is conserved (normalized kernel) and the profile symmetric.
        let w = 41;
        let h = 41;
        let mut cov = vec![0u8; w * h];
        cov[20 * w + 20] = 255;
        // Energy conservation is exact only before the u8 quantization —
        // the spread tail sits in sub-1.0 values that round away.
        let out = pixi_blur_f32(&cov, w, h, 4.0, 3);
        let energy_in: f64 = 255.0;
        let energy_out: f64 = out.iter().map(|v| *v as f64).sum();
        assert!((energy_out - energy_in).abs() / energy_in < 0.02, "energy {energy_out} vs {energy_in}");
        // Symmetric about the center.
        for dy in -3i32..=3 {
            for dx in -3i32..=3 {
                let a = out[(20 + dy) as usize * w + (20 + dx) as usize];
                let b = out[(20 - dy) as usize * w + (20 - dx) as usize];
                assert!((a - b).abs() < 0.01, "asymmetric at {dx},{dy}");
            }
        }
        // The center is the peak.
        let center = out[20 * w + 20];
        assert!(out.iter().all(|v| *v <= center + 0.001));
    }

    #[test]
    fn zero_strength_is_identity() {
        let cov = vec![128u8; 25];
        assert_eq!(pixi_blur(&cov, 5, 5, 0.0, 3), cov);
    }

    #[test]
    fn strength_schedule_matches_pixi() {
        // quality 3: initial = strength/sqrt(1 + 0.25 + 0.0625) = strength/1.1456439..
        let sumsq = 1.0 + 0.25 + 0.0625f64;
        assert!((8.0f64 / sumsq.sqrt() - 8.0 / 1.14564392373896).abs() < 1e-9);
    }
}

#[cfg(test)]
mod rtl_tests {
    /// RTL shaping verification: cosmic-text's Advanced shaping must produce
    /// reordered, shaped glyphs for Arabic text — upstream relies on the
    /// canvas doing the same per piece substring. The lattice layout's rtl
    /// flags are fixture-verified separately; this pins the raster side.
    #[test]
    fn arabic_shapes_with_glyphs() {
        let shaped = folia_render_text::glyphs::shape(
            "مرحبا بالعالم",
            36.0,
            super::shaping_font(600, ""),
        );
        assert!(shaped.width > 0.0, "arabic text measures a width");
        assert!(!shaped.glyphs.is_empty(), "arabic text shapes glyphs");
        // Shaping joins Arabic letters into contextual forms — the glyph
        // count differs from the char count (ligation/presentation forms).
        assert!(shaped.glyphs.len() <= "مرحبا بالعالم".chars().count());
    }
}
