// Tempera's scene-level post chain: lens warp, grain+contrast grade, RGB shift, vignette,
// then the shape-carry transition blur. The GLSL passes are shared with sonnet in the
// original; the Rust port reuses sonnet's WGSL translations behind a tempera-owned ping-pong
// chain. Passes render only while active — the transition blur is never a parked no-op,
// matching temperaSceneFilters.ts.

const LENS_WGSL: &str = include_str!("../../../shaders/sonnet/lens.wgsl");
const PRINT_WGSL: &str = include_str!("../../../shaders/sonnet/print.wgsl");
const GRADE_WGSL: &str = include_str!("../../../shaders/sonnet/grade.wgsl");
const BLUR_WGSL: &str = include_str!("../../../shaders/sonnet/blur.wgsl");
const COMPOSITE_WGSL: &str = include_str!("../../../shaders/tempera/composite.wgsl");
const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SLOT: u64 = 256;
const SLOT_LENS: u32 = 0;
const SLOT_GRADE: u32 = 1;
const SLOT_RGB: u32 = 2;
const SLOT_VIGNETTE: u32 = 3;
const SLOT_COPY: u32 = 4;

/// Scene-wide print/post treatment amounts, resolved from tuning every frame.
#[derive(Debug, Clone, Copy)]
pub struct Post {
    pub lens_distortion: f32,
    pub grain: f32,
    pub contrast: f32,
    pub rgb_shift: f32,
    pub vignette: f32,
    pub grain_seed: f32,
    /// Post-pass texture scale: 1 inherits the scene resolution, lower values compress it.
    pub texture_scale: f32,
}

impl Default for Post {
    fn default() -> Self {
        Self {
            lens_distortion: 0.0,
            grain: 0.0,
            contrast: 0.0,
            rgb_shift: 0.0,
            vignette: 0.0,
            grain_seed: 0.0,
            texture_scale: 1.0,
        }
    }
}

impl Post {
    pub fn active(self) -> bool {
        self.lens_distortion > 0.0
            || self.grain > 0.0
            || self.contrast > 0.0
            || self.rgb_shift > 0.0
            || self.vignette > 0.0
    }
}

struct Targets {
    _post_a: wgpu::Texture,
    post_a_view: wgpu::TextureView,
    _post_b: wgpu::Texture,
    post_b_view: wgpu::TextureView,
    post_bind_a: wgpu::BindGroup,
    post_bind_b: wgpu::BindGroup,
    scene_bind: wgpu::BindGroup,
    _blur_a: wgpu::Texture,
    blur_a_view: wgpu::TextureView,
    _blur_b: wgpu::Texture,
    blur_b_view: wgpu::TextureView,
    blur_h_a: wgpu::BindGroup,
    blur_h_b: wgpu::BindGroup,
    blur_v: wgpu::BindGroup,
    blur_copy: wgpu::BindGroup,
    size: [u32; 2],
    generation: u64,
    post_size: [u32; 2],
    blur_size: [u32; 2],
}

pub struct PostChain {
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    lens: wgpu::RenderPipeline,
    grade: wgpu::RenderPipeline,
    rgb: wgpu::RenderPipeline,
    vignette: wgpu::RenderPipeline,
    copy_scene: wgpu::RenderPipeline,
    composite_output: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    blur_layout: wgpu::BindGroupLayout,
    blur_h: wgpu::Buffer,
    blur_v: wgpu::Buffer,
    sampler: wgpu::Sampler,
    targets: Option<Targets>,
}

fn texture(device: &wgpu::Device, label: &str, size: [u32; 2]) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SCENE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

