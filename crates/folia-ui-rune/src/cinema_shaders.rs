//! The cinema's shaders, translated from Electron `cinemaShaders.ts` GLSL to WGSL.
//! The translation keeps every expression and constant; deviations are only those
//! WGSL forces (explicit types, `textureSampleLevel` for `textureLod`, `dpdx/dpdy`
//! for `fwidth`, `inverseSqrt` for `inversesqrt`). Layout constants come from the
//! same numbers as `cinema.rs` — the string is built by [`layout_wgsl`] so a light
//! and the thing it lights cannot drift apart, exactly as `LAYOUT_GLSL` does.

use crate::cinema::{
    BAYS_FIRST, BAYS_PITCH, BAYS_COUNT, BAYS_SCONCE_Y, BLOCKS_AISLE_INNER, BLOCKS_AISLE_OUTER,
    BLOCKS_SEAT_PITCH, BLOCKS_SIDE_SEATS, BOXES_LAMP_Y, EXIT_DOOR_SIGN_Y, EXIT_DOOR_Z,
    HALL_BACK, HALL_CEILING, HALL_HALF_WIDTH, PROJECTOR_Y, PROJECTOR_Z, PROSCENIUM_Z,
    ROWS_COUNT, ROWS_FIRST, ROWS_FLAT_ROWS, ROWS_PITCH, ROWS_RISE, ROWS_TREAD_FRONT,
    ROWS_ARC_RADIUS, SCREEN_CENTER_Y, SCREEN_HEIGHT, SCREEN_WIDTH, STAGE_LIGHTS_FOOT_HALF_WIDTH,
    STAGE_LIGHTS_FOOT_Y, STAGE_LIGHTS_FOOT_Z, box_lamp_positions,
};

fn f(value: f64) -> String {
    // GLSL/WGSL float literals need a decimal point; mirror cinemaLayout.ts's `f`.
    if value == value.trunc() && value.abs() < 1e15 {
        format!("{value:.1}")
    } else {
        format!("{value}")
    }
}

/// `LAYOUT_GLSL` as WGSL constants — every layout number the shaders reference.
pub fn layout_wgsl() -> String {
    let lamps = box_lamp_positions();
    // Box lamp positions come in pairs per side; the shader references the mean |x| and
    // the two z values (cinemaLayout emits BOX_LAMP_X/Z0/Z1 the same way).
    let lamp_x = lamps.iter().map(|l| l[0].abs()).sum::<f64>() / lamps.len() as f64;
    let mut zs: Vec<f64> = lamps.iter().map(|l| l[2]).collect();
    zs.sort_by(f64::total_cmp);
    zs.dedup();
    let (z0, z1) = (zs[0], zs[zs.len() - 1]);
    let side_edge = BLOCKS_AISLE_OUTER + BLOCKS_SIDE_SEATS as f64 * BLOCKS_SEAT_PITCH;
    format!(
        "const HALL_HALF_WIDTH: f32 = {};\n\
         const HALL_CEILING: f32 = {};\n\
         const HALL_BACK: f32 = {};\n\
         const SCREEN_W: f32 = {};\n\
         const SCREEN_H: f32 = {};\n\
         const SCREEN_CY: f32 = {};\n\
         const PROSC_Z: f32 = {};\n\
         const ROW_FIRST: f32 = {};\n\
         const ROW_PITCH: f32 = {};\n\
         const ROW_COUNT: f32 = {};\n\
         const ROW_FLAT: f32 = {};\n\
         const ROW_RISE: f32 = {};\n\
         const ROW_RADIUS: f32 = {};\n\
         const ROW_TREAD_FRONT: f32 = {};\n\
         const BAY_FIRST: f32 = {};\n\
         const BAY_PITCH: f32 = {};\n\
         const BAY_COUNT: f32 = {};\n\
         const SCONCE_Y: f32 = {};\n\
         const AISLE_INNER: f32 = {};\n\
         const AISLE_OUTER: f32 = {};\n\
         const SIDE_EDGE: f32 = {};\n\
         const FOOT_Y: f32 = {};\n\
         const FOOT_Z: f32 = {};\n\
         const FOOT_HALF_WIDTH: f32 = {};\n\
         const BOX_LAMP_X: f32 = {};\n\
         const BOX_LAMP_Y: f32 = {};\n\
         const BOX_LAMP_Z0: f32 = {};\n\
         const BOX_LAMP_Z1: f32 = {};\n\
         const EXIT_SIGN_Y: f32 = {};\n\
         const EXIT_Z: f32 = {};\n\
         const PROJ_Y: f32 = {};\n\
         const PROJ_Z: f32 = {};\n",
        f(HALL_HALF_WIDTH), f(HALL_CEILING), f(HALL_BACK),
        f(SCREEN_WIDTH), f(SCREEN_HEIGHT), f(SCREEN_CENTER_Y),
        f(PROSCENIUM_Z),
        f(ROWS_FIRST), f(ROWS_PITCH), f(ROWS_COUNT as f64), f(ROWS_FLAT_ROWS as f64),
        f(ROWS_RISE), f(ROWS_ARC_RADIUS), f(ROWS_TREAD_FRONT),
        f(BAYS_FIRST), f(BAYS_PITCH), f(BAYS_COUNT as f64), f(BAYS_SCONCE_Y),
        f(BLOCKS_AISLE_INNER), f(BLOCKS_AISLE_OUTER), f(side_edge),
        f(STAGE_LIGHTS_FOOT_Y), f(STAGE_LIGHTS_FOOT_Z), f(STAGE_LIGHTS_FOOT_HALF_WIDTH),
        f(lamp_x), f(BOXES_LAMP_Y), f(z0), f(z1),
        f(EXIT_DOOR_SIGN_Y), f(EXIT_DOOR_Z),
        f(PROJECTOR_Y), f(PROJECTOR_Z),
    )
}

/// `MATERIAL_GLSL` as WGSL constants — the material ids of cinema_mesh::mat.
pub const MATERIAL_WGSL: &str = "\
const M_CARPET: i32 = 0;
const M_WALL: i32 = 1;
const M_PILASTER: i32 = 2;
const M_PILASTER_FACE: i32 = 3;
const M_CEILING: i32 = 4;
const M_BEAM: i32 = 5;
const M_COVE: i32 = 6;
const M_PROSC_WALL: i32 = 7;
const M_GOLD: i32 = 8;
const M_MASKING: i32 = 9;
const M_CURTAIN: i32 = 10;
const M_FRINGE: i32 = 11;
const M_STAGE_FRONT: i32 = 12;
const M_STAGE_TOP: i32 = 13;
const M_SEAT_FABRIC: i32 = 14;
const M_SEAT_SHELL: i32 = 15;
const M_SEAT_ARM: i32 = 16;
const M_DOOR: i32 = 17;
const M_EXIT_SIGN: i32 = 18;
const M_EXIT_HOUSING: i32 = 19;
const M_SCONCE_GLASS: i32 = 20;
const M_BRASS: i32 = 21;
const M_AUDIENCE: i32 = 22;
const M_BOX_FRONT: i32 = 23;
const M_BOX_LAMP: i32 = 24;
";

