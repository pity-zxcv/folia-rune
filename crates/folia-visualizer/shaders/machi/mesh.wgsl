// machi mesh pass: hemisphere + directional toon shading with per-light specular sheen.
// Colour math is linear HDR throughout — palette colours arrive pre-converted
// (hex_to_linear), and the post chain owns the single NeutralToneMapping + sRGB encode,
// matching the original three.js renderer.

const MAX_LOCAL_LIGHTS: u32 = 8u;

struct PackedLight {
    position_range: vec4f,   // xyz position, w range
    color_intensity: vec4f,  // rgb colour, w intensity
    direction_kind: vec4f,   // xyz spot direction, w kind (0 point, 1 spot)
    spot: vec4f,             // x cos_inner, y cos_outer
}

struct Lighting {
    view_proj: mat4x4f,
    shadow_view_proj: mat4x4f,
    camera_position: vec4f,
    hemi_sky: vec4f,
    hemi_ground: vec4f,
    sun_color: vec4f,
    sun_direction: vec4f,    // xyz toward the light, w wetness
    counts: vec4f,           // x light count, y hemi intensity, z sun intensity
    shadow_params: vec4f,    // x depth bias, y normal bias, z PCF radius texels, w enabled
    lights: array<PackedLight, MAX_LOCAL_LIGHTS>,
}

@group(0) @binding(0) var<uniform> lighting: Lighting;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

// WGSL normalize() is undefined for a zero vector. Degenerate tessellation or an exactly
// cancelling interpolated normal must not turn one pixel into NaN and then into a bloom-wide
// black frame; use a finite fallback at every normalization boundary instead.
fn safe_normalize(v: vec3f, fallback: vec3f) -> vec3f {
    let len2 = dot(v, v);
    // The bounded comparison rejects zero-length vectors, NaN components and infinities
    // alike (NaN fails both sides; inf fails the upper bound before v * 0 can make more NaNs).
    if !(len2 >= 1e-12 && len2 <= 1e24) {
        return fallback;
    }
    return v * inverseSqrt(len2);
}

// NaN and inf both fail the bounded comparison. Lighting cannot legitimately be negative,
// so this is only a non-finite guard, not an HDR highlight clamp.
fn finite_positive(v: vec3f) -> vec3f {
    var out = v;
    if !(v.x >= 0.0 && v.x <= 1024.0) { out.x = 0.0; }
    if !(v.y >= 0.0 && v.y <= 1024.0) { out.y = 0.0; }
    if !(v.z >= 0.0 && v.z <= 1024.0) { out.z = 0.0; }
    return out;
}

struct VertexInput {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) model_0: vec4f,
    @location(3) model_1: vec4f,
    @location(4) model_2: vec4f,
    @location(5) model_3: vec4f,
    @location(6) normal_0: vec4f,
    @location(7) normal_1: vec4f,
    @location(8) normal_2: vec4f,
    @location(9) color: vec4f,
    @location(10) params: vec4f,  // x alpha, y gloss, z emissive, w receive shadow
}

struct VertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) world_position: vec3f,
    @location(1) world_normal: vec3f,
    @location(2) color: vec4f,
    @location(3) params: vec4f,
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    let model = mat4x4f(input.model_0, input.model_1, input.model_2, input.model_3);
    let normal_basis = mat3x3f(input.normal_0.xyz, input.normal_1.xyz, input.normal_2.xyz);
    let world = model * vec4f(input.position, 1.0);
    var out: VertexOutput;
    out.clip = lighting.view_proj * world;
    out.world_position = world.xyz;
    out.world_normal = safe_normalize(normal_basis * input.normal, vec3f(0.0, 1.0, 0.0));
    out.color = input.color;
    out.params = input.params;
    return out;
}


// three.js r0.185 PCFShadowMap: five Vogel-disk taps, golden-angle distributed and rotated
// per pixel by interleaved gradient noise. Fragment position supplies the same stable screen
// pixel lattice as gl_FragCoord in the original shader.
fn interleaved_gradient_noise(position: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(position, vec2f(0.06711056, 0.00583715))));
}

