//! The cinema post pipeline's passes, translated from Electron `cinemaPost.ts` GLSL to
//! WGSL: down-sample (with circle-of-confusion from depth), 9-tap Gaussian blur, and the
//! final composite (depth of field, bloom, beam volume, vignette, film grain).
//!
//! Structural notes for the wgpu port (the original is WebGL/three.js):
//! - The original renders the hall into a 4x multisampled 8-bit target and samples its
//!   depth through a DepthTexture (three.js resolves MSAA depth internally). wgpu cannot
//!   sample a multisampled depth buffer: the port renders the hall's depth a second time
//!   into a single-sample depth target (a cheap depth-only pass), or resolves depth with a
//!   small shader. Either way the sampled values are identical — the adaptation is structural.
//! - Blur chains are half-float, the main target is 8-bit, exactly as the original
//!   (`r16float`/`rgba16float` where the original uses HalfFloatType).
//! - Alpha is coverage and the composite outputs premultiplied colour, so nothing of the
//!   hall is drawn over the user's screen picture (alpha 0 hole).

/// `COC_GLSL` in WGSL: how far out of focus the surface at uv is (0 sharp .. 1 fully soft).
/// Depth arrives as a sampled texture; the inverse projection reconstructs view distance.
pub const COC_WGSL: &str = "\
fn cocAt(uv: vec2f, depth_tex: texture_2d<f32>, samp: sampler, inv_proj: mat4x4f, focus: f32, aperture: f32) -> f32 {
    // WebGPU clip z is already [0,1] (WebGL needed * 2 - 1); matrices are built for it.
    let view = inv_proj * vec4f(uv * 2.0 - 1.0, textureSample(depth_tex, samp, uv).r, 1.0);
    let dist = length(view.xyz / view.w);
    return clamp(aperture * (focus / max(dist, 0.05) - 1.0), 0.0, 1.0);
}
";

/// Fullscreen triangle vertex shader shared by every pass (QUAD_VERTEX). The original
/// uses a 3-vertex oversized triangle; same here.
pub const QUAD_VERTEX_WGSL: &str = "\
struct QuadVary {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn quad_vs(@builtin(vertex_index) index: u32) -> QuadVary {
    // The oversized triangle: positions (-1,-1), (3,-1), (-1,3) in clip space.
    var positions = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let p = positions[index];
    var out: QuadVary;
    out.uv = p * 0.5 + 0.5;
    out.clip = vec4f(p, 0.0, 1.0);
    return out;
}
";

/// `DOWN_FRAGMENT` in WGSL: a 2x box down-sample from four bilinear taps. With `bright`,
/// only what is brighter than the knee stays; with `from_depth` (the first step down from
/// the hall) alpha becomes the blur amount, from the depth.
pub const DOWN_WGSL: &str = "\
struct DownFrame {
    texel_bright: vec4f,
    focus_aperture: vec4f,
    inv_proj: mat4x4f,
}
@group(0) @binding(0) var<uniform> frame: DownFrame;
@group(0) @binding(1) var source_tex: texture_2d<f32>;
@group(0) @binding(2) var depth_tex: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

@fragment
fn down_fs(in: QuadVary) -> @location(0) vec4f {
    let uTexel = frame.texel_bright.xy;
    let uBright = frame.texel_bright.z;
    let uFromDepth = frame.texel_bright.w;
    let uFocus = frame.focus_aperture.x;
    let uAperture = frame.focus_aperture.y;
    let vUv = in.uv;

    var c = textureSample(source_tex, samp, vUv + uTexel * vec2f(-0.5, -0.5))
        + textureSample(source_tex, samp, vUv + uTexel * vec2f(0.5, -0.5))
        + textureSample(source_tex, samp, vUv + uTexel * vec2f(-0.5, 0.5))
        + textureSample(source_tex, samp, vUv + uTexel * vec2f(0.5, 0.5));
    c *= 0.25;
    if (uFromDepth > 0.5) {
        c.a = 0.25 * (cocAt(vUv + uTexel * vec2f(-0.5, -0.5), depth_tex, samp, frame.inv_proj, uFocus, uAperture)
            + cocAt(vUv + uTexel * vec2f(0.5, -0.5), depth_tex, samp, frame.inv_proj, uFocus, uAperture)
            + cocAt(vUv + uTexel * vec2f(-0.5, 0.5), depth_tex, samp, frame.inv_proj, uFocus, uAperture)
            + cocAt(vUv + uTexel * vec2f(0.5, 0.5), depth_tex, samp, frame.inv_proj, uFocus, uAperture));
    }
    if (uBright > 0.5) {
        let l = max(c.r, max(c.g, c.b));
        let k = smoothstep(0.55, 1.0, l);
        c = vec4f(c.rgb * k * k, 1.0);
    }
    return c;
}
";