/// `COMMON_GLSL` in WGSL: tone map, grade, dither, anti-aliased sine, projector uv.
/// `uTime`/`uExposure` arrive through the frame uniform struct (FRAME_UNIFORM_WGSL).
pub const COMMON_WGSL: &str = "\
fn hash12(p: vec2f) -> f32 {
    var p3 = fract(vec3f(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn acesFilm(x: vec3f) -> vec3f {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

fn linearToSrgb(c: vec3f) -> vec3f {
    return mix(c * 12.92, 1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, step(vec3f(0.0031308), c));
}

// Tone map and a film grade: teal in the shadows, warm amber in the highlights, a lifted black.
fn finishColor(hdr: vec3f, time: f32, exposure: f32, frag_coord: vec2f) -> vec3f {
    var c = acesFilm(hdr * exposure);
    let l = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    c *= mix(vec3f(0.86, 0.98, 1.12), vec3f(1.06, 1.0, 0.9), vec3f(smoothstep(0.0, 0.3, l)));
    c = linearToSrgb(c);
    // Dither by half a step: the frame is stored in 8 bits before the lens passes.
    c += (hash12(frag_coord + fract(time * 3.7) * 311.0) - 0.5) / 255.0;
    return c * 0.992 + vec3f(0.002, 0.003, 0.005);
}

// A sine whose ripples fade to their average once they are finer than a pixel.
fn aaSin(x: f32) -> f32 {
    return sin(x) * (1.0 - smoothstep(0.6, 1.6, fwidth(x)));
}

// Where the ray from the projector lens through p meets the screen, in screen uv.
fn projectorUv(p: vec3f) -> vec2f {
    let o = vec3f(0.0, PROJ_Y, PROJ_Z);
    let s = p - o;
    let q = o + s * (-o.z / min(s.z, -1e-4));
    return vec2f((q.x + SCREEN_W * 0.5) / SCREEN_W, (q.y - (SCREEN_CY - SCREEN_H * 0.5)) / SCREEN_H);
}
";

/// `PROJECTION_GLSL` in WGSL: what the projector throws at the screen. Texture and
/// sampler bindings are surface-specific; the functions take them as parameters.
pub const PROJECTION_WGSL: &str = "\
const COVER_SCALE: f32 = 0.86;

fn boxDistance(p: vec2f, halfSize: vec2f) -> f32 {
    let d = abs(p) - halfSize;
    return length(max(d, vec2f(0.0))) + min(max(d.x, d.y), 0.0);
}

fn projectedImage(t: texture_2d<f32>, samp: sampler, aspect: f32, uv: vec2f, lod: f32, cheap: bool) -> vec3f {
    let b = vec2f(uv.x, 0.5 + (uv.y - 0.5) * SCREEN_H * aspect / SCREEN_W);
    var backdrop = textureSampleLevel(t, samp, b, 6.0).rgb;
    if (!cheap) {
        // A ring of taps on a small mip: a soft blur with no blocks.
        backdrop *= 0.2;
        for (var i = 0; i < 8; i++) {
            let a = f32(i) * 0.785398 + 0.3;
            backdrop += textureSampleLevel(t, samp, b + vec2f(cos(a), sin(a)) * 0.045, 4.6).rgb * 0.1;
        }
    }
    let w = aspect * SCREEN_H / SCREEN_W * COVER_SCALE;
    let c = vec2f((uv.x - 0.5) / w, (uv.y - 0.5) / COVER_SCALE);
    let d = boxDistance(c, vec2f(0.5));
    var edge = 0.01;
    if (!cheap) {
        edge = max(fwidth(d), 0.0015);
    }
    let inside = 1.0 - smoothstep(-edge, edge, d);
    let shadow = 0.5 + 0.5 * smoothstep(0.0, 0.12, d);
    let sharp = textureSampleLevel(t, samp, clamp(c + 0.5, vec2f(0.0), vec2f(1.0)), lod).rgb;
    let grey = dot(backdrop, vec3f(0.2126, 0.7152, 0.0722));
    return mix(mix(vec3f(grey), backdrop, vec3f(0.7)) * 0.26 * shadow, sharp, vec3f(inside));
}

// The reel the beam carries: the old one (B) gives way to the new one (A) mid-change.
fn reelImage(tex_a: texture_2d<f32>, tex_b: texture_2d<f32>, samp: sampler,
            aspect_a: f32, aspect_b: f32, change: f32, uv: vec2f, lod: f32, cheap: bool) -> vec3f {
    var a = projectedImage(tex_a, samp, aspect_a, uv, lod, cheap);
    if (change < 1.0) {
        a = mix(projectedImage(tex_b, samp, aspect_b, uv, lod, cheap), a, vec3f(smoothstep(0.42, 0.58, change)));
    }
    return a;
}
";

// ---------------------------------------------------------------------------
// The room: one shader lights every surface from the same few sources.
// Uniform layout (bind group 0): a single `RoomFrame` uniform buffer. GLSL's loose
// uniforms are packed into vec4s; the fragment re-binds them to their GLSL names at
// the top of main so the body stays a line-for-line translation.
// Instancing: unlike three.js (compile-time USE_INSTANCING), the port is always
// instanced — non-instanced geometry draws with a single identity instance.
// ---------------------------------------------------------------------------

pub const ROOM_WGSL: &str = "\
struct RoomFrame {
    screen_l: vec4f,
    screen_c: vec4f,
    screen_r: vec4f,
    ambient: vec4f,
    haze: vec4f,
    cove: vec4f,
    eye: vec4f,
    params0: vec4f,
    params1: vec4f,
    view_proj: mat4x4f,
}
@group(0) @binding(0) var<uniform> frame: RoomFrame;

struct RoomIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) mat_shade: vec2f,
    @location(4) inst0: vec4f,
    @location(5) inst1: vec4f,
    @location(6) inst2: vec4f,
    @location(7) inst3: vec4f,
}

struct RoomVary {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) norm: vec3f,
    @location(2) uv: vec2f,
    @location(3) mat: f32,
    @location(4) shade: f32,
}

@vertex
fn room_vs(input: RoomIn) -> RoomVary {
    let m = mat4x4f(input.inst0, input.inst1, input.inst2, input.inst3);
    let world = m * vec4f(input.position, 1.0);
    var out: RoomVary;
    out.pos = world.xyz;
    // three.js uses mat3(m), not the inverse-transpose: ported as-is.
    out.norm = normalize((m * vec4f(input.normal, 0.0)).xyz);
    out.uv = input.uv;
    out.mat = input.mat_shade.x;
    out.shade = input.mat_shade.y;
    out.clip = frame.view_proj * world;
    return out;
}

