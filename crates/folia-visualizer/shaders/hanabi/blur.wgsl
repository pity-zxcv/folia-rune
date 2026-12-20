// Separated Gaussian blur for hanabi paragraph transition / credits lyric defocus.
// One direction per pass; radius is already in physical pixels.
struct BlurParams {
    direction: vec2f,
    radius: f32,
    _pad: f32,
};

@group(0) @binding(0) var<uniform> params: BlurParams;
@group(0) @binding(1) var input_texture: texture_2d<f32>;
@group(0) @binding(2) var input_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    var positions = array<vec2f, 3>(vec2f(-1.0, -3.0), vec2f(-1.0, 1.0), vec2f(3.0, 1.0));
    var out: VertexOutput;
    let pos = positions[index];
    out.position = vec4f(pos, 0.0, 1.0);
    out.uv = vec2f(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(input_texture));
    let texel = params.direction / size;
    // Nine-tap Gaussian-ish kernel; `radius` spaces the outer taps, matching the wide soft
    // defocus Pixi's quality-3 BlurFilter produces closely at these strengths.
    let step = texel * max(params.radius * 0.25, 0.5);
    var colour = textureSample(input_texture, input_sampler, in.uv) * 0.227027;
    colour += textureSample(input_texture, input_sampler, in.uv + step * 1.384615) * 0.316216;
    colour += textureSample(input_texture, input_sampler, in.uv - step * 1.384615) * 0.316216;
    colour += textureSample(input_texture, input_sampler, in.uv + step * 3.230769) * 0.070270;
    colour += textureSample(input_texture, input_sampler, in.uv - step * 3.230769) * 0.070270;
    return colour;
}
