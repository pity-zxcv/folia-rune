// Diorama lyric text planes — instanced textured quads in world space. One shader, two
// passes sharing the instance stream: the additive glow halo (pure blur, half-res atlas)
// first, then the alpha-blended crisp glyphs. Fog is linear on view depth like the
// original's scene fog — the base pass mixes toward the fog colour, the additive glow can
// only attenuate (adding fog colour would lift the whole halo), which reads identically
// for distant lines fading out of the tunnel.

struct Uniforms {
    view: mat4x4f,
    proj: mat4x4f,
    // x: pass (0 = base, 1 = glow); y: fog near; z: fog far; w: unused
    params: vec4f,
    fog_color: vec4f,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var base_texture: texture_2d<f32>;
@group(0) @binding(2) var glow_texture: texture_2d<f32>;
@group(0) @binding(3) var tex_sampler: sampler;

struct VertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) additive_crisp: f32,
}

@vertex
fn vs_main(
    @location(0) corner: vec2f,
    @location(1) center: vec3f,
    @location(2) right: vec3f,
    @location(3) up: vec3f,
    @location(4) uv_rect: vec4f,
    @location(5) color_base: vec4f,
    @location(6) color_glow: vec4f,
    @location(7) additive_crisp: f32,
) -> VertexOutput {
    var out: VertexOutput;
    let world = center + corner.x * right + corner.y * up;
    let view_pos = uniforms.view * vec4f(world, 1.0);
    out.clip = uniforms.proj * view_pos;
    // Corner +1 in y is the plane's top — the bitmap's row 0.
    let u = corner.x * 0.5 + 0.5;
    let v = 0.5 - corner.y * 0.5;
    out.uv = uv_rect.xy + vec2f(u * uv_rect.z, v * uv_rect.w);
    let glow_pass = uniforms.params.x;
    var color = select(color_base, color_glow, glow_pass > 0.5);
    // Linear fog on view depth.
    let depth = -view_pos.z;
    let fog = clamp((depth - uniforms.params.y) / max(uniforms.params.z - uniforms.params.y, 0.001), 0.0, 1.0);
    if glow_pass > 0.5 {
        // Additive: attenuate instead of mixing toward the fog colour.
        color = vec4f(color.rgb, color.a * (1.0 - fog));
    } else {
        color = vec4f(mix(color.rgb, uniforms.fog_color.rgb, fog), color.a);
    }
    out.color = color;
    out.additive_crisp = additive_crisp;
    return out;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4f {
    let glow_pass = uniforms.params.x;
    var coverage: f32;
    if glow_pass > 0.5 {
        // The halo samples the blurred raster; the soul ghost is the same crisp coverage as
        // the fill, composited additively through this pass.
        if input.additive_crisp > 0.5 {
            coverage = textureSampleLevel(base_texture, tex_sampler, input.uv, 0.0).r;
        } else {
            coverage = textureSampleLevel(glow_texture, tex_sampler, input.uv, 0.0).r;
        }
    } else {
        coverage = textureSampleLevel(base_texture, tex_sampler, input.uv, 0.0).r;
    }
    let alpha = coverage * input.color.a;
    if alpha < 0.002 {
        discard;
    }
    if glow_pass > 0.5 {
        // Premultiplied for the pure-add blend.
        return vec4f(input.color.rgb * alpha, alpha);
    }
    return vec4f(input.color.rgb, alpha);
}