fn rowRadius(r: f32) -> f32 { return ROW_RADIUS + r * ROW_PITCH; }
fn rowZ(r: f32, x: f32) -> f32 { let R = rowRadius(r); return ROW_FIRST - ROW_RADIUS + sqrt(R * R - x * x); }
fn rowFloor(r: f32) -> f32 { return max(0.0, r - ROW_FLAT + 1.0) * ROW_RISE; }
// The tread p stands on; -1 in front of the first row.
fn rowAt(p: vec3f) -> f32 {
    let R = rowRadius(5.0);
    let off = R - sqrt(R * R - p.x * p.x);
    return floor((p.z + off - ROW_FIRST + ROW_TREAD_FRONT) / ROW_PITCH);
}

// ---- The screen as an area light: the exact diffuse form factor of a rectangle, per third. ----
fn edgeTerm(a: vec3f, b: vec3f, n: vec3f) -> f32 {
    let c = cross(a, b);
    return acos(clamp(dot(a, b), -0.9999, 0.9999)) * dot(c, n) / max(length(c), 1e-5);
}
fn rectFormFactor(p: vec3f, n: vec3f, x0: f32, x1: f32) -> f32 {
    let y0 = SCREEN_CY - SCREEN_H * 0.5;
    let y1 = SCREEN_CY + SCREEN_H * 0.5;
    let a = normalize(vec3f(x0, y0, 0.0) - p);
    let b = normalize(vec3f(x1, y0, 0.0) - p);
    let c = normalize(vec3f(x1, y1, 0.0) - p);
    let d = normalize(vec3f(x0, y1, 0.0) - p);
    return max(0.0, edgeTerm(a, b, n) + edgeTerm(b, c, n) + edgeTerm(c, d, n) + edgeTerm(d, a, n)) / 6.2831853;
}
fn screenLight(p: vec3f, n: vec3f, uScreenL: vec3f, uScreenC: vec3f, uScreenR: vec3f) -> vec3f {
    if (p.z < 0.05) { return vec3f(0.0); }
    let h = SCREEN_W / 6.0;
    return uScreenL * rectFormFactor(p, n, -SCREEN_W * 0.5, -h)
        + uScreenC * rectFormFactor(p, n, -h, h)
        + uScreenR * rectFormFactor(p, n, h, SCREEN_W * 0.5);
}

// ---- Small lights. Each returns irradiance and adds a highlight to spec. ----
fn pointLight(lp: vec3f, color: vec3f, p: vec3f, n: vec3f, v: vec3f, gloss: f32, spec: ptr<function, vec3f>) -> vec3f {
    let d = lp - p;
    let d2 = max(dot(d, d), 0.03);
    let l = d * inverseSqrt(d2);
    let ndl = max(dot(n, l), 0.0);
    let e = color * ndl / d2;
    *spec += e * pow(max(dot(n, normalize(l + v)), 0.0), gloss);
    return e;
}

// Art deco fan sconces: mostly up, a little down, washing the wall in a scallop.
fn sconceLight(p: vec3f, n: vec3f, v: vec3f, gloss: f32, spec: ptr<function, vec3f>, WARM: vec3f, uSconce: f32) -> vec3f {
    let side = select(1.0, -1.0, p.x < 0.0);
    let k0 = floor((p.z - BAY_FIRST) / BAY_PITCH + 0.5);
    var e = vec3f(0.0);
    for (var i = -1; i <= 1; i++) {
        let k = k0 + f32(i);
        if (k < 1.0 || k > BAY_COUNT - 1.0) { continue; }
        let lp = vec3f(side * (HALL_HALF_WIDTH - 0.42), SCONCE_Y + 0.05, BAY_FIRST + k * BAY_PITCH);
        let toP = normalize(p - lp);
        let lobe = 0.1 + 2.6 * smoothstep(-0.1, 0.9, toP.y);
        e += pointLight(lp, WARM * uSconce * lobe, p, n, v, gloss, spec);
    }
    return e;
}

// The amber lamps on the seat ends along the aisles and the side walkways.
fn stepLight(p: vec3f, n: vec3f, v: vec3f, gloss: f32, spec: ptr<function, vec3f>, AMBER: vec3f) -> vec3f {
    let ax = abs(p.x);
    if (ax < AISLE_INNER - 0.8 || p.y > 6.0) { return vec3f(0.0); }
    let side = select(1.0, -1.0, p.x < 0.0);
    let r0 = rowAt(p);
    var e = vec3f(0.0);
    for (var i = 0; i <= 1; i++) {
        let r = r0 + f32(i);
        if (r < 0.0 || r > ROW_COUNT) { continue; }
        let y = rowFloor(r) + 0.2;
        var edges: array<f32, 3>;
        edges[0] = AISLE_INNER + 0.03;
        edges[1] = AISLE_OUTER - 0.03;
        edges[2] = SIDE_EDGE + 0.03;
        for (var j = 0; j < 3; j++) {
            let x = edges[j];
            if (abs(ax - x) > 2.2) { continue; }
            let lp = vec3f(side * x, y, rowZ(r, x) - 0.3);
            e += pointLight(lp, AMBER * 0.05, p, n, v, gloss, spec);
        }
    }
    return e;
}

// Footlights: a hooded line of lamps along the stage lip, throwing light up and back onto the curtains.
fn footLight(p: vec3f, n: vec3f, v: vec3f, gloss: f32, spec: ptr<function, vec3f>, uFoot: f32) -> vec3f {
    let c = vec3f(clamp(p.x, -FOOT_HALF_WIDTH, FOOT_HALF_WIDTH), FOOT_Y, FOOT_Z);
    let d = c - p;
    let dist = max(length(d), 0.05);
    let l = d / dist;
    let aim = smoothstep(-0.05, 0.35, -l.y) * smoothstep(0.25, -0.35, -l.z);
    let e = vec3f(1.0, 0.68, 0.38) * uFoot * aim * max(dot(n, l), 0.0) / (0.25 + dist * 0.55 + dist * dist * 0.12);
    *spec += e * pow(max(dot(n, normalize(l + v)), 0.0), gloss);
    return e;
}

// The lamps at the foot of the proscenium pilasters: narrow cones up the fluting.
fn uplight(p: vec3f, n: vec3f, v: vec3f, gloss: f32, spec: ptr<function, vec3f>, WARM: vec3f, uFoot: f32, PILASTER_X: f32) -> vec3f {
    let lp = vec3f(select(PILASTER_X, -PILASTER_X, p.x < 0.0), 0.32, PROSC_Z + 0.5);
    let toP = normalize(p - lp);
    let cone = pow(max(toP.y, 0.0), 10.0);
    return pointLight(lp, WARM * uFoot * 1.6 * cone, p, n, v, gloss, spec);
}

