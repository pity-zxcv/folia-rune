//! The scene-surface warp: lyric/background content projectively composited
//! onto the cinema screen — the port of upstream's `surfaceQuad.ts` homography
//! plus the host's CSS-matrix3d placement (SceneHost.tsx placeSurfaces).
//!
//! ## Upstream truth
//!
//! The cinema's screen is not a textured quad: the screen shader leaves a
//! transparent hole ("the picture is the user's, in a box under the canvas").
//! Upstream lays a DOM box of `windowWidth × windowWidth/screenAspect` over
//! the hole with a projective CSS transform whose corner coordinates are the
//! quad the scene publishes as *w-multiplied* surface pixels (definition.ts
//! ScreenPoint: the on-screen point is `(x/w, y/w)`).
//!
//! The GPU equivalent needs no matrix solve: the box corners map exactly to
//! the quad corners (TL,TR,BR,BL), so rasterizing the quad directly with
//! clip positions `(x·2/W − w,  w − y·2/H, 0, w)` reproduces the same
//! projective interpolation — the hardware's perspective-correct varying
//! interpolation across clip-space `w` IS the planar homography.
//!
//! ## Sharing
//!
//! [`SurfaceShared`] is the cross-producer channel: the cinema producer
//! publishes the quad every frame (in *window device pixels* — the projection
//! scales linearly, so the render-target resolution must not leak in) and the
//! app state writes `active` when the scene is selected. Content producers
//! (backgrounds, visualizer, karaoke) read both in `prepare`: inactive renders
//! the normal full-window slot; active-with-quad renders the surface-sized
//! target and warps in `draw_effect`; active-without-quad (shutter closed)
//! paints nothing, mirroring upstream's `visibility: hidden`.
//!
//! Because painter order places the warped content *before* the cinema hall,
//! producers read the quad the cinema published last frame — a one-frame lag
//! on a nearly-static camera, documented as accepted divergence (upstream is
//! same-frame because the browser composes after all layout).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::wgpu;

/// Cross-producer state for the scene surface.
#[derive(Default)]
pub struct SurfaceShared {
    /// The screen quad as w-multiplied window device pixels, corners
    /// TL,TR,BR,BL — `None` hides the surface (shutter closed, or no cinema
    /// frame published yet).
    pub quad: Mutex<Option<[(f64, f64, f64); 4]>>,
    /// The cinema scene is selected — content renders surface-sized even
    /// while the quad is momentarily hidden.
    pub active: AtomicBool,
}

impl SurfaceShared {
    pub fn quad(&self) -> Option<[(f64, f64, f64); 4]> {
        self.quad.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    pub fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}

/// The uniform block shared by the rect blit and the warp: the first 32 bytes
/// are the classic blit's `rect`+`dims`; the warp reads the whole 112.
/// Layout: rect(16) dims(16) corners(4×16) — one buffer serves both shaders.
pub const WARP_UNIFORM_SIZE: u64 = 112;

pub const WARP_WGSL: &str = r#"
struct Warp {
    rect: vec4<f32>,
    dims: vec4<f32>,
    // TL, TR, BR, BL as (x·w, y·w, w, 0) in window device pixels.
    corners: array<vec4<f32>, 4>,
};
@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var s_src: sampler;
@group(0) @binding(2) var<uniform> u: Warp;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[i];
    // Box corner to quad corner: (0,0)=TL  (1,0)=TR  (1,1)=BR  (0,1)=BL.
    var qi = 0u;
    if (c.x > 0.5 && c.y < 0.5) { qi = 1u; }
    if (c.x > 0.5 && c.y > 0.5) { qi = 2u; }
    if (c.x < 0.5 && c.y > 0.5) { qi = 3u; }
    let q = u.corners[qi];
    // q.xy are w-multiplied device pixels; the perspective divide the hardware
    // applies reproduces the homography exactly.
    let cx = q.x * 2.0 / u.dims.x - q.z;
    let cy = q.z - q.y * 2.0 / u.dims.y;
    var out: VsOut;
    out.pos = vec4<f32>(cx, cy, 0.0, q.z);
    out.uv = c;
    return out;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(t_src, s_src, in.uv) * u.dims.z;
}
"#;

