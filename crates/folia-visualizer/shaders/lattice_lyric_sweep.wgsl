// Lattice lyric piece sweep — WGSL port of `latticeLyricFilters.ts`'s mesh
// shaders (upstream GLSL, line-verified). One unit quad per piece scaled to
// its raster size; every sweep uniform lives in the piece's normalized UV
// space. RTL reads the horizontal axis from the right edge so an RTL word
// fills right-to-left.
//
// The glyph texture is a coverage bitmap: white ink in .a (upstream paints
// #ffffff and reads the alpha channel; the rust raster produces coverage
// bytes exactly like folia-render-text's RasterText).
//
// One draw per piece. One uniform buffer carries the piece rect in surface
// physical px, the surface size, both colors, every sweep parameter, and
// the container alpha (upstream's track.alpha, multiplied with the slot
// opacity producer-side).

struct PieceUniforms {
    // x, y, w, h of the piece's raster quad in surface physical px.
    piece: vec4<f32>,
    // surface width, height in physical px (z/w unused).
    surface: vec4<f32>,
    base: vec4<f32>,
    word: vec4<f32>,
    // progress, front, softness, passed.
    params0: vec4<f32>,
    // glyph_range.x/y, vertical_fade.x/y.
    params1: vec4<f32>,
    // rtl, container alpha, unused, unused.
    params2: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: PieceUniforms;
@group(0) @binding(1) var glyph_texture: texture_2d<f32>;
@group(0) @binding(2) var glyph_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
};

@vertex
fn vs(@builtin(vertex_index) index: u32) -> VertexOut {
    // Unit quad upstream (0,0 1,0 1,1 0,1) with indices 0,1,2,0,2,3.
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let uv = positions[index];
    var out: VertexOut;
    let px = u.piece.xy + uv * u.piece.zw;
    out.position = vec4<f32>(px.x / u.surface.x * 2.0 - 1.0, 1.0 - px.y / u.surface.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    out.alpha = u.params2.y;
    return out;
}

@fragment
fn fs(in: VertexOut) -> @location(0) vec4<f32> {
    let glyph_alpha = textureSample(glyph_texture, glyph_sampler, in.uv).a;
    var x = in.uv.x;
    if u.params2.x > 0.5 {
        x = 1.0 - in.uv.x;
    }
    let start = u.params0.y - u.params0.z;
    let middle = u.params0.y - u.params0.z * 0.55;
    var mask = 0.0;
    if x < middle {
        mask = mix(1.0, 0.92, clamp((x - start) / max(0.00001, middle - start), 0.0, 1.0));
    } else {
        mask = mix(0.92, 0.0, clamp((x - middle) / max(0.00001, u.params0.y - middle), 0.0, 1.0));
    }
    let along = clamp((x - u.params1.x) / max(0.00001, u.params1.y), 0.0, 1.0);
    var gradient = 0.0;
    if along < 0.68 {
        gradient = mix(1.0, 0.92, along / 0.68);
    } else {
        gradient = mix(0.92, 0.72, (along - 0.68) / 0.32);
    }
    let base = mix(u.base, u.word, u.params0.w);
    // Monet's mixColors uses opaque RGB for the leading fill, then fades its trailing alpha.
    let ink = mix(u.base.rgb, u.word.rgb, u.params0.x);
    var stepped = 0.0;
    if u.params0.x >= 0.000001 {
        stepped = 1.0;
    }
    let alpha = mask * gradient * stepped * (1.0 - u.params0.w);
    let vertical = 1.0 - smoothstep(u.params1.z, u.params1.w, in.uv.y);
    let coverage = glyph_alpha * vertical * in.alpha;
    return vec4<f32>((ink * alpha + base.rgb * base.a * (1.0 - alpha)) * coverage, (alpha + u.base.a * (1.0 - alpha)) * coverage);
}