// The cove strips under each beam's front edge wash the ceiling behind them.
fn coveLight(p: vec3f, n: vec3f, uCove: vec3f) -> vec3f {
    if (p.y < HALL_CEILING - 3.0) { return vec3f(0.0); }
    let k = floor((p.z - BAY_FIRST - 0.4) / BAY_PITCH);
    if (k < 0.0 || k > BAY_COUNT - 1.0) { return vec3f(0.0); }
    let c = vec3f(p.x, HALL_CEILING - 0.66, BAY_FIRST + k * BAY_PITCH + 0.45);
    let d = c - p;
    let dist = max(length(d), 0.05);
    let l = d / dist;
    return uCove * max(dot(n, l), 0.0) * smoothstep(0.1, -0.2, l.y) / (0.15 + dist * dist * 0.5);
}

// The two small lamps on the front of each box, lighting its front, its people and the wall behind.
fn boxLight(p: vec3f, n: vec3f, v: vec3f, gloss: f32, spec: ptr<function, vec3f>, WARM: vec3f, uBoxLamp: f32) -> vec3f {
    if (p.z > 8.0 || p.y < 2.5 || abs(p.x) < HALL_HALF_WIDTH - 2.8) { return vec3f(0.0); }
    let side = select(1.0, -1.0, p.x < 0.0);
    var e = vec3f(0.0);
    for (var i = 0; i < 2; i++) {
        let lp = vec3f(side * BOX_LAMP_X, BOX_LAMP_Y, select(BOX_LAMP_Z1, BOX_LAMP_Z0, i == 0));
        e += pointLight(lp, WARM * 0.2 * uBoxLamp, p, n, v, gloss, spec);
    }
    return e;
}

fn exitLight(p: vec3f, n: vec3f, v: vec3f, gloss: f32, spec: ptr<function, vec3f>, EXIT_GREEN: vec3f) -> vec3f {
    let lp = vec3f(select(1.0, -1.0, p.x < 0.0) * (HALL_HALF_WIDTH - 0.2), EXIT_SIGN_Y, EXIT_Z);
    return pointLight(lp, EXIT_GREEN * 0.05, p, n, v, gloss, spec);
}

// Day: the house lights, warm from above with a red bounce off the carpet and seats.
fn houseLight(p: vec3f, n: vec3f, uHouse: f32) -> vec3f {
    let sky = vec3f(1.0, 0.88, 0.72);
    let ground = vec3f(0.4, 0.17, 0.12);
    let e = mix(ground, sky, vec3f(0.5 + 0.5 * n.y));
    // Lit from the ceiling: the upper hall bright, the rows darker.
    return e * uHouse * (0.42 + 0.58 * smoothstep(0.5, 10.0, p.y)) * (0.55 + 0.45 * smoothstep(22.0, 6.0, p.z));
}

// What a polished surface mirrors here, roughly: the screen ahead, the stage glow below, the hall.
fn mirrored(p: vec3f, r: vec3f, uAmbient: vec3f, uScreenL: vec3f, uScreenC: vec3f, uScreenR: vec3f, uFoot: f32, uSconce: f32, uHouse: f32, WARM: vec3f) -> vec3f {
    var e = uAmbient * 2.5 + houseLight(p, r, uHouse) * 0.6;
    let toScreen = smoothstep(0.75, 0.98, dot(r, normalize(vec3f(0.0, SCREEN_CY, 0.0) - p)));
    e += (uScreenL + uScreenC + uScreenR) * 0.04 * toScreen;
    e += vec3f(1.0, 0.68, 0.38) * uFoot * 0.08 * smoothstep(0.1, -0.5, r.y);
    e += WARM * uSconce * 0.05 * smoothstep(0.3, 0.9, abs(r.x));
    return e;
}

// The scallop a fan sconce paints above itself on the pilaster and the wall beside it.
fn sconceScallop(p: vec3f, WARM: vec3f, uSconce: f32) -> vec3f {
    let k = floor((p.z - BAY_FIRST) / BAY_PITCH + 0.5);
    if (k < 1.0 || k > BAY_COUNT - 1.0) { return vec3f(0.0); }
    let d = vec2f(p.z - (BAY_FIRST + k * BAY_PITCH), p.y - SCONCE_Y);
    let up = max(d.y, 0.0);
    let spread = 0.16 + 0.42 * up;
    let fan = exp(-(d.x * d.x) / (spread * spread)) * exp(-up / 1.8) * smoothstep(-0.45, 0.05, d.y);
    return WARM * fan * uSconce * 0.16;
}

fn lineMask(d: f32, width: f32) -> f32 {
    let w = fwidth(d) + 1e-4;
    return 1.0 - smoothstep(width, width + w, d);
}

