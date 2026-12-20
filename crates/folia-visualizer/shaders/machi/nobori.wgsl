// Nobori cloth: the same toon lighting as the mesh pass, but the albedo comes from the
// painted flag texture. Vertices arrive already world-displaced by the CPU wave solver.
const MAX_LOCAL_LIGHTS: u32 = 8u;

struct PackedLight {
    position_range: vec4f,
    color_intensity: vec4f,
    direction_kind: vec4f,
    spot: vec4f,
}

struct Lighting {
    view_proj: mat4x4f,
    shadow_view_proj: mat4x4f,
    camera_position: vec4f,
    hemi_sky: vec4f,
    hemi_ground: vec4f,
    sun_color: vec4f,
    sun_direction: vec4f,
    counts: vec4f,
    shadow_params: vec4f,
    lights: array<PackedLight, MAX_LOCAL_LIGHTS>,
}

@group(0) @binding(0) var<uniform> lighting: Lighting;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(1) @binding(0) var cloth_texture: texture_2d<f32>;
@group(1) @binding(1) var cloth_sampler: sampler;

fn safe_normalize(v: vec3f, fallback: vec3f) -> vec3f {
    let len2 = dot(v, v);
    if len2 < 1e-12 { return fallback; }
    return v * inverseSqrt(len2);
}

fn finite_positive(v: vec3f) -> vec3f {
    var out = v;
    if !(v.x >= 0.0 && v.x <= 1024.0) { out.x = 0.0; }
    if !(v.y >= 0.0 && v.y <= 1024.0) { out.y = 0.0; }
    if !(v.z >= 0.0 && v.z <= 1024.0) { out.z = 0.0; }
    return out;
}


// The same five-tap Vogel/IGN PCF as the mesh pass; cloth receives the directional shadow
// but never casts it (nobori.ts explicitly sets castShadow = false).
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
    let rotation = interleaved_gradient_noise(fragment_xy) * 6.283185307179586;
    var shadow = 0.0;
    for (var i = 0u; i < 5u; i = i + 1u) {
        let fi = f32(i);
        let r = sqrt((fi + 0.5) / 5.0);
        let theta = fi * 2.399963229728653 + rotation;
        let offset = vec2f(cos(theta), sin(theta)) * r * radius;
        shadow = shadow + textureSampleCompare(shadow_map, shadow_sampler, uv + offset, depth);
    }
    return shadow / 5.0;
}

fn toon_step(ndl: f32) -> f32 {
    let t = clamp(ndl * 0.5 + 0.5, 0.0, 1.0);
    if t < 0.25 { return 86.0 / 255.0; }
    if t < 0.5 { return 146.0 / 255.0; }
    if t < 0.75 { return 206.0 / 255.0; }
    return 1.0;
}

fn light_contribution(light: PackedLight, normal: vec3f, world_position: vec3f) -> vec3f {
    let to_light = light.position_range.xyz - world_position;
    let distance = length(to_light);
    let direction = to_light / max(distance, 1e-4);
    let window = clamp(1.0 - distance / light.position_range.w, 0.0, 1.0);
    let attenuation = window * window / (distance * distance + 0.35);
    var cone = 1.0;
    if light.direction_kind.w > 0.5 {
        let alignment = dot(-direction, light.direction_kind.xyz);
        cone = smoothstep(light.spot.y, light.spot.x, alignment);
    }
    let strength = light.color_intensity.w * attenuation * cone;
    if strength <= 0.0001 { return vec3f(0.0); }
    return light.color_intensity.rgb * strength * toon_step(dot(normal, direction));
}

struct VertexInput {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
}

struct VertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) world_position: vec3f,
    @location(1) world_normal: vec3f,
    @location(2) uv: vec2f,
}

@vertex
fn vs_nobori(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip = lighting.view_proj * vec4f(input.position, 1.0);
    out.world_position = input.position;
    out.world_normal = input.normal;
    out.uv = input.uv;
    return out;
}

struct FragmentInput {
    @builtin(position) clip: vec4f,
    @location(0) world_position: vec3f,
    @location(1) world_normal: vec3f,
    @location(2) uv: vec2f,
    @builtin(front_facing) front_facing: bool,
}

@fragment
fn fs_nobori(input: FragmentInput) -> @location(0) vec4f {
    let tex = textureSample(cloth_texture, cloth_sampler, input.uv);
    if tex.a < 0.01 { discard; }
    var normal = safe_normalize(input.world_normal, vec3f(0.0, 0.0, 1.0));
    if !input.front_facing { normal = -normal; }
    let upness = normal.y * 0.5 + 0.5;
    let hemi = mix(lighting.hemi_ground.rgb, lighting.hemi_sky.rgb, upness) * lighting.counts.y;
    let sun_dir = safe_normalize(lighting.sun_direction.xyz, vec3f(0.0, 1.0, 0.0));
    let shadow = directional_shadow(input.world_position, input.world_normal, input.clip.xy);
    let sun = lighting.sun_color.rgb * lighting.counts.z * shadow * toon_step(dot(normal, sun_dir));
    var local = vec3f(0.0);
    let count = min(u32(lighting.counts.x), MAX_LOCAL_LIGHTS);
    for (var i = 0u; i < count; i = i + 1u) {
        local = local + light_contribution(lighting.lights[i], normal, input.world_position);
    }
    // MeshToonMaterial in the original uses the flag texture as both map and emissiveMap at
    // emissive 0.18, keeping the print readable in deep shade without making it a neon sign.
    let base = tex.rgb;
    let lit = finite_positive(base * (hemi + sun + local) + base * 0.18);
    return vec4f(lit, tex.a);
}
