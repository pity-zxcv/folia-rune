// machi directional shadow depth pass: instanced mesh positions transformed by the sun/moon
// orthographic camera. Only position and the model matrix participate; normals, material
// colour and lighting are irrelevant to the depth texture.

struct ShadowLighting {
    view_proj: mat4x4f,
    shadow_view_proj: mat4x4f,
}

@group(0) @binding(0) var<uniform> lighting: ShadowLighting;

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
    @location(10) params: vec4f,
}

@vertex
fn vs_shadow(input: VertexInput) -> @builtin(position) vec4f {
    let model = mat4x4f(input.model_0, input.model_1, input.model_2, input.model_3);
    return lighting.shadow_view_proj * model * vec4f(input.position, 1.0);
}