@fragment
fn room_fs(in: RoomVary, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    let uScreenL = frame.screen_l.xyz;
    let uScreenC = frame.screen_c.xyz;
    let uScreenR = frame.screen_r.xyz;
    let uAmbient = frame.ambient.xyz;
    let uHaze = frame.haze.xyz;
    let uCove = frame.cove.xyz;
    let cameraPosition = frame.eye.xyz;
    let uHouse = frame.params0.x;
    let uSconce = frame.params0.y;
    let uFoot = frame.params0.z;
    let uDay = frame.params0.w;
    let uBoxLamp = frame.params1.x;
    let uTime = frame.params1.y;
    let uExposure = frame.params1.z;

    let WARM = vec3f(1.0, 0.62, 0.3);
    let AMBER = vec3f(1.0, 0.5, 0.16);
    let EXIT_GREEN = vec3f(0.12, 1.0, 0.38);
    let GOLD = vec3f(0.78, 0.55, 0.22);
    let WALNUT = vec3f(0.075, 0.042, 0.024);
    // The proscenium pilaster x: PILASTER_X = HALL_HALF_WIDTH - 1.05 (cinemaLayout).
    let PILASTER_X = HALL_HALF_WIDTH - 1.05;

    let matId = i32(in.mat + 0.5);
    let p = in.pos;
    var n = normalize(in.norm);
    if (!front) { n = -n; }
    let v = normalize(cameraPosition - p);

    var albedo = vec3f(0.1);
    var emissive = vec3f(0.0);
    var ao = in.shade;
    var specAmount = 0.04;
    var gloss = 12.0;
    var velvet = 0.0;
    var metal = 0.0;

    if (matId == M_CARPET) {
        let ax = abs(p.x);
        let row = rowAt(p);
        var open = max(
            smoothstep(AISLE_INNER - 0.04, AISLE_INNER + 0.04, ax) * (1.0 - smoothstep(AISLE_OUTER - 0.04, AISLE_OUTER + 0.04, ax)),
            smoothstep(SIDE_EDGE - 0.04, SIDE_EDGE + 0.04, ax)
        );
        if (row < 0.0) { open = 1.0; }
        let cell = fract(vec2f(p.x + p.z, p.x - p.z) * 1.1) - 0.5;
        let edge = 0.5 - max(abs(cell.x), abs(cell.y));
        var motif = lineMask(edge, 0.03) + 0.6 * lineMask(length(cell), 0.07);
        // Far away the motif melts into its average colour instead of crawling.
        motif = mix(clamp(motif, 0.0, 1.0), 0.18, smoothstep(0.08, 0.25, fwidth(p.x + p.z) * 1.1));
        albedo = mix(vec3f(0.11, 0.016, 0.022), vec3f(0.32, 0.19, 0.07), vec3f(motif * 0.6));
        // Brass nosing on the front edge of each aisle step.
        let nose = p.z - (rowZ(max(row, 0.0), ax) - ROW_TREAD_FRONT);
        if (row >= 0.0 && open > 0.5 && nose < 0.045) {
            albedo = vec3f(0.5, 0.33, 0.14);
            specAmount = 0.5;
            gloss = 40.0;
        }
        ao = 0.12 + 0.88 * open;
    } else if (matId == M_WALL) {
        let row = rowAt(vec3f(p.x, 0.0, p.z));
        let floorY = select(rowFloor(row), 0.0, row < 0.0);
        let h = p.y - floorY;
        if (p.y > 7.4) {
            // Frieze above the picture rail: dark plaster with deco reeding.
            albedo = vec3f(0.07, 0.05, 0.04) * (0.85 + 0.15 * aaSin(p.z * 31.4));
        } else if (h < 1.25) {
            let rail = lineMask(abs(h - 1.2), 0.035);
            albedo = mix(WALNUT * (0.8 + 0.2 * aaSin(p.y * 60.0)), GOLD * 0.7, vec3f(rail));
            specAmount = mix(0.15, 0.6, rail);
            gloss = 30.0;
        } else {
            // Quilted fabric with a small button at every crossing.
            let cell = fract(vec2f(p.z + p.y, p.z - p.y) * 1.25) - 0.5;
            let seam = 0.5 - max(abs(cell.x), abs(cell.y));
            let fine = smoothstep(0.06, 0.2, fwidth(p.z + p.y) * 1.25);
            let pillow = mix(smoothstep(0.0, 0.25, seam), 0.75, fine);
            albedo = vec3f(0.2, 0.135, 0.085) * (0.6 + 0.4 * pillow);
            let button = lineMask(length(abs(cell) - vec2f(0.5, 0.0)), 0.035) + lineMask(length(abs(cell) - vec2f(0.0, 0.5)), 0.035);
            albedo = mix(albedo, GOLD * 0.6, vec3f(mix(clamp(button, 0.0, 1.0), 0.03, fine)));
            velvet = 0.5;
            emissive = sconceScallop(p, WARM, uSconce) * albedo * 4.0;
        }
        ao *= 0.55 + 0.45 * smoothstep(0.0, 1.2, h);
    } else if (matId == M_PILASTER || matId == M_PILASTER_FACE) {
        albedo = WALNUT;
        specAmount = 0.2;
        gloss = 30.0;
        if (matId == M_PILASTER_FACE) {
            let s = fract(in.uv.x * 5.0);
            // Far off, the thin gold fillets melt into their share of the face instead of breaking up.
            let fillet = mix(lineMask(min(s, 1.0 - s), 0.06), 0.14, smoothstep(0.04, 0.12, fwidth(in.uv.x * 5.0)));
            albedo = mix(WALNUT * (0.55 + 0.45 * sin(s * 3.14159)), GOLD * 0.75, vec3f(fillet));
            specAmount = mix(0.25, 0.8, fillet);
            gloss = mix(30.0, 60.0, fillet);
            emissive = sconceScallop(p, WARM, uSconce) * albedo * 6.0;
        }
    } else if (matId == M_CEILING) {
        albedo = vec3f(0.02, 0.03, 0.06);
    } else if (matId == M_BEAM) {
        albedo = vec3f(0.42, 0.36, 0.29);
        let band = lineMask(abs(p.y - (HALL_CEILING - 0.5)), 0.02);
        albedo = mix(albedo, GOLD, vec3f(band));
    } else if (matId == M_COVE) {
        albedo = vec3f(0.0);
        emissive = uCove * 2.6;
    } else if (matId == M_PROSC_WALL) {
        albedo = vec3f(0.1, 0.065, 0.05) * (0.82 + 0.18 * aaSin(p.x * 28.0));
    } else if (matId == M_GOLD) {
        albedo = GOLD;
        metal = 1.0;
        specAmount = 1.0;
        gloss = 24.0;
    } else if (matId == M_MASKING) {
        albedo = vec3f(0.004);
    } else if (matId == M_CURTAIN) {
        albedo = vec3f(0.36, 0.022, 0.03);
        velvet = 1.0;
    } else if (matId == M_FRINGE) {
        let strand = 0.5 + 0.5 * sin(in.uv.x * 5800.0);
        let fade = 1.0 - smoothstep(0.3, 0.8, fwidth(in.uv.x * 5800.0));
        albedo = GOLD * mix(1.0, 0.45 + 0.55 * strand, fade) * (0.5 + 0.5 * in.uv.y);
        metal = 1.0;
        specAmount = 0.8;
        gloss = 18.0;
    } else if (matId == M_STAGE_FRONT) {
        let panel = lineMask(abs(fract(p.x / 1.27) - 0.5) * 1.27 - 0.6, 0.02);
        albedo = WALNUT * (0.75 + 0.25 * aaSin(p.x * 9.0 + p.y * 3.0)) * (1.0 - 0.5 * panel);
        specAmount = 0.15;
    } else if (matId == M_STAGE_TOP) {
        albedo = vec3f(0.04, 0.032, 0.027) * (0.8 + 0.2 * (0.5 + 0.5 * aaSin(p.z * 37.7)));
        specAmount = 0.12;
        gloss = 20.0;
    } else if (matId == M_SEAT_FABRIC) {
        let variation = hash12(floor(p.xz * 1.6 + 0.5));
        // Piping along the edges of each cushion.
        let seam = lineMask(min(min(in.uv.x, 1.0 - in.uv.x), min(in.uv.y, 1.0 - in.uv.y)), 0.035);
        albedo = vec3f(0.19, 0.028, 0.038) * (0.9 + 0.2 * variation) * (1.0 - 0.45 * seam);
        velvet = 0.4;
    } else if (matId == M_SEAT_SHELL) {
        albedo = vec3f(0.035, 0.024, 0.018);
        specAmount = 0.35;
        gloss = 40.0;
    } else if (matId == M_SEAT_ARM) {
        albedo = vec3f(0.09, 0.05, 0.028);
        specAmount = 0.5;
        gloss = 60.0;
    } else if (matId == M_DOOR) {
        let panel = lineMask(abs(in.uv.x - 0.5), 0.012);
        let bar = lineMask(abs(p.y - 1.05), 0.025);
        albedo = mix(vec3f(0.035, 0.026, 0.02) * (1.0 - 0.6 * panel), vec3f(0.5, 0.35, 0.15), vec3f(bar));
        specAmount = mix(0.1, 0.6, bar);
    } else if (matId == M_EXIT_SIGN) {
        let q = in.uv;
        // GLSL step(edge, x) transcribed literally: the original mixes the argument
        // order deliberately — step(q.x, 0.48) is an upper bound, step(0.2, q.x) a lower one.
        let arrowShaft = step(abs(q.y - 0.5), 0.07) * step(0.2, q.x) * step(q.x, 0.48);
        let arrowHead = step(abs(q.y - 0.5), 0.2 * (1.0 - (q.x - 0.44) / 0.14)) * step(0.44, q.x) * step(q.x, 0.58);
        let doorOutline = (step(0.64, q.x) * step(q.x, 0.84) * step(0.16, q.y) * step(q.y, 0.84))
            * (1.0 - step(0.68, q.x) * step(q.x, 0.8) * step(0.24, q.y) * step(q.y, 0.84));
        let glyph = clamp(arrowShaft + arrowHead + doorOutline, 0.0, 1.0);
        albedo = vec3f(0.0);
        emissive = mix(EXIT_GREEN * 0.55, vec3f(0.75, 1.0, 0.85), vec3f(glyph)) * 1.4;
    } else if (matId == M_EXIT_HOUSING) {
        albedo = vec3f(0.02);
    } else if (matId == M_SCONCE_GLASS) {
        let rib = lineMask(abs(fract(in.uv.x * 8.0) - 0.5), 0.06);
        albedo = vec3f(0.0);
        emissive = WARM * (0.35 + 0.65 * in.uv.y) * (1.0 - 0.55 * rib) * (1.2 * uSconce + 0.4 * uDay);
    } else if (matId == M_BRASS) {
        albedo = vec3f(0.5, 0.33, 0.14);
        metal = 1.0;
        specAmount = 0.9;
        gloss = 36.0;
    } else if (matId == M_AUDIENCE) {
        // People in the dark: almost black, only their outline catches the screen's light.
        albedo = vec3f(0.018, 0.014, 0.013);
        velvet = 1.6;
    } else if (matId == M_BOX_FRONT) {
        // The bowed fronts of the boxes: walnut panels in a gold frame, warm under their lamps.
        let panel = lineMask(abs(fract(in.uv.x * 6.0) - 0.5) * 2.0 - 0.86, 0.02) + lineMask(abs(in.uv.y - 0.5) * 2.0 - 0.8, 0.03);
        albedo = mix(WALNUT * (0.8 + 0.2 * aaSin(p.y * 40.0)), GOLD * 0.8, vec3f(clamp(panel, 0.0, 1.0)));
        specAmount = mix(0.2, 0.8, clamp(panel, 0.0, 1.0));
        gloss = 30.0;
    } else if (matId == M_BOX_LAMP) {
        albedo = vec3f(0.0);
        emissive = WARM * (1.4 * uBoxLamp + 0.3 * uDay);
    }

    // Tight curves (seat edges far away) spread their highlight instead of sparkling.
    let dn = fwidth(n);
    gloss = gloss / (1.0 + gloss * dot(dn, dn) * 2.0);

    var spec = vec3f(0.0);
    let e = screenLight(p, n, uScreenL, uScreenC, uScreenR)
        + boxLight(p, n, v, gloss, &spec, WARM, uBoxLamp)
        + sconceLight(p, n, v, gloss, &spec, WARM, uSconce)
        + stepLight(p, n, v, gloss, &spec, AMBER)
        + footLight(p, n, v, gloss, &spec, uFoot)
        + uplight(p, n, v, gloss, &spec, WARM, uFoot, PILASTER_X)
        + exitLight(p, n, v, gloss, &spec, EXIT_GREEN)
        + coveLight(p, n, uCove)
        + houseLight(p, n, uHouse)
        + uAmbient;

    let facing = max(dot(n, v), 0.0);
    var color: vec3f;
    if (metal > 0.5) {
        color = albedo * (e * 0.3 + mirrored(p, reflect(-v, n), uAmbient, uScreenL, uScreenC, uScreenR, uFoot, uSconce, uHouse, WARM)) * ao + albedo * spec * specAmount;
    } else {
        color = albedo * e * ao * (1.0 - 0.15 * velvet);
        // Velvet: the pile catches light at grazing angles and gives it back nearly in the light's own colour.
        let sheen = mix(albedo * 2.5, vec3f(0.05), vec3f(0.5));
        color += velvet * e * ao * sheen * 1.6 * pow(1.0 - facing, 3.0);
        color += spec * specAmount * 0.25 * ao;
    }
    color += emissive;

    let dist = length(cameraPosition - p);
    // Air: the haze thickens with distance and glows in the screen's light toward the stage.
    let air = uHaze + (uScreenL + uScreenC + uScreenR) * 0.0008 * smoothstep(14.0, 2.0, p.z) * (1.0 - uDay);
    color = mix(color, air, vec3f(1.0 - exp(-dist * 0.024)));
    return vec4f(finishColor(color, uTime, uExposure, in.clip.xy), 1.0);
}
";