fn directional_shadow(world_position: vec3f, normal: vec3f, fragment_xy: vec2f) -> f32 {
    if lighting.shadow_params.w < 0.5 {
        return 1.0;
    }
    let biased_world = world_position + normal * lighting.shadow_params.y;
    let clip = lighting.shadow_view_proj * vec4f(biased_world, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = vec2f(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let depth = ndc.z + lighting.shadow_params.x;
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || depth > 1.0 {
        return 1.0;
    }
    let texel = 1.0 / vec2f(textureDimensions(shadow_map)).x;
    let radius = lighting.shadow_params.z * texel;
    let golden_angle = 2.399963229728653;
    let pi2 = 6.283185307179586;
    let rotation = interleaved_gradient_noise(fragment_xy) * pi2;
    var shadow = 0.0;
    for (var i = 0u; i < 5u; i = i + 1u) {
        let fi = f32(i);
        let r = sqrt((fi + 0.5) / 5.0);
        let theta = fi * golden_angle + rotation;
        let offset = vec2f(cos(theta), sin(theta)) * r * radius;
        shadow = shadow + textureSampleCompare(shadow_map, shadow_sampler, uv + offset, depth);
    }
    return shadow / 5.0;
}

// The four-step toon ramp of the original's gradient map (red channel 86/146/206/255):
// dotNL remapped to [0,1] then nearest-quantized, so mid-tones plateau instead of grading.
fn toon_step(ndl: f32) -> f32 {
    let t = clamp(ndl * 0.5 + 0.5, 0.0, 1.0);
    if t < 0.25 {
        return 86.0 / 255.0;
    }
    if t < 0.5 {
        return 146.0 / 255.0;
    }
    if t < 0.75 {
        return 206.0 / 255.0;
    }
    return 1.0;
}

// The sheen injection's simplification: Blinn half-vector specular. Local lights get a hard
// core plus the soft lobe; the directional light only contributes the broad soft lobe.
fn sheen(normal: vec3f, view_dir: vec3f, light_dir: vec3f, gloss: f32, wetness: f32, hard_core: bool) -> f32 {
    if gloss <= 0.001 {
        return 0.0;
    }
    let half_sum = light_dir + view_dir;
    if dot(half_sum, half_sum) < 1e-12 {
        return 0.0;
    }
    let half_dir = half_sum * inverseSqrt(dot(half_sum, half_sum));
    let nh = clamp(dot(normal, half_dir), 0.0, 1.0);
    let softness = mix(14.0, 40.0, wetness);
    let soft = pow(nh, softness) * 0.45;
    var core = 0.0;
    if hard_core {
        core = smoothstep(0.985, 0.999, nh) * 1.4;
    }
    return gloss * (soft + core);
}

fn light_contribution(light: PackedLight, normal: vec3f, world_position: vec3f, view_dir: vec3f, gloss: f32, wetness: f32) -> vec3f {
    let to_light = light.position_range.xyz - world_position;
    let distance = length(to_light);
    let direction = to_light / max(distance, 1e-4);
    // Inverse-square falloff windowed by the range, close to three.js's physical decay
    // with distance cutoff; the +0.35 softens the singularity for lights inside geometry.
    let window = clamp(1.0 - distance / light.position_range.w, 0.0, 1.0);
    let attenuation = window * window / (distance * distance + 0.35);
    var cone = 1.0;
    if light.direction_kind.w > 0.5 {
        let alignment = dot(-direction, light.direction_kind.xyz);
        cone = smoothstep(light.spot.y, light.spot.x, alignment);
    }
    let strength = light.color_intensity.w * attenuation * cone;
    if strength <= 0.0001 {
        return vec3f(0.0);
    }
    let diffuse = toon_step(dot(normal, direction));
    let spec = sheen(normal, view_dir, direction, gloss, wetness, true);
    return light.color_intensity.rgb * strength * (diffuse + spec);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4f {
    let alpha = input.params.x;
    let gloss = input.params.y;
    let emissive = input.params.z;
    let base = input.color.rgb;

    // Glow materials are pure emission: colour already carries spec level × frame level and
    // may exceed 1 so the later bloom pass finds the halo energy. No lighting applied.
    if emissive > 0.5 {
        return vec4f(base * alpha, alpha);
    }

    let normal = safe_normalize(input.world_normal, vec3f(0.0, 1.0, 0.0));
    let view_dir = safe_normalize(lighting.camera_position.xyz - input.world_position, vec3f(0.0, 0.0, 1.0));
    let wetness = lighting.sun_direction.w;

    // Hemisphere ambient: blend by the normal's up-ness.
    let upness = normal.y * 0.5 + 0.5;
    let hemi = mix(lighting.hemi_ground.rgb, lighting.hemi_sky.rgb, upness) * lighting.counts.y;

    // Directional moon/sun.
    let sun_dir = safe_normalize(lighting.sun_direction.xyz, vec3f(0.0, 1.0, 0.0));
    let sun_diffuse = toon_step(dot(normal, sun_dir));
    let sun_spec = sheen(normal, view_dir, sun_dir, gloss, wetness, false);
    let shadow = select(1.0, directional_shadow(input.world_position, normal, input.clip.xy), input.params.w > 0.5);
    let sun = lighting.sun_color.rgb * lighting.counts.z * shadow * (sun_diffuse + sun_spec);

    var local = vec3f(0.0);
    let count = min(u32(lighting.counts.x), MAX_LOCAL_LIGHTS);
    for (var i = 0u; i < count; i = i + 1u) {
        local = local + light_contribution(lighting.lights[i], normal, input.world_position, view_dir, gloss, wetness);
    }

    // HDR headroom is intentional and compressed exactly once later by the post chain's
    // NeutralToneMapping. The finite guard clamps only non-finite lighting, never highlights.
    let lit = finite_positive(base * (hemi + sun + local));
    return vec4f(lit * alpha, alpha);
}
