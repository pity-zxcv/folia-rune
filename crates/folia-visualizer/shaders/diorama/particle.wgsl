// Port of dioramaParticleShaders.ts — one self-lit soft-point shader shared by both geometry
// modes and both render layers (opaque contrast pass + additive glow halo, via glow_pass).
//
// GLSL→WGSL adaptations:
// - gl_Points do not exist in wgpu: each particle is an INSTANCED QUAD billboarded in view
//   space. The visual result is identical to the original's gl_PointSize projection math
//   (a world-sized billboard projects to exactly those pixels), minus the edge-clipping
//   artefact large point sprites suffer.
// - cameraPosition/projectionMatrix/viewMatrix are not built-ins: passed in the uniform block.
// - Colour output is written LINEAR; the render target is sRGB so the hardware conversion
//   replaces the manual dioramaLinearToSRGB (the original only needed it because three's
//   ShaderMaterial never defines the output transform).
//
// Everything else is verbatim: every displacement is a fraction of the primitive's OWN
// radius; both modes share the ripple-packet maths and differ only in the space distance is
// measured in (3D for a cloud, the tunnel's (along, around) surface for the corridor); every
// angular term is an integer harmonic so the corridor seam is not a place; uWaveNumberMax
// clamps every wavenumber against the lattice's real spacing.

struct Uniforms {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    camera_pos: vec4<f32>,        // xyz = world camera position
    params: vec4<f32>,            // time, corridor, amplitude, max_swell
    params2: vec4<f32>,           // wave_number_max, detail, offset_gain, flow
    params3: vec4<f32>,           // formation, scatter, pulse, spectral_centroid
    params4: vec4<f32>,           // viewport_height, size_base, size_gain, glow
    params5: vec4<f32>,           // glow_pass, mote_time, mote_size, mote_alpha
    primary: vec4<f32>,
    accent: vec4<f32>,
    secondary: vec4<f32>,
    ripple_source: array<vec4<f32>, 9>,  // origin, w = birth time
    ripple_shape: array<vec4<f32>, 9>,   // x = strength, y = speed, z = width, w = wavenumber
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexInput {
    @location(0) corner: vec2<f32>,      // quad corner in [-1, 1]
    // ── Per-instance particle attributes (the shared buffer layout) ──
    @location(1) position: vec3<f32>,    // base local offset from anchor
    @location(2) normal: vec3<f32>,      // unit displacement direction
    @location(3) anchor: vec3<f32>,      // world centre
    @location(4) scale: vec3<f32>,       // (uniformScale, yStretch, localRadius)
    @location(5) phase: f32,
    @location(6) style: vec3<f32>,       // (familyIndex, colorSlot, isFar)
    @location(7) wave: vec2<f32>,        // corridor: (along, angle); clouds: dissolve seed
};

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,          // quad-local [-1, 1], the gl_PointCoord replacement
    @location(1) color: vec3<f32>,
    @location(2) alpha: f32,
    @location(3) reaction: f32,
};

fn hermite(value: f32) -> f32 { return value * value * (3.0 - 2.0 * value); }
fn hash11(n: f32) -> f32 { return fract(sin(n) * 43758.5453123); }

fn resolve_life(distance_to_camera: f32) -> f32 {
    // shape fade-in 27→20 (far), dissolve 3.0→1.2 (near)
    let far_t = clamp((27.0 - distance_to_camera) / 7.0, 0.0, 1.0);
    let near_t = clamp((distance_to_camera - 1.2) / 1.8, 0.0, 1.0);
    return hermite(far_t) * hermite(near_t);
}

/// One ripple's contribution at distance r — the whole elastic behaviour in four terms:
/// dr = offset from the wavefront ring, sin = the crest/trough overshoot, exp = packet width
/// then decay in time and distance. Every term smooth in r, so neighbours move as one front.
fn ripple_packet(r: f32, age: f32, shape: vec4<f32>) -> f32 {
    let dr = r - age * shape.y;
    let k = min(shape.w, u.params2.x);
    let packet = exp(-(dr * dr) / (shape.z * shape.z)) * sin(dr * k);
    return shape.x * packet * exp(-age * 1.15) * exp(-r * 0.35);
}

/// Clouds: sum of every live ripple in the shape's own unit space. Each cluster spins the
/// origin by its phase, so neighbouring clouds are struck together but not at the same spot.
fn cloud_ripples(unit_pos: vec3<f32>, phase: f32) -> f32 {
    let spin_c = cos(phase);
    let spin_s = sin(phase);
    var total = 0.0;
    for (var i = 0; i < 9; i += 1) {
        let source = u.ripple_source[i];
        let shape = u.ripple_shape[i];
        let age = u.params.x - source.w;
        if shape.x <= 0.0 || age < 0.0 { continue; }
        let origin = vec3<f32>(
            source.x * spin_c - source.z * spin_s,
            source.y,
            source.x * spin_s + source.z * spin_c,
        );
        total += ripple_packet(distance(unit_pos, origin), age, shape);
    }
    return total;
}

