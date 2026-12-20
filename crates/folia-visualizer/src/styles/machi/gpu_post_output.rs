// The final step onto the output view: FXAA (three.js r185 exact port) in display-encoded
// sRGB space, or a straight copy when post AA is off. SMAA is deferred and falls back to the
// copy path. When the output view is an sRGB texture format, the shader converts the
// display-encoded input back to linear so the hardware encoder reproduces the same bytes.

use bytemuck::{Pod, Zeroable};

use super::{
    bind_group, draw_fullscreen, float_texture_entry, fullscreen_pipeline, linear_sampler, sampler_entry,
    texture_resource, uniform_buffer, uniform_entry, write_uniforms,
};
use crate::styles::machi::quality::PostAA;

const FXAA_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_fxaa.wgsl")
);
const COPY_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_copy.wgsl")
);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OutputUniform {
    params: [f32; 4], // xy texel, z output target is hardware-sRGB
}

struct OutputTargets {
    bind: wgpu::BindGroup,
}

pub(super) struct OutputChain {
    fxaa_pipeline: wgpu::RenderPipeline,
    copy_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    targets: Option<OutputTargets>,
}

impl OutputChain {
    pub(super) fn new(device: &wgpu::Device, output_format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-post-output"),
            entries: &[
                float_texture_entry(0),
                sampler_entry(1),
                uniform_entry(2, std::mem::size_of::<OutputUniform>() as u64),
            ],
        });
        OutputChain {
            fxaa_pipeline: fullscreen_pipeline(device, "machi-post-fxaa", FXAA_SHADER, &layout, output_format),
            copy_pipeline: fullscreen_pipeline(device, "machi-post-copy", COPY_SHADER, &layout, output_format),
            layout,
            sampler: linear_sampler(device, "machi-post-output-sampler"),
            targets: None,
        }
    }

    /// One shared bind group works for both pipelines: identical layouts, one uniform.
    pub(super) fn rebuild(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        display_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        output_is_srgb: bool,
    ) {
        let uniform = uniform_buffer(device, "machi-post-output-u", std::mem::size_of::<OutputUniform>() as u64);
        write_uniforms(
            queue,
            &uniform,
            &OutputUniform {
                params: [
                    1.0 / width.max(1) as f32,
                    1.0 / height.max(1) as f32,
                    if output_is_srgb { 1.0 } else { 0.0 },
                    0.0,
                ],
            },
        );
        let bind = bind_group(
            device,
            "machi-post-output-bg",
            &self.layout,
            &[
                wgpu::BindGroupEntry { binding: 0, resource: texture_resource(display_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
            ],
        );
        self.targets = Some(OutputTargets { bind });
    }

    pub(super) fn encode(
        &self,
        _queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output_view: &wgpu::TextureView,
        post_aa: PostAA,
    ) {
        let Some(targets) = &self.targets else { return };
        match post_aa {
            PostAA::Fxaa => {
                draw_fullscreen(encoder, "machi-post-fxaa-pass", &self.fxaa_pipeline, &targets.bind, output_view)
            }
            // SMAA is deferred: the copy path keeps the image correct (just un-antialiased beyond
            // what the DoF/bloom chain itself softens) until the SMAA milestone lands.
            PostAA::None | PostAA::Smaa => {
                draw_fullscreen(encoder, "machi-post-copy-pass", &self.copy_pipeline, &targets.bind, output_view)
            }
        }
    }
}