/// `BLUR_FRAGMENT` in WGSL: a 9-tap Gaussian along one direction; alpha (the blur amount)
/// is blurred too, so a near object's blur reaches over the sharp things around it.
pub const BLUR_WGSL: &str = "\
struct BlurFrame {
    step: vec4f,
}
@group(0) @binding(0) var<uniform> frame: BlurFrame;
@group(0) @binding(1) var source_tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

@fragment
fn blur_fs(in: QuadVary) -> @location(0) vec4f {
    let uStep = frame.step.xy;
    let vUv = in.uv;
    var c = textureSample(source_tex, samp, vUv) * 0.2042;
    c += (textureSample(source_tex, samp, vUv + uStep) + textureSample(source_tex, samp, vUv - uStep)) * 0.1802;
    c += (textureSample(source_tex, samp, vUv + uStep * 2.0) + textureSample(source_tex, samp, vUv - uStep * 2.0)) * 0.1238;
    c += (textureSample(source_tex, samp, vUv + uStep * 3.0) + textureSample(source_tex, samp, vUv - uStep * 3.0)) * 0.0663;
    c += (textureSample(source_tex, samp, vUv + uStep * 4.0) + textureSample(source_tex, samp, vUv - uStep * 4.0)) * 0.0276;
    return c;
}
";

/// `COMPOSITE_FRAGMENT` in WGSL: depth of field from the blur chain, bloom with a gentle
/// shoulder, the beam volume added, vignette, film grain, premultiplied coverage output.
pub const COMPOSITE_WGSL: &str = "\
struct CompositeFrame {
    resolution: vec4f,
    params0: vec4f,
    focus_aperture: vec4f,
    inv_proj: mat4x4f,
}
@group(0) @binding(0) var<uniform> frame: CompositeFrame;
@group(0) @binding(1) var sharp_tex: texture_2d<f32>;
@group(0) @binding(2) var soft_tex: texture_2d<f32>;
@group(0) @binding(3) var softer_tex: texture_2d<f32>;
@group(0) @binding(4) var bloom_tex: texture_2d<f32>;
@group(0) @binding(5) var volume_tex: texture_2d<f32>;
@group(0) @binding(6) var depth_tex: texture_2d<f32>;
@group(0) @binding(7) var samp: sampler;

@fragment
fn composite_fs(in: QuadVary) -> @location(0) vec4f {
    let uResolution = frame.resolution.xy;
    let uTime = frame.params0.x;
    let uGrain = frame.params0.y;
    let uVignette = frame.params0.z;
    let uBloomGain = frame.params0.w;
    let uFocus = frame.focus_aperture.x;
    let uAperture = frame.focus_aperture.y;
    let vUv = in.uv;

    let sharp = textureSample(sharp_tex, samp, vUv);
    let soft = textureSample(soft_tex, samp, vUv);
    let softer = textureSample(softer_tex, samp, vUv);
    // Out of focus: the pixel's own blur, or the blur of a near thing spreading over it.
    let cover = sharp.a;
    let coc = max(cocAt(vUv, depth_tex, samp, frame.inv_proj, uFocus, uAperture), max(soft.a, softer.a * 0.9));
    var c = mix(sharp.rgb, soft.rgb, vec3f(smoothstep(0.02, 0.3, coc)));
    c = mix(c, softer.rgb, vec3f(smoothstep(0.3, 0.85, coc)));
    // Bloom: added light, so it never darkens; a gentle shoulder keeps the brightest parts from clipping flat.
    let bt = 0.5 / uResolution * 4.0;
    let bloom = (textureSample(bloom_tex, samp, vUv + vec2f(bt.x, bt.y)) + textureSample(bloom_tex, samp, vUv - vec2f(bt.x, bt.y))
        + textureSample(bloom_tex, samp, vUv + vec2f(bt.x, -bt.y)) + textureSample(bloom_tex, samp, vUv - vec2f(bt.x, -bt.y))).rgb * 0.25 * uBloomGain;
    c = c + bloom * (vec3f(1.0) - c * 0.5);
    // The light in the air (the projector's beam), already stopped at whatever the eye sees first.
    c += textureSample(volume_tex, samp, vUv).rgb;
    var q = vUv - 0.5;
    q.x *= uResolution.x / uResolution.y;
    let vignette = 1.0 - uVignette * smoothstep(0.3, 1.15, length(q));
    c *= vignette;
    // Grain on a 1.5-pixel cell, weaker in the highlights as on film.
    let g = hash12(floor(in.clip.xy / 1.5) + fract(uTime * 7.13) * 917.0) - 0.5;
    c += g * uGrain * (0.35 + 0.65 * (vec3f(1.0) - c)) * cover;
    // Premultiplied, and no colour beyond the coverage: the beam, the dust, the bloom and the blur add
    // nothing over the user's picture, which shows exactly as on the player page.
    return vec4f(min(c, vec3f(cover)), cover);
}
";