/// Offset from a source to this point ON THE TUNNEL WALL as (along, arc) in radius units.
/// The angular term wraps to [-PI, PI] via atan2 — exactly periodic, so a ripple crosses
/// the seam without noticing it.
fn corridor_surface_delta(w: vec2<f32>, origin: vec2<f32>) -> vec2<f32> {
    let d_angle = w.y - origin.y;
    return vec2<f32>(w.x - origin.x, atan2(sin(d_angle), cos(d_angle)));
}

fn corridor_ripples(w: vec2<f32>) -> f32 {
    var total = 0.0;
    for (var i = 0; i < 9; i += 1) {
        let source = u.ripple_source[i];
        let shape = u.ripple_shape[i];
        let age = u.params.x - source.w;
        if shape.x <= 0.0 || age < 0.0 { continue; }
        total += ripple_packet(length(corridor_surface_delta(w, source.xy)), age, shape);
    }
    return total;
}

/// Slow continuous breath — one smooth field of position, far below the ripples in scale,
/// and EXCLUDED from d so it never lights the shape up.
fn cloud_idle(unit_pos: vec3<f32>) -> f32 {
    return 0.11 * sin(unit_pos.x * 1.7 + u.params.x * 0.5) * cos(unit_pos.z * 1.4 - u.params.x * 0.37)
         + 0.06 * sin(unit_pos.y * 2.1 - u.params.x * 0.66);
}

/// The corridor's equivalent. Every ANGULAR term is an integer harmonic (2.0, 3.0) so the
/// field closes on itself after a full turn — the seam is not a place.
fn corridor_idle(w: vec2<f32>) -> f32 {
    let t = u.params.x * u.params2.w;
    let region = 0.6 + 0.4 * sin(w.x * 0.42 - t * 0.33);
    let ripple = 0.62 * sin(w.x * 1.25 - t * 1.15)
               + 0.30 * sin(w.x * 0.8 + w.y * 2.0 - t * 0.8)
               + 0.08 * sin(w.y * 3.0 + t * 0.5);
    return region * ripple;
}

/// Fine surface texture for sustained treble — at 0.7 of the lattice ceiling so the sine
/// products' diagonal beats stay below Nyquist.
fn cloud_detail(p: vec3<f32>) -> f32 {
    let k = u.params2.x * 0.7;
    return sin(p.x * k + u.params.x * 3.1)
         * sin(p.y * k - u.params.x * 2.6)
         * sin(p.z * k + u.params.x * 2.2);
}