/// Warp pipelines keyed by target format, mirroring the rect blit's cache.
/// The bind group layout is the shared one (texture, sampler, uniform) — the
/// same bind group serves both blit variants.
#[derive(Default)]
pub struct WarpGpu {
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

impl WarpGpu {
    pub fn pipeline(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> &wgpu::RenderPipeline {
        self.pipelines.entry(format).or_insert_with_key(|format| {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("folia-surface-warp"),
                source: wgpu::ShaderSource::Wgsl(WARP_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("folia-surface-warp-layout"),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("folia-surface-warp"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: *format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

/// Writes the 112-byte shared uniform: the classic blit fields plus the warp
/// corners. Producers write once per frame; the blit path reads only the
/// first 32 bytes.
pub fn write_warp_uniform(
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    rect: [f32; 4],
    frame_size: (u32, u32),
    opacity: f32,
    quad: Option<[(f64, f64, f64); 4]>,
) {
    let mut data = [0f32; 28];
    data[0..4].copy_from_slice(&rect);
    data[4] = frame_size.0 as f32;
    data[5] = frame_size.1 as f32;
    data[6] = opacity;
    if let Some(quad) = quad {
        for (i, (x, y, w)) in quad.iter().enumerate() {
            data[8 + i * 4] = *x as f32;
            data[8 + i * 4 + 1] = *y as f32;
            data[8 + i * 4 + 2] = *w as f32;
        }
    }
    queue.write_buffer(buffer, 0, bytemuck::bytes_of(&data));
}

/// The cinema screen's aspect (14 × 7.57 — cinemaLayout.ts SCREEN).
pub const SCREEN_ASPECT: f64 = 14.0 / 7.57;

/// The surface content size in device pixels: the upstream box is the window's
/// logical width by `width / aspect`; in device pixels the scale cancels, so
/// the width is simply the frame's.
pub fn surface_size(frame_width: u32) -> [u32; 2] {
    let width = frame_width.max(1);
    [width, (width as f64 / SCREEN_ASPECT).round().max(1.0) as u32]
}

#[cfg(test)]
mod tests {
    /// The vertex shader's clip math, mirrored exactly: box corner `c` (unit
    /// square) with quad corner `q` (x·w, y·w, w) over frame (W, H) — returns
    /// the post-divide screen pixel the hardware rasterizes at that corner.
    fn shader_screen_pixel(c: (f64, f64), q: (f64, f64, f64), frame: (f64, f64)) -> (f64, f64) {
        let cx = q.0 * 2.0 / frame.0 - q.2;
        let cy = q.2 - q.1 * 2.0 / frame.1;
        let w = q.2;
        let ndc_x = cx / w;
        let ndc_y = cy / w;
        let _ = c; // the corner selects q; the formula itself is corner-independent
        ((ndc_x + 1.0) / 2.0 * frame.0, (1.0 - ndc_y) / 2.0 * frame.1)
    }

    /// Upstream surfaceQuad.ts fast-path matrix (verbatim port) applied to a
    /// box point — returns the screen pixel after the homogeneous divide.
    fn upstream_matrix_pixel(box_pt: (f64, f64), box_size: (f64, f64), quad: [(f64, f64, f64); 4]) -> (f64, f64) {
        let (width, height) = box_size;
        let [p0, p1, _p2, p3] = quad;
        let (w0, w1, _, w3) = (p0.2, p1.2, p2_placeholder(), p3.2);
        fn p2_placeholder() -> f64 { 0.0 } // upstream never reads p2 — retained for tuple shape
        let h = [
            (p1.0 - p0.0) / width, (p3.0 - p0.0) / height, p0.0,
            (p1.1 - p0.1) / width, (p3.1 - p0.1) / height, p0.1,
            (w1 - w0) / width, (w3 - w0) / height, w0,
        ];
        let (bx, by) = box_pt;
        let x = h[0] * bx + h[1] * by + h[2];
        let y = h[3] * bx + h[4] * by + h[5];
        let w = h[6] * bx + h[7] * by + h[8];
        (x / w, y / w)
    }

    /// A plausible skewed cinema quad: w-multiplied device pixels satisfying
    /// the planar parallelogram constraint h2 = h1 + h3 - h0.
    fn sample_quad() -> [(f64, f64, f64); 4] {
        let p0 = (300.0, 200.0, 1.00);
        let p1 = (1620.0, 260.0, 1.10);
        let p3 = (330.0, 900.0, 0.95);
        let p2 = (p1.0 + p3.0 - p0.0, p1.1 + p3.1 - p0.1, p1.2 + p3.2 - p0.2);
        [p0, p1, p2, p3]
    }

    #[test]
    fn box_corners_land_on_quad_corners_exactly() {
        let frame = (1920.0, 1080.0);
        let quad = sample_quad();
        // The shader's corner mapping: (0,0)=TL=q0 (1,0)=TR=q1 (1,1)=BR=q2 (0,1)=BL=q3.
        let corners = [((0.0, 0.0), 0), ((1.0, 0.0), 1), ((1.0, 1.0), 2), ((0.0, 1.0), 3)];
        for (c, qi) in corners {
            let q = quad[qi];
            let (sx, sy) = shader_screen_pixel(c, q, frame);
            assert!((sx - q.0 / q.2).abs() < 1e-6, "corner {qi}: x {} != {}", sx, q.0 / q.2);
            assert!((sy - q.1 / q.2).abs() < 1e-6, "corner {qi}: y {} != {}", sy, q.1 / q.2);
        }
    }

    #[test]
    fn upstream_matrix_and_shader_agree_at_corners_and_center() {
        // Units are scale-invariant on both sides (both linear in pixels), so
        // one frame size serves both the CSS-space matrix and the device-space shader.
        let frame = (1920.0, 1080.0);
        let quad = sample_quad();
        // The surface box in the same units (surface_size: width x width/aspect).
        let box_size = (frame.0, frame.0 / super::SCREEN_ASPECT);
        for (bx, by) in [(0.0, 0.0), (box_size.0, 0.0), (box_size.0, box_size.1), (0.0, box_size.1), (box_size.0 / 2.0, box_size.1 / 2.0), (box_size.0 * 0.31, box_size.1 * 0.77)] {
            let (ux, uy) = upstream_matrix_pixel((bx, by), box_size, quad);
            // The shader evaluation for a non-corner point is the homogeneous
            // bilinear interpolant of the corner triples — algebraically the
            // same projective map once the parallelogram constraint holds
            // (proven in the audit doc); evaluated here exactly as the
            // hardware rasterizes it: interpolate (x, y, w) linearly in the
            // box, then divide.
            let t = bx / box_size.0;
            let u = by / box_size.1;
            let mut x = 0.0;
            let mut y = 0.0;
            let mut w = 0.0;
            let weights = [(1.0 - t) * (1.0 - u), t * (1.0 - u), t * u, (1.0 - t) * u];
            for (qi, weight) in weights.iter().enumerate() {
                let q = quad[qi];
                x += weight * q.0;
                y += weight * q.1;
                w += weight * q.2;
            }
            let sx = x / w;
            let sy = y / w;
            assert!((sx - ux).abs() < 1e-6, "box ({bx},{by}): shader x {sx} != upstream {ux}");
            assert!((sy - uy).abs() < 1e-6, "box ({bx},{by}): shader y {sy} != upstream {uy}");
        }
    }

    #[test]
    fn surface_size_matches_upstream_box_aspect() {
        let [w, h] = super::surface_size(1920);
        assert_eq!(w, 1920);
        assert!((h as f64 - 1920.0 / (14.0 / 7.57)).abs() < 1.0);
    }
}
