// Bloom half of the machi post chain: the customized quarter-scale UnrealBloom —
// spread high-pass into the bright target, five separable Gaussian mip levels
// (paired taps when input resolution matches, plain taps when down-sampling), then
// the weighted composite back into horizontal target 0. The result is never added
// back fullscreen: the lens pass samples `result_view` through machiGlowed.

use bytemuck::{Pod, Zeroable};

use super::{
    BLOOM_RADIUS, BLOOM_THRESHOLD, SCENE_FORMAT, TargetTexture, bind_group, create_target, draw_fullscreen,
    float_texture_entry, fullscreen_pipeline, linear_sampler, sampler_entry, texture_resource, uniform_buffer,
    uniform_entry, write_uniforms,
};
use crate::styles::machi::fx::bloom_pass::{
    BLOOM_MIPS, HIGH_PASS_SMOOTH_WIDTH, bloom_kernel_sizes, bloom_mip_sizes, blur_taps, high_pass_spread,
};
use crate::styles::machi::fx::post::BLOOM_SCALE;

const HIGHPASS_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_bloom_highpass.wgsl")
);
const BLUR_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_bloom_blur.wgsl")
);
const COMPOSITE_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_bloom_composite.wgsl")
);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct HighPassUniform {
    params: [f32; 4], // threshold, smooth width, spread x, spread y
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BlurUniform {
    direction_invsize: [f32; 4],
    params: [f32; 4],    // center weight, tap count
    taps: [[f32; 4]; 5], // offset,weight pairs, two per vec4
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CompositeUniform {
    params: [f32; 4], // strength, radius
}

/// Pack the symmetric Gaussian taps exactly as the WGSL loop reads them: positive
/// offsets only, each sampled at ±offset with the same weight.
fn pack_blur_uniform(kernel_radius: usize, paired: bool, direction: [f32; 2], inv_size: [f32; 2]) -> BlurUniform {
    let taps = blur_taps(kernel_radius, paired);
    let mut packed = [[0.0f32; 4]; 5];
    for (index, (offset, weight)) in taps.offsets.iter().zip(taps.weights.iter()).enumerate().take(10) {
        packed[index / 2][(index % 2) * 2] = *offset as f32;
        packed[index / 2][(index % 2) * 2 + 1] = *weight as f32;
    }
    BlurUniform {
        direction_invsize: [direction[0], direction[1], inv_size[0], inv_size[1]],
        params: [taps.center as f32, taps.offsets.len() as f32, 0.0, 0.0],
        taps: packed,
    }
}

struct BloomTargets {
    bright: TargetTexture,
    horizontal: Vec<TargetTexture>,
    vertical: Vec<TargetTexture>,
    highpass_bind: wgpu::BindGroup,
    // Uniform buffers are static per size and never read after the bind groups are built;
    // the fields exist to keep the buffer handles alive.
    _highpass_uniform: wgpu::Buffer,
    blur_x_binds: Vec<wgpu::BindGroup>,
    blur_y_binds: Vec<wgpu::BindGroup>,
    _blur_x_uniforms: Vec<wgpu::Buffer>,
    _blur_y_uniforms: Vec<wgpu::Buffer>,
    composite_bind: wgpu::BindGroup,
    composite_uniform: wgpu::Buffer,
}

pub(super) struct BloomChain {
    highpass_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    highpass_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    targets: Option<BloomTargets>,
}

impl BloomChain {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let highpass_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-bloom-highpass"),
            entries: &[
                float_texture_entry(0),
                sampler_entry(1),
                uniform_entry(2, std::mem::size_of::<HighPassUniform>() as u64),
            ],
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-bloom-blur"),
            entries: &[
                float_texture_entry(0),
                sampler_entry(1),
                uniform_entry(2, std::mem::size_of::<BlurUniform>() as u64),
            ],
        });
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-bloom-composite"),
            entries: &[
                float_texture_entry(0),
                float_texture_entry(1),
                float_texture_entry(2),
                float_texture_entry(3),
                float_texture_entry(4),
                sampler_entry(5),
                uniform_entry(6, std::mem::size_of::<CompositeUniform>() as u64),
            ],
        });
        BloomChain {
            highpass_pipeline: fullscreen_pipeline(
                device,
                "machi-bloom-highpass",
                HIGHPASS_SHADER,
                &highpass_layout,
                SCENE_FORMAT,
            ),
            blur_pipeline: fullscreen_pipeline(device, "machi-bloom-blur", BLUR_SHADER, &blur_layout, SCENE_FORMAT),
            composite_pipeline: fullscreen_pipeline(
                device,
                "machi-bloom-composite",
                COMPOSITE_SHADER,
                &composite_layout,
                SCENE_FORMAT,
            ),
            highpass_layout,
            blur_layout,
            composite_layout,
            sampler: linear_sampler(device, "machi-bloom-sampler"),
            targets: None,
        }
    }

    /// Allocate the mip chain and pre-create every bind group against the lit scene texture.
    pub(super) fn rebuild(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lit_view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        let sizes = bloom_mip_sizes(width, height, BLOOM_SCALE);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let bright = create_target(device, "machi-bloom-bright", sizes[0].0, sizes[0].1, SCENE_FORMAT, usage);
        let horizontal: Vec<_> =
            sizes.iter().map(|(w, h)| create_target(device, "machi-bloom-h", *w, *h, SCENE_FORMAT, usage)).collect();
        let vertical: Vec<_> =
            sizes.iter().map(|(w, h)| create_target(device, "machi-bloom-v", *w, *h, SCENE_FORMAT, usage)).collect();

        let highpass_uniform =
            uniform_buffer(device, "machi-bloom-highpass-u", std::mem::size_of::<HighPassUniform>() as u64);
        let spread = high_pass_spread(width, height, BLOOM_SCALE);
        write_uniforms(
            queue,
            &highpass_uniform,
            &HighPassUniform {
                params: [BLOOM_THRESHOLD as f32, HIGH_PASS_SMOOTH_WIDTH as f32, spread[0] as f32, spread[1] as f32],
            },
        );
        let highpass_bind = bind_group(
            device,
            "machi-bloom-highpass-bg",
            &self.highpass_layout,
            &[
                wgpu::BindGroupEntry { binding: 0, resource: texture_resource(lit_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: highpass_uniform.as_entire_binding() },
            ],
        );

        let kernels = bloom_kernel_sizes(BLOOM_SCALE);
        let mut blur_x_binds = Vec::new();
        let mut blur_y_binds = Vec::new();
        let mut blur_x_uniforms = Vec::new();
        let mut blur_y_uniforms = Vec::new();
        for (index, ((w, h), kernel)) in sizes.iter().zip(kernels.iter()).enumerate() {
            let inv = [1.0 / *w as f32, 1.0 / *h as f32];
            // First X pass reads the same-resolution bright target (paired); later X passes read
            // the twice-as-large previous vertical output (unpaired). Y always reads same-size.
            let x_data = pack_blur_uniform(*kernel, index == 0, [1.0, 0.0], inv);
            let y_data = pack_blur_uniform(*kernel, true, [0.0, 1.0], inv);
            let x_uniform = uniform_buffer(device, "machi-bloom-bx-u", std::mem::size_of::<BlurUniform>() as u64);
            let y_uniform = uniform_buffer(device, "machi-bloom-by-u", std::mem::size_of::<BlurUniform>() as u64);
            write_uniforms(queue, &x_uniform, &x_data);
            write_uniforms(queue, &y_uniform, &y_data);
            let input_view = if index == 0 { &bright.view } else { &vertical[index - 1].view };
            blur_x_binds.push(bind_group(
                device,
                "machi-bloom-bx-bg",
                &self.blur_layout,
                &[
                    wgpu::BindGroupEntry { binding: 0, resource: texture_resource(input_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: x_uniform.as_entire_binding() },
                ],
            ));
            blur_y_binds.push(bind_group(
                device,
                "machi-bloom-by-bg",
                &self.blur_layout,
                &[
                    wgpu::BindGroupEntry { binding: 0, resource: texture_resource(&horizontal[index].view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: y_uniform.as_entire_binding() },
                ],
            ));
            blur_x_uniforms.push(x_uniform);
            blur_y_uniforms.push(y_uniform);
        }

        let composite_uniform =
            uniform_buffer(device, "machi-bloom-composite-u", std::mem::size_of::<CompositeUniform>() as u64);
        let composite_bind = bind_group(
            device,
            "machi-bloom-composite-bg",
            &self.composite_layout,
            &[
                wgpu::BindGroupEntry { binding: 0, resource: texture_resource(&vertical[0].view) },
                wgpu::BindGroupEntry { binding: 1, resource: texture_resource(&vertical[1].view) },
                wgpu::BindGroupEntry { binding: 2, resource: texture_resource(&vertical[2].view) },
                wgpu::BindGroupEntry { binding: 3, resource: texture_resource(&vertical[3].view) },
                wgpu::BindGroupEntry { binding: 4, resource: texture_resource(&vertical[4].view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 6, resource: composite_uniform.as_entire_binding() },
            ],
        );
        self.targets = Some(BloomTargets {
            bright,
            horizontal,
            vertical,
            highpass_bind,
            _highpass_uniform: highpass_uniform,
            blur_x_binds,
            blur_y_binds,
            _blur_x_uniforms: blur_x_uniforms,
            _blur_y_uniforms: blur_y_uniforms,
            composite_bind,
            composite_uniform,
        });
    }

    /// The composited bloom texture (horizontal target 0), strength already multiplied in.
    pub(super) fn result_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|targets| &targets.horizontal[0].view)
    }

    pub(super) fn encode(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, strength: f32) {
        let Some(targets) = &self.targets else { return };
        write_uniforms(
            queue,
            &targets.composite_uniform,
            &CompositeUniform { params: [strength, BLOOM_RADIUS as f32, 0.0, 0.0] },
        );
        draw_fullscreen(
            encoder,
            "machi-bloom-highpass-pass",
            &self.highpass_pipeline,
            &targets.highpass_bind,
            &targets.bright.view,
        );
        for index in 0..BLOOM_MIPS {
            draw_fullscreen(
                encoder,
                "machi-bloom-x-pass",
                &self.blur_pipeline,
                &targets.blur_x_binds[index],
                &targets.horizontal[index].view,
            );
            draw_fullscreen(
                encoder,
                "machi-bloom-y-pass",
                &self.blur_pipeline,
                &targets.blur_y_binds[index],
                &targets.vertical[index].view,
            );
        }
        draw_fullscreen(
            encoder,
            "machi-bloom-composite-pass",
            &self.composite_pipeline,
            &targets.composite_bind,
            &targets.horizontal[0].view,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_uniform_packing_pairs_offsets_and_weights() {
        let packed = pack_blur_uniform(3, true, [1.0, 0.0], [0.5, 0.25]);
        let taps = blur_taps(3, true);
        assert_eq!(packed.params[1], taps.offsets.len() as f32);
        assert!((packed.direction_invsize[2] - 0.5).abs() < 1e-6);
        for (index, offset) in taps.offsets.iter().enumerate() {
            assert!((packed.taps[index / 2][(index % 2) * 2] - *offset as f32).abs() < 1e-6);
            assert!((packed.taps[index / 2][(index % 2) * 2 + 1] - taps.weights[index] as f32).abs() < 1e-6);
        }
    }

    #[test]
    fn blur_uniform_never_exceeds_wgsl_loop_cap() {
        // Kernel radius 11 unpaired is the widest case: 10 taps, exactly the loop cap.
        let packed = pack_blur_uniform(11, false, [1.0, 0.0], [1.0, 1.0]);
        assert!(packed.params[1] <= 10.0);
    }
}