fn hash12_wgsl() -> &'static str {
    // The composite carries its own hash12 (the post passes do not include COMMON_GLSL).
    "\
fn hash12(p: vec2f) -> f32 {
    var p3 = fract(vec3f(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}
"
}

/// Pass assemblies: quad vertex + helpers + body, mirroring the GLSL composition.
pub fn down_shader() -> String {
    format!("{}{}{}", QUAD_VERTEX_WGSL, COC_WGSL, DOWN_WGSL)
}

pub fn blur_shader() -> String {
    format!("{}{}", QUAD_VERTEX_WGSL, BLUR_WGSL)
}

pub fn composite_shader() -> String {
    format!("{}{}{}{}", QUAD_VERTEX_WGSL, COC_WGSL, hash12_wgsl(), COMPOSITE_WGSL)
}

/// Target layout of the post chain, as plain data the runtime provisions:
/// `(name, size divisor, format, sample count)`.
pub const POST_TARGETS: &[(&str, u32, &str, u32)] = &[
    ("main", 1, "rgba8", 4),
    ("half-a", 2, "rgba16f", 1),
    ("half-b", 2, "rgba16f", 1),
    ("quarter-a", 4, "rgba16f", 1),
    ("quarter-b", 4, "rgba16f", 1),
    ("bloom-a", 4, "rgba16f", 1),
    ("bloom-b", 4, "rgba16f", 1),
    ("air", 2, "rgba16f", 1),
];

/// The pass order of one frame, mirroring render() in cinemaPost.ts. Data, not code, so
/// the runtime glue is a mechanical interpretation and the order is reviewable here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PostStep {
    /// The hall into the multisampled main target (scene render).
    Hall,
    /// The beam volume into `air` at half size, from the hall's depth.
    Volume,
    /// down(main → half-a), not bright, alpha = CoC.
    DownMainToHalf,
    /// down(half-a → bloom-a), bright pass.
    DownHalfToBloom,
    /// blurPair(half, spread 1.4).
    BlurHalf,
    /// down(half-a → quarter-a).
    DownHalfToQuarter,
    /// blurPair(quarter, spread 1.6).
    BlurQuarter,
    /// blurPair(bloom, spread 1.5).
    BlurBloomTight,
    /// blurPair(bloom, spread 3.2).
    BlurBloomWide,
    /// composite(→ canvas).
    Composite,
}

pub const POST_FRAME_STEPS: &[PostStep] = &[
    PostStep::Hall,
    PostStep::Volume,
    PostStep::DownMainToHalf,
    PostStep::DownHalfToBloom,
    PostStep::BlurHalf,
    PostStep::DownHalfToQuarter,
    PostStep::BlurQuarter,
    PostStep::BlurBloomTight,
    PostStep::BlurBloomWide,
    PostStep::Composite,
];

/// Blur-pair tap spreads, exactly the values render() passes.
pub const BLUR_SPREAD_HALF: f64 = 1.4;
pub const BLUR_SPREAD_QUARTER: f64 = 1.6;
pub const BLUR_SPREAD_BLOOM_TIGHT: f64 = 1.5;
pub const BLUR_SPREAD_BLOOM_WIDE: f64 = 3.2;
