// The tilt-shift lens chain — the heart of machi's miniature look. Prefilter halves the
// lit HDR frame into bokeh-chain level 0 (colour in rgb, widest signed CoC in alpha);
// downsample steps repeat to the level `resolve_machi_bokeh_level` picked; the golden-angle
// disc gather separates background/foreground coverage; a small tent blur hides the sample
// grain; the full-resolution final pass blends sharp/bokeh by own CoC and foreground coverage,
// then applies chromatic aberration, stars, vignette, grain, fade, Neutral tone mapping and
// the sRGB OETF — the output is display-ready and lands in the Rgba8Unorm display target.

use bytemuck::{Pod, Zeroable};

use super::{
    DISPLAY_FORMAT, SCENE_FORMAT, TargetTexture, bind_group, create_target, depth_texture_entry, draw_fullscreen,
    float_texture_entry, fullscreen_pipeline, linear_sampler, sampler_entry, texture_resource, uniform_buffer,
    uniform_entry, write_uniforms,
};
use crate::styles::machi::fx::lens_pass::{LEVELS, LensConfiguration, lens_chain_sizes};

const PREFILTER_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_lens_prefilter.wgsl")
);
const DOWNSAMPLE_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_lens_downsample.wgsl")
);
const GATHER_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_lens_gather.wgsl")
);
const TENT_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_lens_tent.wgsl")
);
const FINAL_SHADER: &str = concat!(
    include_str!("../../../shaders/machi/post_common.wgsl"),
    include_str!("../../../shaders/machi/post_lens_final.wgsl")
);