// ---------------------------------------------------------------------------
// The screen surface: the masking border and the bare-screen intermission cover.
// The user's picture itself is the host surface composited underneath; this shader
// punches the see-through hole (alpha = bare).
// ---------------------------------------------------------------------------

pub const SCREEN_WGSL: &str = "\
struct ScreenFrame {
    screen_l: vec4f,
    screen_c: vec4f,
    screen_r: vec4f,
    params: vec4f,
    view_proj: mat4x4f,
    model: mat4x4f,
}
@group(0) @binding(0) var<uniform> frame: ScreenFrame;

struct ScreenIn {
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
}

struct ScreenVary {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn screen_vs(input: ScreenIn) -> ScreenVary {
    var out: ScreenVary;
    out.uv = input.uv;
    let world = frame.model * vec4f(input.position, 1.0);
    out.clip = frame.view_proj * world;
    return out;
}

@fragment
fn screen_fs(in: ScreenVary) -> @location(0) vec4f {
    let uDay = frame.params.x;
    let uShutter = frame.params.y;
    let uTime = frame.params.z;
    let uExposure = frame.params.w;
    let uMargin = vec2f(0.32 / (SCREEN_W + 0.64), 0.32 / (SCREEN_H + 0.64));
    let uScreenL = frame.screen_l.xyz;
    let uScreenC = frame.screen_c.xyz;
    let uScreenR = frame.screen_r.xyz;

    let BARE_SCREEN = vec3f(0.5, 0.48, 0.45);

    // vUv spans the screen and a margin of masking round it; uv is the picture's own 0..1.
    let uv = (in.uv - 0.5) * (vec2f(1.0) + 2.0 * uMargin) + 0.5;
    let thrown = (uScreenL + uScreenC + uScreenR) * (1.0 - uDay);
    let outside = max(abs(uv - 0.5) - 0.5, vec2f(0.0)) * vec2f(SCREEN_W, SCREEN_H);
    let outLen = length(outside);
    if (outLen > 0.0) {
        // The black masking, with a faint halation of the picture's light at its edge.
        return vec4f(finishColor(vec3f(0.004) + thrown * 0.0035 * exp(-outLen * 16.0), uTime, uExposure, in.clip.xy), 1.0);
    }
    // The picture is the user's, in a box under the canvas (the host's surface), shown exactly as it is.
    // In an intermission the shutter shuts and the bare screen covers it (pale by the house lights).
    let bare = 1.0 - uShutter;
    return vec4f(finishColor(BARE_SCREEN * uDay, uTime, uExposure, in.clip.xy) * bare, bare);
}
";

// ---------------------------------------------------------------------------
// The projector beam: raymarched in a pass of its own after the hall. Depth of the
// hall pass stops the march. The uMargin uniform in the original SCREEN shader is
// derived from SCREEN_MARGIN (0.32) over the extended plane — computed in-shader here.
// ---------------------------------------------------------------------------

pub const BEAM_WGSL: &str = "\
struct BeamFrame {
    planes: array<vec4f, 4>,
    eye: vec4f,
    params0: vec4f,
    inv_view_proj: mat4x4f,
    inv_proj: mat4x4f,
}
@group(0) @binding(0) var<uniform> frame: BeamFrame;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var noise_tex: texture_3d<f32>;
@group(0) @binding(4) var depth_tex: texture_2d<f32>;
@group(0) @binding(5) var samp: sampler;

