// Shared fullscreen triangle and scalar helpers for machi's post chain.

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

// NDC y is up while texture v=0 is the top row. These coordinates keep a rendered
// frame upright when it is sampled back: bottom NDC (-1) maps to v=1.
@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var positions = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    var uvs = array<vec2f, 3>(vec2f(0.0, 1.0), vec2f(2.0, 1.0), vec2f(0.0, -1.0));
    var out: VertexOutput;
    out.position = vec4f(positions[vertex_index], 0.0, 1.0);
    out.uv = uvs[vertex_index];
    return out;
}

// Arithmetic smoothstep: unlike WGSL smoothstep this intentionally supports the
// reversed edges used by the original GLSL for stars and the vignette.
fn smoothstep_arithmetic(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp((x - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn widest_coc(a: f32, b: f32) -> f32 {
    if abs(a) >= abs(b) {
        return a;
    }
    return b;
}

fn luminance_rec709(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

// The mesh pass can emit non-finite HDR texels where interpolated normals degenerate;
// a single NaN/inf texel otherwise smears through the blur mip chain and blacks the frame.
// NaN fails both comparisons, so anything outside [0, 1024] is replaced by zero.
fn sanitize_hdr(c: vec3f) -> vec3f {
    var fixed = c;
    if !(c.x >= 0.0 && c.x <= 1024.0) { fixed.x = 0.0; }
    if !(c.y >= 0.0 && c.y <= 1024.0) { fixed.y = 0.0; }
    if !(c.z >= 0.0 && c.z <= 1024.0) { fixed.z = 0.0; }
    return fixed;
}

fn g_hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453);
}

fn linear_to_srgb_channel(c: f32) -> f32 {
    if c <= 0.0031308 {
        return c * 12.92;
    }
    return pow(c, 0.41666) * 1.055 - 0.055;
}

fn srgb_to_linear_channel(c: f32) -> f32 {
    if c <= 0.04045 {
        return c * 0.0773993808;
    }
    return pow(c * 0.9478672986 + 0.0521327014, 2.4);
}

fn linear_to_srgb(c: vec3f) -> vec3f {
    return vec3f(linear_to_srgb_channel(c.x), linear_to_srgb_channel(c.y), linear_to_srgb_channel(c.z));
}

fn srgb_to_linear(c: vec3f) -> vec3f {
    return vec3f(srgb_to_linear_channel(c.x), srgb_to_linear_channel(c.y), srgb_to_linear_channel(c.z));
}