/// Bokeh-source slot meaning "the sharp lit texture", used when DoF is inactive.
const LIT_SLOT: usize = LEVELS;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PrefilterUniform {
    coc0: [f32; 4],   // depth range, focus, focus band, focus falloff
    coc1: [f32; 4],   // depth CoC radius px, tilt radius px
    texel: [f32; 4],  // xy full-resolution texel
    streak: [f32; 4], // rgb tint, a strength
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SmallTexelUniform {
    texel: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GatherUniform {
    texel_max: [f32; 4], // xy texel, z max CoC in mip pixels, w level scale
    params: [f32; 4],    // x tap count
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LensFinalUniform {
    coc0: [f32; 4],
    coc1: [f32; 4],   // coc radius px, tilt radius px, dof mix
    blend: [f32; 4],  // xy blend window, z aberration, w vignette
    grade0: [f32; 4], // grain, stars, fade, time
    grade1: [f32; 4], // aspect
    streak: [f32; 4],
}

/// The prefilter/final CoC packing shared by both shaders — one uniform math, tested once.
pub(super) fn pack_coc(config: &LensConfiguration) -> ([f32; 4], [f32; 4]) {
    (
        [config.depth_range as f32, config.focus as f32, config.focus_band as f32, config.focus_falloff as f32],
        [config.coc_radius_px as f32, config.tilt_radius_px as f32, config.dof_mix as f32, 0.0],
    )
}

struct LensTargets {
    chain: Vec<TargetTexture>,
    gathered: Vec<TargetTexture>,
    smoothed: Vec<TargetTexture>,
    prefilter_binds: Vec<wgpu::BindGroup>, // [bloom_bit*2 + streak_bit]
    prefilter_uniform: wgpu::Buffer,
    downsample_binds: Vec<wgpu::BindGroup>, // index 1..LEVELS, reading chain[index-1]
    gather_binds: Vec<wgpu::BindGroup>,
    gather_uniforms: Vec<wgpu::Buffer>,
    tent_binds: Vec<wgpu::BindGroup>,
    final_binds: Vec<wgpu::BindGroup>, // [bokeh_slot * 4 + bloom_bit*2 + streak_bit]
    final_uniform: wgpu::Buffer,
}

pub(super) struct LensChain {
    prefilter_pipeline: wgpu::RenderPipeline,
    downsample_pipeline: wgpu::RenderPipeline,
    gather_pipeline: wgpu::RenderPipeline,
    tent_pipeline: wgpu::RenderPipeline,
    final_pipeline: wgpu::RenderPipeline,
    prefilter_layout: wgpu::BindGroupLayout,
    small_layout: wgpu::BindGroupLayout,
    gather_layout: wgpu::BindGroupLayout,
    final_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    aspect: f32,
    size: (u32, u32),
    targets: Option<LensTargets>,
}

impl LensChain {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let prefilter_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-lens-prefilter"),
            entries: &[
                float_texture_entry(0),
                float_texture_entry(1),
                float_texture_entry(2),
                depth_texture_entry(3),
                sampler_entry(4),
                uniform_entry(5, std::mem::size_of::<PrefilterUniform>() as u64),
            ],
        });
        let small_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-lens-small"),
            entries: &[
                float_texture_entry(0),
                sampler_entry(1),
                uniform_entry(2, std::mem::size_of::<SmallTexelUniform>() as u64),
            ],
        });
        let gather_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-lens-gather"),
            entries: &[
                float_texture_entry(0),
                sampler_entry(1),
                uniform_entry(2, std::mem::size_of::<GatherUniform>() as u64),
            ],
        });
        let final_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("machi-lens-final"),
            entries: &[
                float_texture_entry(0),
                float_texture_entry(1),
                float_texture_entry(2),
                float_texture_entry(3),
                depth_texture_entry(4),
                sampler_entry(5),
                uniform_entry(6, std::mem::size_of::<LensFinalUniform>() as u64),
            ],
        });
        LensChain {
            prefilter_pipeline: fullscreen_pipeline(
                device,
                "machi-lens-prefilter",
                PREFILTER_SHADER,
                &prefilter_layout,
                SCENE_FORMAT,
            ),
            downsample_pipeline: fullscreen_pipeline(
                device,
                "machi-lens-downsample",
                DOWNSAMPLE_SHADER,
                &small_layout,
                SCENE_FORMAT,
            ),
            gather_pipeline: fullscreen_pipeline(
                device,
                "machi-lens-gather",
                GATHER_SHADER,
                &gather_layout,
                SCENE_FORMAT,
            ),
            tent_pipeline: fullscreen_pipeline(device, "machi-lens-tent", TENT_SHADER, &small_layout, SCENE_FORMAT),
            final_pipeline: fullscreen_pipeline(
                device,
                "machi-lens-final",
                FINAL_SHADER,
                &final_layout,
                DISPLAY_FORMAT,
            ),
            prefilter_layout,
            small_layout,
            gather_layout,
            final_layout,
            sampler: linear_sampler(device, "machi-lens-sampler"),
            aspect: 16.0 / 9.0,
            size: (0, 0),
            targets: None,
        }
    }

    /// Allocate the bokeh mip chain plus per-level work pair, and pre-create every bind-group
    /// variant: glow combos (bloom/streak real-or-black) and bokeh slots (one per level, plus
    /// the lit fallback for inactive DoF). Runtime switching is then free of allocation.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn rebuild(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lit_view: &wgpu::TextureView,
        bloom_view: &wgpu::TextureView,
        streak_view: &wgpu::TextureView,
        black_view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        self.aspect = width as f32 / height.max(1) as f32;
        self.size = (width, height);
        let sizes = lens_chain_sizes(width, height);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let chain: Vec<_> = sizes
            .iter()
            .map(|(w, h)| create_target(device, "machi-bokeh-chain", *w, *h, SCENE_FORMAT, usage))
            .collect();
        let gathered: Vec<_> = sizes
            .iter()
            .map(|(w, h)| create_target(device, "machi-bokeh-gathered", *w, *h, SCENE_FORMAT, usage))
            .collect();
        let smoothed: Vec<_> = sizes
            .iter()
            .map(|(w, h)| create_target(device, "machi-bokeh-smoothed", *w, *h, SCENE_FORMAT, usage))
            .collect();

        let prefilter_uniform =
            uniform_buffer(device, "machi-lens-prefilter-u", std::mem::size_of::<PrefilterUniform>() as u64);
        let glows = [(true, true), (true, false), (false, true), (false, false)];
        // Combo bit convention: bit1 = bloom enabled, bit0 = streak enabled.
        let combo_index =
            |bloom_on: bool, streak_on: bool| (if bloom_on { 2 } else { 0 }) + if streak_on { 1 } else { 0 };
        let mut prefilter_binds: Vec<Option<wgpu::BindGroup>> = (0..4).map(|_| None).collect();
        for (bloom_on, streak_on) in glows {
            let bloom_binding = if bloom_on { bloom_view } else { black_view };
            let streak_binding = if streak_on { streak_view } else { black_view };
            prefilter_binds[combo_index(bloom_on, streak_on)] = Some(bind_group(
                device,
                "machi-lens-prefilter-bg",
                &self.prefilter_layout,
                &[
                    wgpu::BindGroupEntry { binding: 0, resource: texture_resource(lit_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: texture_resource(bloom_binding) },
                    wgpu::BindGroupEntry { binding: 2, resource: texture_resource(streak_binding) },
                    wgpu::BindGroupEntry { binding: 3, resource: texture_resource(depth_view) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 5, resource: prefilter_uniform.as_entire_binding() },
                ],
            ));
        }

        let mut downsample_binds = Vec::new();
        for index in 1..LEVELS {
            let uniform =
                uniform_buffer(device, "machi-lens-downsample-u", std::mem::size_of::<SmallTexelUniform>() as u64);
            let (sw, sh) = sizes[index - 1];
            write_uniforms(queue, &uniform, &SmallTexelUniform { texel: [1.0 / sw as f32, 1.0 / sh as f32, 0.0, 0.0] });
            downsample_binds.push(bind_group(
                device,
                "machi-lens-downsample-bg",
                &self.small_layout,
                &[
                    wgpu::BindGroupEntry { binding: 0, resource: texture_resource(&chain[index - 1].view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
                ],
            ));
        }

        let mut gather_binds = Vec::new();
        let mut gather_uniforms = Vec::new();
        let mut tent_binds = Vec::new();
        for (index, (w, h)) in sizes.iter().enumerate() {
            let gather_uniform =
                uniform_buffer(device, "machi-lens-gather-u", std::mem::size_of::<GatherUniform>() as u64);
            write_uniforms(
                queue,
                &gather_uniform,
                &GatherUniform { texel_max: [1.0 / *w as f32, 1.0 / *h as f32, 0.0, 0.0], params: [0.0; 4] },
            );
            gather_binds.push(bind_group(
                device,
                "machi-lens-gather-bg",
                &self.gather_layout,
                &[
                    wgpu::BindGroupEntry { binding: 0, resource: texture_resource(&chain[index].view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: gather_uniform.as_entire_binding() },
                ],
            ));
            gather_uniforms.push(gather_uniform);
            let tent_uniform =
                uniform_buffer(device, "machi-lens-tent-u", std::mem::size_of::<SmallTexelUniform>() as u64);
            write_uniforms(
                queue,
                &tent_uniform,
                &SmallTexelUniform { texel: [1.0 / *w as f32, 1.0 / *h as f32, 0.0, 0.0] },
            );
            tent_binds.push(bind_group(
                device,
                "machi-lens-tent-bg",
                &self.small_layout,
                &[
                    wgpu::BindGroupEntry { binding: 0, resource: texture_resource(&gathered[index].view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: tent_uniform.as_entire_binding() },
                ],
            ));
        }

        let final_uniform =
            uniform_buffer(device, "machi-lens-final-u", std::mem::size_of::<LensFinalUniform>() as u64);
        let mut final_binds: Vec<Option<wgpu::BindGroup>> = (0..(LEVELS + 1) * 4).map(|_| None).collect();
        for slot in 0..=LEVELS {
            let bokeh_view = if slot == LIT_SLOT { lit_view } else { &smoothed[slot].view };
            for (bloom_on, streak_on) in glows {
                let bloom_binding = if bloom_on { bloom_view } else { black_view };
                let streak_binding = if streak_on { streak_view } else { black_view };
                final_binds[slot * 4 + combo_index(bloom_on, streak_on)] = Some(bind_group(
                    device,
                    "machi-lens-final-bg",
                    &self.final_layout,
                    &[
                        wgpu::BindGroupEntry { binding: 0, resource: texture_resource(lit_view) },
                        wgpu::BindGroupEntry { binding: 1, resource: texture_resource(bloom_binding) },
                        wgpu::BindGroupEntry { binding: 2, resource: texture_resource(streak_binding) },
                        wgpu::BindGroupEntry { binding: 3, resource: texture_resource(bokeh_view) },
                        wgpu::BindGroupEntry { binding: 4, resource: texture_resource(depth_view) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                        wgpu::BindGroupEntry { binding: 6, resource: final_uniform.as_entire_binding() },
                    ],
                ));
            }
        }

        self.targets = Some(LensTargets {
            chain,
            gathered,
            smoothed,
            prefilter_binds: prefilter_binds.into_iter().map(|bind| bind.expect("all four combos")).collect(),
            prefilter_uniform,
            downsample_binds,
            gather_binds,
            gather_uniforms,
            tent_binds,
            final_binds: final_binds.into_iter().map(|bind| bind.expect("all slot combos")).collect(),
            final_uniform,
        });
    }

    /// Record the lens chain into `encoder` ending at `display_view`, the Rgba8Unorm target
    /// the output chain reads.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        display_view: &wgpu::TextureView,
        config: &LensConfiguration,
        bloom_enabled: bool,
        streaks_enabled: bool,
        streak_strength: f32,
        streak_tint: [f64; 3],
    ) {
        let Some(targets) = &self.targets else { return };
        let combo = (if bloom_enabled { 2 } else { 0 }) + if streaks_enabled { 1 } else { 0 };
        let streak = [streak_tint[0] as f32, streak_tint[1] as f32, streak_tint[2] as f32, streak_strength];
        let (coc0, coc1) = pack_coc(config);
        let (width, height) = self.size;

        let mut bokeh_slot = LIT_SLOT;
        if config.dof_active {
            write_uniforms(
                queue,
                &targets.prefilter_uniform,
                &PrefilterUniform { coc0, coc1, texel: [1.0 / width as f32, 1.0 / height as f32, 0.0, 0.0], streak },
            );
            let level = config.bokeh.level.min(LEVELS - 1);
            draw_fullscreen(
                encoder,
                "machi-lens-prefilter-pass",
                &self.prefilter_pipeline,
                &targets.prefilter_binds[combo],
                &targets.chain[0].view,
            );
            for index in 1..=level {
                draw_fullscreen(
                    encoder,
                    "machi-lens-downsample-pass",
                    &self.downsample_pipeline,
                    &targets.downsample_binds[index - 1],
                    &targets.chain[index].view,
                );
            }
            let (w, h) = targets.chain[level].size;
            write_uniforms(
                queue,
                &targets.gather_uniforms[level],
                &GatherUniform {
                    texel_max: [
                        1.0 / w as f32,
                        1.0 / h as f32,
                        config.bokeh.level_coc as f32,
                        config.bokeh.scale as f32,
                    ],
                    params: [config.bokeh.taps as f32, 0.0, 0.0, 0.0],
                },
            );
            draw_fullscreen(
                encoder,
                "machi-lens-gather-pass",
                &self.gather_pipeline,
                &targets.gather_binds[level],
                &targets.gathered[level].view,
            );
            draw_fullscreen(
                encoder,
                "machi-lens-tent-pass",
                &self.tent_pipeline,
                &targets.tent_binds[level],
                &targets.smoothed[level].view,
            );
            bokeh_slot = level;
        }

        write_uniforms(
            queue,
            &targets.final_uniform,
            &LensFinalUniform {
                coc0,
                coc1,
                blend: [
                    config.blend[0] as f32,
                    config.blend[1] as f32,
                    config.aberration as f32,
                    config.vignette as f32,
                ],
                grade0: [config.grain as f32, config.stars as f32, config.fade as f32, config.time as f32],
                grade1: [self.aspect, 0.0, 0.0, 0.0],
                streak,
            },
        );
        draw_fullscreen(
            encoder,
            "machi-lens-final-pass",
            &self.final_pipeline,
            &targets.final_binds[bokeh_slot * 4 + combo],
            display_view,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::fx::lens_pass::{MachiLensSettings, configure_lens};

    #[test]
    fn coc_uniform_packing_matches_configure_output() {
        let settings = MachiLensSettings {
            focus: 59.9,
            focus_band: 3.0,
            focus_falloff: 7.0,
            coc: 0.02,
            tilt: 0.01,
            aberration: 0.014,
            vignette: 0.55,
            grain: 0.032,
            stars: Some(0.5),
            fade: Some(1.0),
        };
        let config = configure_lens(settings, 1080.0, 199.9, 4.0, true);
        let (coc0, coc1) = pack_coc(&config);
        assert!((coc0[0] - 199.9).abs() < 1e-4);
        assert!((coc0[1] - 59.9).abs() < 1e-4);
        assert!((coc1[0] - 21.6).abs() < 1e-3, "coc × height in px");
        assert!((coc1[1] - 10.8).abs() < 1e-3);
        assert!((coc1[2] - 1.0).abs() < 1e-6, "active dof has full mix");
    }

    #[test]
    fn blend_window_tracks_bokeh_scale() {
        let settings = MachiLensSettings {
            focus: 60.0,
            focus_band: 3.0,
            focus_falloff: 7.0,
            coc: 0.012,
            tilt: 0.0,
            aberration: 0.014,
            vignette: 0.55,
            grain: 0.032,
            stars: None,
            fade: None,
        };
        let config = configure_lens(settings, 1080.0, 199.9, 0.0, true);
        assert!((config.blend[0] * 3.0 - config.blend[1]).abs() < 1e-9, "upper edge is 3× the lower");
    }
}