impl PostChain {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-tempera-post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-tempera-post"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let lens_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tempera-lens"),
            source: wgpu::ShaderSource::Wgsl(LENS_WGSL.into()),
        });
        let print_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tempera-print"),
            source: wgpu::ShaderSource::Wgsl(PRINT_WGSL.into()),
        });
        let grade_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tempera-grade"),
            source: wgpu::ShaderSource::Wgsl(GRADE_WGSL.into()),
        });
        let make = |module: &wgpu::ShaderModule, entry: &str, format: wgpu::TextureFormat, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let lens = make(&lens_module, "fs_main", SCENE_FORMAT, "folia-tempera-lens");
        let grade = make(&grade_module, "fs_main", SCENE_FORMAT, "folia-tempera-grade");
        let rgb = make(&print_module, "fs_rgb_shift", SCENE_FORMAT, "folia-tempera-rgb");
        let vignette = make(&print_module, "fs_vignette", SCENE_FORMAT, "folia-tempera-vignette");
        let copy_scene = make(&grade_module, "fs_copy", SCENE_FORMAT, "folia-tempera-copy-scene");
        let composite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tempera-composite"),
            source: wgpu::ShaderSource::Wgsl(COMPOSITE_WGSL.into()),
        });
        let composite_output = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-tempera-composite-output"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &composite_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tempera-post"),
            size: SLOT * 5,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let blur_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-tempera-blur"),
            source: wgpu::ShaderSource::Wgsl(BLUR_WGSL.into()),
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-tempera-blur"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blur_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("folia-tempera-blur"),
            bind_group_layouts: &[Some(&blur_layout)],
            immediate_size: 0,
        });
        let blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("folia-tempera-blur"),
            layout: Some(&blur_pl),
            vertex: wgpu::VertexState {
                module: &blur_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &blur_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let blur_h = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tempera-blur-h"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let blur_v = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-tempera-blur-v"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-tempera-post"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            layout,
            uniform,
            lens,
            grade,
            rgb,
            vignette,
            copy_scene,
            composite_output,
            blur_pipeline,
            blur_layout,
            blur_h,
            blur_v,
            sampler,
            targets: None,
        }
    }

    fn bind_post(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-tempera-post"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.uniform,
                        offset: 0,
                        size: std::num::NonZeroU64::new(48),
                    }),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }

    fn bind_blur(&self, device: &wgpu::Device, uniform: &wgpu::Buffer, view: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-tempera-blur"),
            layout: &self.blur_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }

    pub fn release_targets(&mut self) {
        self.targets = None;
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene_view: &wgpu::TextureView,
        size: [u32; 2],
        post: Post,
        transition_blur: f32,
        alpha: f32,
        generation: u64,
    ) {
        let needed = post.active() || transition_blur > 0.01;
        let scale = if needed { post.texture_scale.clamp(0.25, 1.0) } else { 1.0 };
        let post_size =
            [(size[0] as f32 * scale).round().max(1.0) as u32, (size[1] as f32 * scale).round().max(1.0) as u32];
        let blur_scale = if transition_blur > 0.01 { 0.5 } else { 1.0 };
        let blur_size = [
            (post_size[0] as f32 * blur_scale).round().max(1.0) as u32,
            (post_size[1] as f32 * blur_scale).round().max(1.0) as u32,
        ];
        if self.targets.as_ref().is_none_or(|t| {
            t.size != size || t.generation != generation || t.post_size != post_size || t.blur_size != blur_size
        }) {
            let post_a = texture(device, "folia-tempera-post-a", post_size);
            let post_b = texture(device, "folia-tempera-post-b", post_size);
            let blur_a = texture(device, "folia-tempera-blur-a", blur_size);
            let blur_b = texture(device, "folia-tempera-blur-b", blur_size);
            let post_a_view = post_a.create_view(&Default::default());
            let post_b_view = post_b.create_view(&Default::default());
            let blur_a_view = blur_a.create_view(&Default::default());
            let blur_b_view = blur_b.create_view(&Default::default());
            let post_bind_a = self.bind_post(device, &post_a_view);
            let post_bind_b = self.bind_post(device, &post_b_view);
            let scene_bind = self.bind_post(device, scene_view);
            let blur_h_a = self.bind_blur(device, &self.blur_h, &post_a_view);
            let blur_h_b = self.bind_blur(device, &self.blur_h, &post_b_view);
            let blur_v = self.bind_blur(device, &self.blur_v, &blur_a_view);
            let blur_copy = self.bind_post(device, &blur_b_view);
            self.targets = Some(Targets {
                _post_a: post_a,
                post_a_view,
                _post_b: post_b,
                post_b_view,
                post_bind_a,
                post_bind_b,
                scene_bind,
                _blur_a: blur_a,
                blur_a_view,
                _blur_b: blur_b,
                blur_b_view,
                blur_h_a,
                blur_h_b,
                blur_v,
                blur_copy,
                size,
                generation,
                post_size,
                blur_size,
            });
        }
        let frame = [post_size[0] as f32, post_size[1] as f32, 1.0 / post_size[0] as f32, 1.0 / post_size[1] as f32];
        let output = [0.0, 0.0, post_size[0] as f32, post_size[1] as f32];
        let write = |slot: u32, values: [f32; 4]| {
            let mut data = [0.0f32; 12];
            data[0..4].copy_from_slice(&frame);
            data[4..8].copy_from_slice(&output);
            data[8..12].copy_from_slice(&values);
            queue.write_buffer(&self.uniform, u64::from(slot) * SLOT, bytemuck::cast_slice(&data));
        };
        write(SLOT_LENS, [post.lens_distortion, 0.0, 0.0, 0.0]);
        write(SLOT_GRADE, [post.grain, post.contrast, post.grain_seed, 0.0]);
        write(SLOT_RGB, [post.rgb_shift, 0.0, 0.0, 0.0]);
        write(SLOT_VIGNETTE, [post.vignette, 0.0, 0.0, 0.0]);
        write(SLOT_COPY, [alpha, 0.0, 0.0, 0.0]);
        let texel = [1.0 / blur_size[0] as f32, 1.0 / blur_size[1] as f32];
        queue.write_buffer(&self.blur_h, 0, bytemuck::cast_slice(&[texel[0], texel[1], transition_blur, 1.0]));
        queue.write_buffer(&self.blur_v, 0, bytemuck::cast_slice(&[texel[0], texel[1], transition_blur, 0.0]));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip: [u32; 4],
        post: Post,
        transition_blur: f32,
    ) {
        let Some(targets) = &self.targets else { return };
        let pass = |encoder: &mut wgpu::CommandEncoder,
                    pipeline: &wgpu::RenderPipeline,
                    bind: &wgpu::BindGroup,
                    slot: u32,
                    view: &wgpu::TextureView,
                    label: &'static str| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                multiview_mask: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[slot * SLOT as u32]);
            pass.draw(0..3, 0..1);
        };
        // First copy the finished scene into the post-sized A target. This is also the
        // compression point: every following pass works at the compressed pass resolution.
        pass(
            encoder,
            &self.copy_scene,
            &targets.scene_bind,
            SLOT_COPY,
            &targets.post_a_view,
            "folia-tempera-post-input",
        );
        let mut a_is_source = true;
        let run_post =
            |encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, slot: u32, a_is_source: &mut bool| {
                let (bind, view) = if *a_is_source {
                    (&targets.post_bind_a, &targets.post_b_view)
                } else {
                    (&targets.post_bind_b, &targets.post_a_view)
                };
                pass(encoder, pipeline, bind, slot, view, "folia-tempera-post-pass");
                *a_is_source = !*a_is_source;
            };
        if post.lens_distortion > 0.0 {
            run_post(encoder, &self.lens, SLOT_LENS, &mut a_is_source);
        }
        if post.grain > 0.0 || post.contrast > 0.0 {
            run_post(encoder, &self.grade, SLOT_GRADE, &mut a_is_source);
        }
        if post.rgb_shift > 0.0 {
            run_post(encoder, &self.rgb, SLOT_RGB, &mut a_is_source);
        }
        if post.vignette > 0.0 {
            run_post(encoder, &self.vignette, SLOT_VIGNETTE, &mut a_is_source);
        }

        let mut final_is_blur = false;
        if transition_blur > 0.01 {
            let horizontal = if a_is_source { &targets.blur_h_a } else { &targets.blur_h_b };
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-tempera-transition-blur-h"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.blur_a_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    multiview_mask: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&self.blur_pipeline);
                pass.set_bind_group(0, horizontal, &[]);
                pass.draw(0..3, 0..1);
            }
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("folia-tempera-transition-blur-v"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.blur_b_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    multiview_mask: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&self.blur_pipeline);
                pass.set_bind_group(0, &targets.blur_v, &[]);
                pass.draw(0..3, 0..1);
            }
            final_is_blur = true;
        }
        let (bind, view) = if final_is_blur {
            (&targets.blur_copy, target)
        } else if a_is_source {
            (&targets.post_bind_a, target)
        } else {
            (&targets.post_bind_b, target)
        };
        // The final blit is the only pass writing the surface, so it respects the clip rect.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-tempera-post-output"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                multiview_mask: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
            pass.set_pipeline(&self.composite_output);
            pass.set_bind_group(0, bind, &[SLOT_COPY * SLOT as u32]);
            pass.draw(0..3, 0..1);
        }
    }
}
