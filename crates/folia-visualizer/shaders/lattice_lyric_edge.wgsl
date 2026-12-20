// Lattice lyric stage edge fade — WGSL port of `latticeLyricFilters.ts`'s
// filter fragment (the whole-canvas smoothstep fade, uFade = [0.04, 0.09]).
// Upstream runs as a pixi filter over the stage; the port applies it as the
// final pass drawing the scene texture into the slot rect. uv is the
// normalized position across the scene (upstream's uInputSize/uOutputFrame
// fold to the same space for a full-stage filter).

struct Edge {
    // x, y, w, h of the slot rect in frame physical px.
    rect: vec4<f32>,
    // frame width, height in physical px; fade x, fade y.
    frame: vec4<f32>,
};

@group(0) @binding(0) var stage_texture: texture_2d<f32>;
@group(0) @binding(1) var stage_sampler: sampler;
@group(0) @binding(2) var<uniform> edge: Edge;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let uv = positions[index];
    var out: VertexOut;
    let px = edge.rect.xy + uv * edge.rect.zw;
    out.position = vec4<f32>(px.x / edge.frame.x * 2.0 - 1.0, 1.0 - px.y / edge.frame.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // smoothstep legs exactly as the GLSL: y legs first in source order,
    // then x — the product is the same either way.
    let xfade = smoothstep(0.0, edge.frame.z, in.uv.x) * smoothstep(0.0, edge.frame.z, 1.0 - in.uv.x);
    let yfade = smoothstep(0.0, edge.frame.w, in.uv.y) * smoothstep(0.0, edge.frame.w, 1.0 - in.uv.y);
    let factor = yfade * xfade;
    return textureSample(stage_texture, stage_sampler, in.uv) * factor;
}