struct BeamIn {
    @location(0) position: vec2f,
}

struct BeamVary {
    @builtin(position) clip: vec4f,
    @location(0) far: vec4f,
    @location(1) uv: vec2f,
}

@vertex
fn beam_vs(input: BeamIn) -> BeamVary {
    var out: BeamVary;
    out.clip = vec4f(input.position, 0.0, 1.0);
    out.far = frame.inv_view_proj * vec4f(input.position, 1.0, 1.0);
    out.uv = input.position * 0.5 + 0.5;
    return out;
}

const STEPS: i32 = 14;

@fragment
fn beam_fs(in: BeamVary) -> @location(0) vec4f {
    let uBeamGain = frame.params0.x;
    let uSmokeTime = frame.params0.y;
    let uAspectA = frame.params0.z;
    let uAspectB = frame.params0.w;
    let uChange = frame.eye.w;
    let ro = frame.eye.xyz;
    let rd = normalize(in.far.xyz / in.far.w - ro);
    // Clip the view ray to the pyramid from the lens to the screen's edges, and stop at the screen,
    // and at the first thing in the hall the eye sees along it (a curtain, the valance, a wall, a head).
    var t0 = 0.0;
    var t1 = select(1e3, -ro.z / rd.z, rd.z < -1e-4);
    let depthSample = textureSample(depth_tex, samp, in.uv).r;
    // WebGPU clip z is already [0,1] (WebGL needed * 2 - 1); matrices are built for it.
    let hit = frame.inv_proj * vec4f(in.uv * 2.0 - 1.0, depthSample, 1.0);
    t1 = min(t1, length(hit.xyz / hit.w));
    for (var i = 0; i < 4; i++) {
        let plane = frame.planes[i];
        let dn = dot(plane.xyz, rd);
        let dist = dot(plane.xyz, ro) + plane.w;
        if (abs(dn) < 1e-6) {
            if (dist < 0.0) { discard; }
            continue;
        }
        let t = -dist / dn;
        if (dn > 0.0) { t0 = max(t0, t); } else { t1 = min(t1, t); }
    }
    if (t1 <= t0) { discard; }

    let lens = vec3f(0.0, PROJ_Y, PROJ_Z);
    let throwDistance = length(vec3f(0.0, SCREEN_CY, 0.0) - lens);
    let dt = (t1 - t0) / f32(STEPS);
    // Interleaved gradient noise: hides the banding of few steps without a crawling speckle.
    let jitter = fract(52.9829189 * fract(dot(in.clip.xy, vec2f(0.06711056, 0.00583715))));
    var sum = vec3f(0.0);
    for (var i = 0; i < STEPS; i++) {
        let p = ro + rd * (t0 + (f32(i) + jitter) * dt);
        let uv = projectorUv(p);
        var light = reelImage(tex_a, tex_b, samp, uAspectA, uAspectB, uChange, clamp(uv, vec2f(0.0), vec2f(1.0)), 4.0, true);
        light /= vec3f(1.0) + 0.8 * light;
        let d = length(p - lens);
        let spread = min(throwDistance * throwDistance / (d * d), 1.6);
        let drift = vec3f(uSmokeTime * 0.013, -uSmokeTime * 0.02, uSmokeTime * 0.008);
        let smoke = textureSample(noise_tex, samp, p * 0.085 + drift).r * 0.62
            + textureSample(noise_tex, samp, p * 0.23 - drift * 1.7 + 0.37).r * 0.38;
        let density = 0.3 + 1.3 * smoothstep(0.35, 0.9, smoke);
        let edge = smoothstep(0.0, 0.025, min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y)));
        sum += light * density * spread * edge;
    }
    sum *= dt * uBeamGain;
    // Added onto the finished picture (the composite pass): brought into display space here.
    return vec4f(linearToSrgb(min(sum, vec3f(1.0))) * 0.55, 1.0);
}
";

// ---------------------------------------------------------------------------
// Dust motes and glow points. WebGPU has no point sprites (no gl_PointSize, no
// gl_PointCoord), so the port draws instanced quads: the vertex shader computes the
// pixel size exactly as the original, then expands the unit quad by that size in
// clip space using uResolution. `point_coord` replaces gl_PointCoord in the
// fragment. This is a forced structural divergence; all math is unchanged.
// ---------------------------------------------------------------------------

pub const DUST_WGSL: &str = "\
struct DustFrame {
    screen_l: vec4f,
    screen_c: vec4f,
    screen_r: vec4f,
    params: vec4f,
    resolution: vec4f,
    view_proj: mat4x4f,
    view: mat4x4f,
}
@group(0) @binding(0) var<uniform> frame: DustFrame;