fn corridor_detail(w: vec2<f32>) -> f32 {
    let k = u.params2.x * 0.7;
    let n = max(1.0, floor(k));
    return sin(w.x * k + u.params.x * 3.1) * sin(w.y * n - u.params.x * 2.4);
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let color_slot = input.style.y;
    let is_far = input.style.z;
    let is_mote = input.style.x > 3.5;
    var normal_dir = vec3<f32>(0.0);
    if length(input.normal) > 0.0001 { normal_dir = normalize(input.normal); }
    let local_radius = input.scale.z;

    // Stretch FIRST, then displace — scaling after would multiply the displacement too.
    var base_pos = input.position;
    base_pos.y *= input.scale.y;

    let unit_pos = input.position / local_radius;
    let corridor = u.params.y > 0.5;
    var audio = 0.0;
    var idle = 0.0;
    if corridor {
        audio = corridor_ripples(input.wave);
        idle = corridor_idle(input.wave);
    } else {
        audio = cloud_ripples(unit_pos, input.phase);
        idle = cloud_idle(unit_pos);
    }

    // High frequency gated by the swell already there — sustained treble sharpens existing
    // crests only; on a still surface the gate is 0 and it cannot manufacture noise.
    var detail = u.params2.y * smoothstep(0.06, 0.45, abs(audio));
    if corridor {
        audio += corridor_detail(input.wave) * detail * 0.3;
    } else {
        audio += cloud_detail(unit_pos) * detail * 0.3;
    }

    if is_mote {
        audio = 0.0;
        idle = 0.0;
        detail = 0.0;
    }
    let swell = clamp(audio + idle, -1.6, 1.6) * u.params.z;
    var displaced = base_pos + normal_dir * (swell * local_radius);
    // d = how far the music ACTUALLY moved this point — not the raw wave (a still point
    // would glow), not the total swell (the idle breath would light the shape in silence).
    let d = clamp(abs(clamp(audio, -1.6, 1.6) * u.params.z) / max(u.params.w, 0.0001), 0.0, 1.0);

    // Whole-body sway on mid energy — a RIGID translation along a fixed axis; along the
    // normal it would be a per-face displacement, the very thing that splits a cube open.
    displaced.z += sin(u.params.x * 0.6 + input.phase) * 0.12 * u.params2.z * local_radius;

    // Dissolve: as formation falls to 0 the points fly apart (and fade below) — a corridor
    // leaves by dispersing and arrives by gathering back in, never a flat alpha cut.
    let scatter = 1.0 - u.params3.x;
    if scatter > 0.001 && !is_mote {
        let r1 = hash11(input.phase * 12.9898 + input.wave.x * 78.233);
        let r2 = hash11(input.phase * 39.346 + input.wave.y * 11.135 + 3.7);
        let r3 = hash11(r1 * 91.7 + r2 * 47.3);
        let spread = normalize(normal_dir * 0.75 + vec3<f32>(r1 - 0.5, r2 - 0.5, r3 - 0.5) * 1.6);
        displaced += spread * (scatter * scatter * u.params3.y * (0.55 + r3 * 0.9));
    }

    displaced *= input.scale.x * u.params3.z;
    var world_position = input.anchor + displaced;
    if is_mote {
        // dioramaMoteField.ts: one slow sinusoidal drift shared by the whole dust layer.
        let mt = u.params5.y;
        world_position = input.anchor + vec3<f32>(sin(mt * 0.17) * 0.12, sin(mt * 0.11 + 1.7) * 0.09, cos(mt * 0.13) * 0.12);
    }

    let life = select(resolve_life(distance(world_position, u.camera_pos.xyz)), 1.0, is_mote);
    let view_pos = u.view * vec4<f32>(world_position, 1.0);

    // Billboard expansion in view space: the world-sized half-extent, camera-facing.
    let glow_scale = mix(1.0, 1.9 + u.params4.w * 1.3, u.params5.x);
    var size_world = (u.params4.y + (pow(d, 3.0) + detail * 0.35) * u.params4.z) * glow_scale;
    if is_mote { size_world = u.params5.z; }
    // The original clamps the PROJECTED pixel size (far points stay visible, near points
    // never swamp the frame). Compute that clamp, then convert back to the world extent that
    // projects to exactly those pixels — the billboard is precisely gl_PointSize-sized.
    let proj_factor = u.params4.x * u.proj[1][1] * 0.5;
    let depth = max(-view_pos.z, 0.1);
    let projected = size_world * proj_factor / depth;
    let clamped = clamp(projected, mix(1.4, 2.0, u.params5.x), mix(26.0, 64.0, u.params5.x));
    let effective_world = clamped * depth / max(proj_factor, 0.0001);
    let expanded = vec4<f32>(view_pos.xyz + vec3<f32>(input.corner * effective_world * 0.5, 0.0), 1.0);
    out.clip = u.proj * expanded;
    out.uv = input.corner;

    // Palette drift through primary/accent/secondary; reaching points re-tint hot.
    let gradient_phase = (
        dot(base_pos, vec3<f32>(0.2, 0.16, 0.13))
        + input.phase * 0.05
        + color_slot * 0.5
        + u.params.x * 0.02
        + u.params3.w * 0.3
    ) * 6.283;
    var wgt = max(vec3<f32>(0.0), vec3<f32>(0.5) + 0.5 * cos(vec3<f32>(gradient_phase) - vec3<f32>(0.0, 2.094, 4.188)));
    wgt *= wgt;
    wgt /= max(wgt.x + wgt.y + wgt.z, 0.001);
    let base_color = u.primary.rgb * wgt.x + u.accent.rgb * wgt.y + u.secondary.rgb * wgt.z;
    let hot_color = mix(u.accent.rgb, u.secondary.rgb, smoothstep(0.2, 0.9, u.params3.w));
    let hot = min(1.0, smoothstep(0.1, 0.75, d) * 0.75 + detail * 0.3);
    out.color = mix(base_color, hot_color, hot) * (0.92 + d * 0.5);
    if is_mote { out.color = mix(u.secondary.rgb, u.accent.rgb, 0.3); }

    let layer_base = mix(0.72, 0.5, is_far);
    // Contrast pass: readable body plus reach lift. Glow pass: bound to the displaced region
    // and nothing else — a point the music is not moving does not glow at all.
    let formed = smoothstep(0.0, 0.45, u.params3.x);
    if is_mote {
        // Motes belong to the contrast layer only; the additive halo pass leaves them out.
        out.alpha = select(life * u.params5.w, 0.0, u.params5.x > 0.5);
    } else if u.params5.x > 0.5 {
        out.alpha = formed * life * smoothstep(0.1, 0.8, d) * 1.15;
    } else {
        out.alpha = formed * life * min(1.0, layer_base + d * 0.28);
    }
    out.reaction = d;
    return out;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let radius = length(input.uv) * 0.5;

    if u.params5.x > 0.5 {
        // Additive soft halo — hard-capped so overlapping crests cannot blow out white.
        let halo = pow(clamp(1.0 - radius * 2.0, 0.0, 1.0), 1.7);
        let alpha = min(0.5, halo * input.alpha * u.params4.w * 0.4);
        if alpha < 0.003 { discard; }
        return vec4<f32>(input.color * (1.0 + u.params4.w * 0.25) * alpha, alpha);
    }

    // Contrast pass: a soft-edged but near-opaque disc.
    let core = 1.0 - smoothstep(0.14, 0.48, radius);
    let alpha = core * input.alpha;
    if alpha < 0.01 { discard; }
    let emission = 0.95 + input.reaction * 0.22;
    return vec4<f32>(input.color * emission, alpha);
}
