// machi volumetric lamp cones: additive open cone shells, translated from machi/engine/fx/lightCones.ts.

struct LightConeUniforms {
    view_proj: mat4x4f,
    view: mat4x4f,
    color: vec4f,
    time_level: vec4f, // x time, y level (already includes the original's 0.55 base gain)
}

@group(0) @binding(0) var<uniform> cones: LightConeUniforms;

struct ConeVertexInput {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) gain: f32,
}

struct ConeVertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) normal_view: vec3f,
    @location(2) world: vec3f,
    @location(3) gain: f32,
}

@vertex
fn vs_light_cone(input: ConeVertexInput) -> ConeVertexOutput {
    var out: ConeVertexOutput;
    // Positions are baked into world space by fx::light_cones::merged_cone_geometry; the model
    // matrix in the original was therefore identity, so normalMatrix is just the view rotation.
    out.clip = cones.view_proj * vec4f(input.position, 1.0);
    out.uv = input.uv;
    out.normal_view = normalize((cones.view * vec4f(input.normal, 0.0)).xyz);
    out.world = input.position;
    out.gain = input.gain;
    return out;
}

fn c_hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(41.3, 289.1))) * 43758.5453);
}

fn c_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(c_hash(i), c_hash(i + vec2f(1.0, 0.0)), u.x),
        mix(c_hash(i + vec2f(0.0, 1.0)), c_hash(i + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

@fragment
fn fs_light_cone(input: ConeVertexOutput) -> @location(0) vec4f {
    // Orthographic view direction is constant in view space; +z points back toward the camera.
    let facing = abs(dot(normalize(input.normal_view), vec3f(0.0, 0.0, 1.0)));
    // Keep the power base non-negative: tiny negative interpolated uv values produce NaN on
    // some D3D backends, and the bloom pass can smear one NaN across the whole frame.
    let axial = pow(clamp(input.uv.y, 0.0, 1.0), 1.6);
    let haze = 0.7 + 0.6 * c_noise(vec2f(input.world.x * 1.3 + input.world.z, input.world.y * 2.0 - cones.time_level.x * 0.6));
    let alpha = facing * facing * axial * haze * input.gain * cones.time_level.y;
    return vec4f(cones.color.rgb * alpha, 1.0);
}
