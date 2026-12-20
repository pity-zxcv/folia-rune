// Horizontal anamorphic streaks: bright-pass the lit+bloom image at quarter resolution,
// then three widening horizontal blurs (spreads 1, 4, 14) ping-ponging between two targets.
// The weights deliberately sum to 1.04 — the original's slight energy gain is part of the look.
// Like bloom, the result is only sampled by the lens pass, never composited fullscreen.

use bytemuck::{Pod, Zeroable};

use super::{
    SCENE_FORMAT, TargetTexture, bind_group, create_target, draw_fullscreen, float_texture_entry, fullscreen_pipeline,
    linear_sampler, sampler_entry, texture_resource, uniform_buffer, uniform_entry, write_uniforms,
};
use crate::styles::machi::fx::post::BLOOM_SCALE;
use crate::styles::machi::fx::post_passes::{STREAK_SPREADS, STREAK_THRESHOLD};

const BRIGHT_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_streak_bright.wgsl")
);
const BLUR_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_streak_blur.wgsl")
);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StreakBrightUniform {
    params: [f32; 4], // xy full-resolution texel, z threshold
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StreakBlurUniform {
    step: [f32; 4], // xy uv step
}

struct StreakTargets {
    a: TargetTexture,
    b: TargetTexture,
    bright_bind_bloom: wgpu::BindGroup,
    bright_bind_black: wgpu::BindGroup,
    blur_binds: [wgpu::BindGroup; 3],
}

pub(super) struct StreakChain {
    bright_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    bright_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    targets: Option<StreakTargets>,
}

impl StreakChain {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let bright_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-streak-bright"),
            entries: &[
                float_texture_entry(0),
                float_texture_entry(1),
                sampler_entry(2),
                uniform_entry(3, std::mem::size_of::<StreakBrightUniform>() as u64),
            ],
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-streak-blur"),
            entries: &[
                float_texture_entry(0),
                sampler_entry(1),
                uniform_entry(2, std::mem::size_of::<StreakBlurUniform>() as u64),
            ],
        });
        StreakChain {
            bright_pipeline: fullscreen_pipeline(
                device,
                "machi-streak-bright",
                BRIGHT_SHADER,
                &bright_layout,
                SCENE_FORMAT,
            ),
            blur_pipeline: fullscreen_pipeline(device, "machi-streak-blur", BLUR_SHADER, &blur_layout, SCENE_FORMAT),
            bright_layout,
            blur_layout,
            sampler: linear_sampler(device, "machi-streak-sampler"),
            targets: None,
        }
    }

    /// Quarter-resolution pair plus bind groups. The bright pass has two pre-made variants:
    /// bloom-enabled input or the black substitution when bloom is off this frame.
    pub(super) fn rebuild(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lit_view: &wgpu::TextureView,
        bloom_view: &wgpu::TextureView,
        black_view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        let w = (width as f64 / BLOOM_SCALE).round().max(1.0) as u32;
        let h = (height as f64 / BLOOM_SCALE).round().max(1.0) as u32;
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let a = create_target(device, "machi-streak-a", w, h, SCENE_FORMAT, usage);
        let b = create_target(device, "machi-streak-b", w, h, SCENE_FORMAT, usage);

        let bright_uniform =
            uniform_buffer(device, "machi-streak-bright-u", std::mem::size_of::<StreakBrightUniform>() as u64);
        write_uniforms(
            queue,
            &bright_uniform,
            &StreakBrightUniform {
                params: [1.0 / width.max(1) as f32, 1.0 / height.max(1) as f32, STREAK_THRESHOLD as f32, 0.0],
            },
        );
        let bright_bind = |bloom: &wgpu::TextureView, label: &str| {
            bind_group(
                device,
                label,
                &self.bright_layout,
                &[
                    wgpu::BindGroupEntry { binding: 0, resource: texture_resource(lit_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: texture_resource(bloom) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: bright_uniform.as_entire_binding() },
                ],
            )
        };
        let bright_bind_bloom = bright_bind(bloom_view, "machi-streak-bright-bg");
        let bright_bind_black = bright_bind(black_view, "machi-streak-bright-black-bg");

        // Chain: a → b (spread 1), b → a (spread 4), a → b (spread 14); the result rests in b.
        let sources = [&a, &b, &a];
        let blur_binds: Vec<wgpu::BindGroup> = STREAK_SPREADS
            .iter()
            .enumerate()
            .map(|(index, spread)| {
                let uniform =
                    uniform_buffer(device, "machi-streak-blur-u", std::mem::size_of::<StreakBlurUniform>() as u64);
                write_uniforms(
                    queue,
                    &uniform,
                    &StreakBlurUniform { step: [*spread as f32 / w as f32, 0.0, 0.0, 0.0] },
                );
                bind_group(
                    device,
                    "machi-streak-blur-bg",
                    &self.blur_layout,
                    &[
                        wgpu::BindGroupEntry { binding: 0, resource: texture_resource(&sources[index].view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                        wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
                    ],
                )
            })
            .collect();
        let blur_binds: [wgpu::BindGroup; 3] = blur_binds.try_into().expect("three spreads");
        self.targets = Some(StreakTargets { a, b, bright_bind_bloom, bright_bind_black, blur_binds });
    }

    pub(super) fn result_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|targets| &targets.b.view)
    }

    pub(super) fn encode(&self, encoder: &mut wgpu::CommandEncoder, bloom_enabled: bool) {
        let Some(targets) = &self.targets else { return };
        let bright = if bloom_enabled { &targets.bright_bind_bloom } else { &targets.bright_bind_black };
        draw_fullscreen(encoder, "machi-streak-bright-pass", &self.bright_pipeline, bright, &targets.a.view);
        // Pass order matches the bind group source chain: a→b, b→a, a→b.
        let destinations = [&targets.b, &targets.a, &targets.b];
        for (index, destination) in destinations.iter().enumerate() {
            draw_fullscreen(
                encoder,
                "machi-streak-blur-pass",
                &self.blur_pipeline,
                &targets.blur_binds[index],
                &destination.view,
            );
        }
    }
}