struct DustIn {
    @location(0) seed: vec4f,
    @location(1) corner: vec2f,
}

struct DustVary {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
    @location(1) blur: f32,
    @location(2) point_coord: vec2f,
}

@vertex
fn dust_vs(input: DustIn) -> DustVary {
    let uDustTime = frame.params.x;
    let uProjScale = frame.params.y;
    let uDustGain = frame.params.z;
    let uScreenL = frame.screen_l.xyz;
    let uScreenC = frame.screen_c.xyz;
    let uScreenR = frame.screen_r.xyz;
    let aSeed = input.seed;

    let boxMin = vec3f(-SCREEN_W * 0.5 - 0.9, 3.0, 3.0);
    let boxSize = vec3f(SCREEN_W + 1.8, 7.4, 22.0);
    let t = uDustTime;
    let drift = vec3f(
        sin(t * 0.11 + aSeed.w * 40.0) * 0.012,
        t * (0.0018 + 0.003 * aSeed.w),
        cos(t * 0.07 + aSeed.x * 30.0) * 0.006
    );
    var p = boxMin + fract(aSeed.xyz + drift) * boxSize;
    p += vec3f(sin(t * 0.6 + aSeed.y * 50.0), sin(t * 0.47 + aSeed.z * 40.0), cos(t * 0.53 + aSeed.w * 20.0)) * 0.05;

    let uv = projectorUv(p);
    let inside = smoothstep(0.0, 0.05, min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y)));
    let light = select(
        mix(uScreenC, uScreenR, uv.x * 2.0 - 1.0),
        mix(uScreenL, uScreenC, uv.x * 2.0),
        uv.x < 0.5
    );
    // Motes turn as they float, catching the beam now and then.
    let glint = 0.25 + 0.75 * pow(0.5 + 0.5 * sin(t * (1.2 + aSeed.w * 2.6) + aSeed.x * 60.0), 4.0);

    let mv = frame.view * vec4f(p, 1.0);
    let depth = max(-mv.z, 0.1);
    let size = (0.014 + 0.03 * aSeed.w) * uProjScale / depth;
    let blur = smoothstep(5.0, 1.5, depth);
    let px = mix(max(size, 1.5), min(size * 3.0 + 6.0, 44.0), blur);
    // Light spread over a bigger disc is fainter per pixel.
    let energy = min(1.0, (size * size) / (px * px)) * mix(1.0, 3.0, blur);

    var out: DustVary;
    out.color = light * inside * glint * energy * uDustGain;
    out.blur = blur;
    out.point_coord = input.corner * 0.5 + 0.5;
    // Expand the unit quad by px pixels in clip space (replaces gl_PointSize).
    let centre = frame.view_proj * vec4f(p, 1.0);
    let pixel_clip = vec2f(2.0 / frame.resolution.x, 2.0 / frame.resolution.y);
    out.clip = vec4f(centre.xy + input.corner * px * 0.5 * pixel_clip * centre.w, centre.z, centre.w);
    return out;
}

@fragment
fn dust_fs(in: DustVary) -> @location(0) vec4f {
    let r = length(in.point_coord - 0.5) * 2.0;
    if (r > 1.0) { discard; }
    let dotShape = exp(-r * r * 4.0);
    let disc = (1.0 - smoothstep(0.82, 1.0, r)) * (0.55 + 0.45 * r);
    return vec4f(in.color * mix(dotShape, disc, in.blur), 1.0);
}
";

pub const GLOW_WGSL: &str = "\
struct GlowFrame {
    cove: vec4f,
    params: vec4f,
    resolution: vec4f,
    view_proj: mat4x4f,
    model_view: mat4x4f,
}
@group(0) @binding(0) var<uniform> frame: GlowFrame;

struct GlowIn {
    @location(0) position: vec3f,
    @location(1) color: vec3f,
    @location(2) size_kind: vec2f,
    @location(3) corner: vec2f,
}

struct GlowVary {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
    @location(1) point_coord: vec2f,
}

@vertex
fn glow_vs(input: GlowIn) -> GlowVary {
    let uProjScale = frame.params.x;
    let uTime = frame.params.y;
    let uDay = frame.params.z;
    let uGlowGain = frame.params.w;
    let uCove = frame.cove.xyz;

    let mv = frame.model_view * vec4f(input.position, 1.0);
    let depth = max(-mv.z, 0.1);
    let px = input.size_kind.x * uProjScale / depth;
    var color = input.color;
    let kind = input.size_kind.y;
    if (kind > 1.5) {
        color = uCove * input.color.r;
    } else if (kind > 0.5) {
        let seed = fract(sin(dot(input.position.xz, vec2f(12.9898, 78.233))) * 43758.5453);
        color *= (0.55 + 0.45 * sin(uTime * (0.6 + seed * 1.4) + seed * 40.0)) * (1.0 - uDay);
    }
    // Below two pixels a lamp keeps its light and loses its size.
    color *= min(1.0, (px * px) / 4.0);

    var out: GlowVary;
    out.color = color * uGlowGain;
    out.point_coord = input.corner * 0.5 + 0.5;
    let clamped = clamp(px, 2.0, 220.0);
    let pixel_clip = vec2f(2.0 / frame.resolution.x, 2.0 / frame.resolution.y);
    let centre = frame.view_proj * vec4f(input.position, 1.0);
    out.clip = vec4f(centre.xy + input.corner * clamped * 0.5 * pixel_clip * centre.w, centre.z, centre.w);
    return out;
}

@fragment
fn glow_fs(in: GlowVary) -> @location(0) vec4f {
    let r = length(in.point_coord - 0.5) * 2.0;
    if (r > 1.0) { discard; }
    let glow = exp(-r * r * 6.0) * (1.0 - r) + 0.7 * exp(-r * r * 60.0);
    return vec4f(in.color * glow, 1.0);
}
";

/// Full assembly per pipeline, mirroring the GLSL template composition
/// (`${COMMON_GLSL}`/`${PROJECTION_GLSL}` substitution) in WGSL concatenation order:
/// layout constants, material ids, common helpers, projection helpers, then the body.
pub fn room_shader() -> String {
    format!("{}{}{}{}", layout_wgsl(), MATERIAL_WGSL, COMMON_WGSL, ROOM_WGSL)
}

pub fn screen_shader() -> String {
    format!("{}{}{}", layout_wgsl(), COMMON_WGSL, SCREEN_WGSL)
}

pub fn beam_shader() -> String {
    format!("{}{}{}{}", layout_wgsl(), COMMON_WGSL, PROJECTION_WGSL, BEAM_WGSL)
}

pub fn dust_shader() -> String {
    format!("{}{}{}", layout_wgsl(), COMMON_WGSL, DUST_WGSL)
}

pub fn glow_shader() -> String {
    format!("{}{}", layout_wgsl(), GLOW_WGSL)
}
