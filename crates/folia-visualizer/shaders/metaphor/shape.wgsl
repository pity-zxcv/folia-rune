// Metaphor shape pass (port of METAPHOR_SHAPE_VERTEX/FRAGMENT): metaballs, rings and the line
// art's bars, arcs and waves. Additive into the ink field. Strokes share one world displacement
// field so joints never tear; the finest layer is static paper roughness.

struct Uniforms {
    view_proj: mat4x4f,
    // x time, y wobble
    timing: vec4f,
    accent: vec4f,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexIn {
    @location(0) corner: vec2f,
    // Instance data, stride ten: position, scale, rotation, mix, shape, param.
    @location(1) i_pos: vec2f,
    @location(2) i_scale: vec2f,
    @location(3) i_rot: f32,
    @location(4) i_mix: vec3f,
    @location(5) i_shape: f32,
    @location(6) i_param: f32,
};

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) local: vec2f,
    @location(1) world: vec2f,
    @location(2) turn: vec2f,
    @location(3) mix: vec3f,
    @location(4) shape: f32,
    @location(5) param: f32,
    @location(6) scale: vec2f,
};

// Extra margin around each cell in world units: room for the shake and the strokes' tone fringe.
const MARGIN: f32 = 0.2;

@vertex
fn vs_main(input: VertexIn) -> VertexOut {
    // The arc's cell is square: sy is the weight multiplier, not a half-axis.
    var scale = input.i_scale;
    if input.i_shape > 2.5 && input.i_shape < 3.5 {
        scale = vec2f(input.i_scale.x);
    }
    let local = input.corner * (scale + MARGIN);
    let c = cos(input.i_rot);
    let s = sin(input.i_rot);
    let o = vec2f(local.x * c - local.y * s, local.x * s + local.y * c);
    var out: VertexOut;
    out.local = local;
    out.world = input.i_pos + o;
    out.turn = vec2f(c, s);
    out.mix = input.i_mix;
    out.shape = input.i_shape;
    out.param = input.i_param;
    out.scale = input.i_scale;
    out.clip = u.view_proj * vec4f(input.i_pos + o, 0.0, 1.0);
    return out;
}

struct FragmentOut {
    @location(0) field: vec4f,
    @location(1) tint: vec4f,
}

// Half width of the line art's strokes in world units, matching metaphorFigures.ts.
const STROKE: f32 = 0.016;
// Width of the tone fringe along the strokes.
const FRINGE: f32 = 0.11;

@fragment
fn fs_main(input: VertexOut) -> FragmentOut {
    // Hand shake: one world displacement field in three layers (large slow drift, medium,
    // fine static paper roughness) shared by everything, so joints never tear.
    let w = input.world;
    var shake = vec2f(sin(w.y * 1.7 + u.timing.x * 0.35) + sin(w.x * 0.9 - u.timing.x * 0.2), sin(w.x * 1.3 - u.timing.x * 0.3) + sin(w.y * 1.1 + u.timing.x * 0.25)) * 0.5
        + 0.32 * vec2f(sin(w.y * 7.1 + w.x * 2.3 + u.timing.x * 0.6), sin(w.x * 6.3 - w.y * 1.9 - u.timing.x * 0.5))
        + 0.12 * vec2f(sin(w.y * 37.0 + w.x * 17.0) + sin(w.x * 53.0), sin(w.x * 41.0 - w.y * 13.0) + sin(w.y * 59.0));
    shake *= u.timing.y;
    // The displacement is in world directions; rotate it back into the cell's own frame.
    let l = input.local + vec2f(shake.x * input.turn.x + shake.y * input.turn.y, shake.y * input.turn.x - shake.x * input.turn.y);
    let inked = min(1.0, input.mix.x + input.mix.z);
    var core: f32;
    var halo: f32;
    var out: FragmentOut;
    if input.shape < 0.5 {
        // Metaball: high in the middle, falling smoothly to zero so neighbors fuse.
        let q = l / input.scale;
        let k = max(0.0, 1.0 - dot(q, q));
        core = k * k * k * 1.45;
        halo = k * k * 0.55;
        out.field = vec4f(core * input.mix.x, k * k * input.mix.y * 0.6 + halo * (input.mix.x + input.mix.z), core * input.mix.z, 1.0);
        out.tint = vec4f(u.accent.rgb * (core * input.mix.z), core * input.mix.z);
        return out;
    }
    if input.shape < 1.5 {
        // Ring: a thin band.
        let band = abs(length(l / input.scale) - 0.88);
        core = 1.0 - smoothstep(0.012, 0.03, band);
        halo = 1.0 - smoothstep(0.02, 0.12, band);
        out.field = vec4f(core * input.mix.x, core * input.mix.y + halo * 0.35, core * input.mix.z, 1.0);
        out.tint = vec4f(u.accent.rgb * (core * input.mix.z), core * input.mix.z);
        return out;
    }
    // Bars, arcs and waves: distance to the stroke center (d) and the stroke half width (reach).
    var d: f32;
    var reach = STROKE;
    var cut = 1.0;
    if input.shape < 2.5 {
        // Bar (also the layout's color strips): a rectangle; param above zero dashes it.
        reach = input.scale.y;
        d = max(abs(l.y), abs(l.x) - input.scale.x + reach);
        if input.param > 0.5 {
            cut = step(fract((l.x / input.scale.x * 0.5 + 0.5) * input.param + 0.25), 0.55);
        }
    } else if input.shape < 3.5 {
        // Arc: stroke width in world units, not scaling with the radius; only the part within
        // param × π of the turn direction is drawn.
        reach = STROKE * input.scale.y;
        d = abs(length(l) - 0.9 * input.scale.x);
        cut = step(abs(atan2(l.y, l.x)), input.param * 3.14159 + 0.001);
    } else {
        // Wave: param half-waves ending on zero crossings; distance to the curve corrected for slope.
        let phase = 1.5708 * input.param * (l.x / input.scale.x + 1.0);
        let amp = input.scale.y * 0.75;
        let slope = amp * cos(phase) * 1.5708 * input.param / input.scale.x;
        d = abs(l.y - amp * sin(phase)) / sqrt(1.0 + slope * slope);
        cut = step(abs(l.x), input.scale.x);
    }
    // The stroke edge is a ramp, not a cut: thresholding through noise frays the ramp into fibers.
    let soft = min(reach, STROKE);
    core = (1.0 - smoothstep(reach - soft * 0.8, reach + soft * 1.4, d)) * cut;
    // A fringe of tone along the stroke: ink does not float cleanly on the paper.
    halo = (1.0 - smoothstep(reach, reach + FRINGE, d)) * cut * max(inked * 0.55, input.mix.y * 0.4);
    out.field = vec4f(core * input.mix.x, core * input.mix.y + halo, core * input.mix.z, 1.0);
    out.tint = vec4f(u.accent.rgb * (core * input.mix.z), core * input.mix.z);
    return out;
}
