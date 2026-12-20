//! The wgpu pipeline: two passes mirroring the original's three.js setup. The field pass draws
//! glyph quads and shape instances additively into a half-float MRT target (R ink, G halftone
//! tone, B accent ink; the second attachment accumulates tint color × amount). The develop pass
//! then thresholds, halftones and grains the field onto the iced target.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use bytemuck::{Pod, Zeroable};
use folia_visualizer_core as vcore;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::primitive::CorePrimitive as ShaderPrimitive;

use super::runtime::{CueSet, VERTEX_STRIDE};
use super::shapes::SHAPE_CAPACITY;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GlyphUniforms {
    pub view_proj: [[f32; 4]; 4],
    /// time, reveal, melt, pop.
    pub timing: [f32; 4],
    /// quantized shake time, wobble.
    pub shake: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct ShapeUniforms {
    pub view_proj: [[f32; 4]; 4],
    /// quantized time, wobble.
    pub timing: [f32; 4],
    pub accent: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct DevelopUniforms {
    /// pixel width, pixel height, pixel ratio, time.
    pub resolution: [f32; 4],
    /// flow, grain, dot size, screen angle.
    pub controls: [f32; 4],
    /// flood, invert, seed, see-through.
    pub mode: [f32; 4],
    pub paper: [f32; 4],
    pub ink: [f32; 4],
    pub accent: [f32; 4],
    pub tone: [f32; 4],
}

/// One frame: the cue's shared assets plus this frame's instances and uniforms.
pub struct Pass {
    pub set: Arc<CueSet>,
    pub instances: Vec<f32>,
    pub instance_count: u32,
    pub glyph: GlyphUniforms,
    pub shape: ShapeUniforms,
    pub develop: DevelopUniforms,
    /// Index count of the glyph mesh; zero hides the text.
    pub glyph_indices: u32,
}

impl std::fmt::Debug for Pass {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Pass").field("instances", &self.instance_count).finish_non_exhaustive()
    }
}

pub struct LivePass {
    pub frame: Pass,
    pub owner: std::sync::Weak<AtomicBool>,
}

impl std::fmt::Debug for LivePass {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("LivePass").field("frame", &self.frame).finish()
    }
}

impl ShaderPrimitive for LivePass {
    type Pipeline = MetaphorGpu;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &vcore::primitive::Viewport,
    ) {
        let scale = viewport.scale_factor();
        let physical = [bounds.x * scale, bounds.y * scale, bounds.width * scale, bounds.height * scale];
        let key = self.owner.as_ptr() as usize;
        let Some(renderer) = pipeline.slot(key, self.owner.clone(), device, queue) else { return };
        renderer.prepare(device, queue, &self.frame, physical, scale);
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let key = self.owner.as_ptr() as usize;
        let Some(renderer) = pipeline.renderer(key) else { return };
        renderer.render(encoder, target, [clip_bounds.x, clip_bounds.y, clip_bounds.width, clip_bounds.height]);
    }
}

struct SceneSlot {
    key: usize,
    owner: std::sync::Weak<AtomicBool>,
    renderer: folia_render::Prepared<Renderer>,
}

/// Shared pipelines would also share the uniforms and textures. Each live widget keeps its own renderer.
pub struct MetaphorGpu {
    slots: Vec<SceneSlot>,
    format: wgpu::TextureFormat,
}

impl vcore::CorePipeline for MetaphorGpu {
    fn new(_device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self { slots: Vec::new(), format }
    }

    fn trim(&mut self) {
        self.slots.retain(|slot| slot.owner.strong_count() > 0);
    }
}

impl MetaphorGpu {
    fn slot(
        &mut self,
        key: usize,
        owner: std::sync::Weak<AtomicBool>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<&mut Renderer> {
        if let Some(index) = self.slots.iter().position(|slot| slot.key == key) {
            self.slots[index].owner = owner;
            return self.slots[index].renderer.poll();
        }
        let (device, queue, format) = (device.clone(), queue.clone(), self.format);
        let renderer = folia_render::Prepared::new(owner.clone(), move || Renderer::new(&device, &queue, format));
        self.slots.push(SceneSlot { key, owner, renderer });
        let index = self.slots.len() - 1;
        self.slots[index].renderer.poll()
    }

    fn renderer(&self, key: usize) -> Option<&Renderer> {
        self.slots.iter().find(|slot| slot.key == key).and_then(|slot| slot.renderer.get())
    }
}

fn additive() -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    })
}

const FIELD_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

struct Field {
    ink_view: wgpu::TextureView,
    tint_view: wgpu::TextureView,
    size: [u32; 2],
}

pub struct Renderer {
    glyph: wgpu::RenderPipeline,
    shape: wgpu::RenderPipeline,
    develop: wgpu::RenderPipeline,
    glyph_layout: wgpu::BindGroupLayout,
    shape_layout: wgpu::BindGroupLayout,
    develop_layout: wgpu::BindGroupLayout,
    glyph_uniform: wgpu::Buffer,
    shape_uniform: wgpu::Buffer,
    develop_uniform: wgpu::Buffer,
    quad: wgpu::Buffer,
    triangle: wgpu::Buffer,
    instances: wgpu::Buffer,
    sampler: wgpu::Sampler,
    field: Option<Field>,
    /// The current cue's geometry and atlas; keyed by the set's Arc identity.
    uploaded: Option<usize>,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    atlas_texture: Option<wgpu::Texture>,
    glyph_bind: Option<wgpu::BindGroup>,
    develop_bind: Option<wgpu::BindGroup>,
    instance_count: u32,
    glyph_indices: u32,
    bounds: [f32; 4],
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Renderer {
    pub fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let glyph_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-metaphor-glyph"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/metaphor/glyph.wgsl").into()),
        });
        let shape_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-metaphor-shape"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/metaphor/shape.wgsl").into()),
        });
        let develop_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("folia-metaphor-develop"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../../shaders/metaphor/develop.wgsl").into()),
        });

        let uniform_buffer = |label: &str, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let glyph_uniform = uniform_buffer("folia-metaphor-glyph-u", std::mem::size_of::<GlyphUniforms>());
        let shape_uniform = uniform_buffer("folia-metaphor-shape-u", std::mem::size_of::<ShapeUniforms>());
        let develop_uniform = uniform_buffer("folia-metaphor-develop-u", std::mem::size_of::<DevelopUniforms>());

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("folia-metaphor"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let uniform_entry = |binding: u32, vertex: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: if vertex { wgpu::ShaderStages::VERTEX_FRAGMENT } else { wgpu::ShaderStages::FRAGMENT },
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };

        let glyph_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-metaphor-glyph-layout"),
            entries: &[uniform_entry(0, true), texture_entry(1), sampler_entry(2)],
        });
        let shape_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-metaphor-shape-layout"),
            entries: &[uniform_entry(0, true)],
        });
        let develop_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("folia-metaphor-develop-layout"),
            entries: &[uniform_entry(0, false), texture_entry(1), sampler_entry(2), texture_entry(3)],
        });

        let field_targets: &[Option<wgpu::ColorTargetState>] = &[
            Some(wgpu::ColorTargetState {
                format: FIELD_FORMAT,
                blend: additive(),
                write_mask: wgpu::ColorWrites::ALL,
            }),
            Some(wgpu::ColorTargetState {
                format: FIELD_FORMAT,
                blend: additive(),
                write_mask: wgpu::ColorWrites::ALL,
            }),
        ];
        let pipeline = |label: &str,
                        module: &wgpu::ShaderModule,
                        layout: &wgpu::BindGroupLayout,
                        buffers: &[wgpu::VertexBufferLayout],
                        targets: &[Option<wgpu::ColorTargetState>]| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            let buffer_refs: Vec<_> = buffers.iter().cloned().map(Some).collect();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &buffer_refs,
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets,
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        let glyph_buffers = [wgpu::VertexBufferLayout {
            array_stride: (VERTEX_STRIDE * 4) as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x2 },
                wgpu::VertexAttribute { offset: 20, shader_location: 2, format: wgpu::VertexFormat::Float32x2 },
                wgpu::VertexAttribute { offset: 28, shader_location: 3, format: wgpu::VertexFormat::Float32x2 },
                wgpu::VertexAttribute { offset: 36, shader_location: 4, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 48, shader_location: 5, format: wgpu::VertexFormat::Float32x3 },
            ],
        }];
        let glyph = pipeline("folia-metaphor-glyph", &glyph_module, &glyph_layout, &glyph_buffers, field_targets);

        let shape_buffers = [
            wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                }],
            },
            wgpu::VertexBufferLayout {
                array_stride: 40,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute { offset: 0, shader_location: 1, format: wgpu::VertexFormat::Float32x2 },
                    wgpu::VertexAttribute { offset: 8, shader_location: 2, format: wgpu::VertexFormat::Float32x2 },
                    wgpu::VertexAttribute { offset: 16, shader_location: 3, format: wgpu::VertexFormat::Float32 },
                    wgpu::VertexAttribute { offset: 20, shader_location: 4, format: wgpu::VertexFormat::Float32x3 },
                    wgpu::VertexAttribute { offset: 32, shader_location: 5, format: wgpu::VertexFormat::Float32 },
                    wgpu::VertexAttribute { offset: 36, shader_location: 6, format: wgpu::VertexFormat::Float32 },
                ],
            },
        ];
        let shape = pipeline("folia-metaphor-shape", &shape_module, &shape_layout, &shape_buffers, field_targets);

        let develop_buffers = [wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x2,
            }],
        }];
        // The develop output is premultiplied (color × alpha): composite accordingly.
        let develop_targets = [Some(wgpu::ColorTargetState {
            format,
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
        })];
        let develop =
            pipeline("folia-metaphor-develop", &develop_module, &develop_layout, &develop_buffers, &develop_targets);

        use wgpu::util::DeviceExt;
        let quad = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("folia-metaphor-quad"),
            contents: bytemuck::cast_slice(&[-1.0f32, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0]),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let triangle = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("folia-metaphor-triangle"),
            contents: bytemuck::cast_slice(&[-1.0f32, -1.0, 3.0, -1.0, -1.0, 3.0]),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("folia-metaphor-instances"),
            size: (SHAPE_CAPACITY * 10 * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Renderer {
            glyph,
            shape,
            develop,
            glyph_layout,
            shape_layout,
            develop_layout,
            glyph_uniform,
            shape_uniform,
            develop_uniform,
            quad,
            triangle,
            instances,
            sampler,
            field: None,
            uploaded: None,
            vertex_buffer: None,
            index_buffer: None,
            atlas_texture: None,
            glyph_bind: None,
            develop_bind: None,
            instance_count: 0,
            glyph_indices: 0,
            bounds: [0.0; 4],
            device: device.clone(),
            queue: _queue.clone(),
        }
    }

    fn field_for(&self, device: &wgpu::Device, width: u32, height: u32) -> Field {
        let make = |label: &str| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FIELD_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            texture
        };
        let ink = make("folia-metaphor-field");
        let tint = make("folia-metaphor-tint");
        let ink_view = ink.create_view(&Default::default());
        let tint_view = tint.create_view(&Default::default());
        Field { ink_view, tint_view, size: [width, height] }
    }

    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, pass: &Pass, bounds: [f32; 4], scale: f32) {
        self.bounds = bounds;
        queue.write_buffer(&self.glyph_uniform, 0, bytemuck::bytes_of(&pass.glyph));
        queue.write_buffer(&self.shape_uniform, 0, bytemuck::bytes_of(&pass.shape));
        queue.write_buffer(&self.develop_uniform, 0, bytemuck::bytes_of(&pass.develop));

        // The field matches the physical pixel size.
        let width = (bounds[2] * 1.0).round().max(1.0) as u32;
        let height = (bounds[3] * 1.0).round().max(1.0) as u32;
        let _ = scale;
        if self.field.as_ref().is_none_or(|field| field.size != [width, height]) {
            self.field = Some(self.field_for(device, width, height));
            self.develop_bind = None;
        }

        // Upload the cue's geometry and atlas once per set.
        let key = Arc::as_ptr(&pass.set) as usize;
        if self.uploaded != Some(key) {
            use wgpu::util::DeviceExt;
            self.vertex_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("folia-metaphor-vertices"),
                contents: bytemuck::cast_slice(&pass.set.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }));
            self.index_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("folia-metaphor-indices"),
                contents: bytemuck::cast_slice(&pass.set.indices),
                usage: wgpu::BufferUsages::INDEX,
            }));
            let atlas = &pass.set.atlas;
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("folia-metaphor-atlas"),
                size: wgpu::Extent3d {
                    width: atlas.width as u32,
                    height: atlas.height as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &atlas.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some((atlas.width * 4) as u32),
                    rows_per_image: Some(atlas.height as u32),
                },
                wgpu::Extent3d { width: atlas.width as u32, height: atlas.height as u32, depth_or_array_layers: 1 },
            );
            self.atlas_texture = Some(texture);
            self.glyph_bind = None;
            self.uploaded = Some(key);
        }

        if self.glyph_bind.is_none()
            && let Some(texture) = &self.atlas_texture
        {
            self.glyph_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("folia-metaphor-glyph-bind"),
                layout: &self.glyph_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.glyph_uniform.as_entire_binding() },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
                    },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            }));
        }
        if self.develop_bind.is_none()
            && let Some(field) = &self.field
        {
            self.develop_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("folia-metaphor-develop-bind"),
                layout: &self.develop_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.develop_uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&field.ink_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&field.tint_view) },
                ],
            }));
        }

        // This frame's shape instances.
        let count = pass.instance_count.min(SHAPE_CAPACITY as u32) as usize;
        if count > 0 {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&pass.instances[..count * 10]));
        }
        self.instance_count = count as u32;
        self.glyph_indices = pass.glyph_indices;
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, clip: [u32; 4]) {
        let (Some(field), Some(glyph_bind), Some(develop_bind)) = (&self.field, &self.glyph_bind, &self.develop_bind)
        else {
            return;
        };
        let shape_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("folia-metaphor-shape-bind"),
            layout: &self.shape_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: self.shape_uniform.as_entire_binding() }],
        });

        // Pass one: glyphs and shapes additive into the ink field.
        {
            let attachments = [&field.ink_view, &field.tint_view].map(|view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("folia-metaphor-field"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                multiview_mask: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if self.instance_count > 0 {
                pass.set_pipeline(&self.shape);
                pass.set_bind_group(0, &shape_bind, &[]);
                pass.set_vertex_buffer(0, self.quad.slice(..));
                pass.set_vertex_buffer(1, self.instances.slice(..));
                pass.draw(0..4, 0..self.instance_count);
            }
            if self.glyph_indices > 0
                && let (Some(vertices), Some(indices)) = (&self.vertex_buffer, &self.index_buffer)
            {
                pass.set_pipeline(&self.glyph);
                pass.set_bind_group(0, glyph_bind, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..self.glyph_indices, 0, 0..1);
            }
        }

        // Pass two: develop the field onto the iced target.
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("folia-metaphor-develop"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        let [x, y, w, h] = self.bounds;
        pass.set_viewport(x, y, w, h, 0.0, 1.0);
        pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
        pass.set_pipeline(&self.develop);
        pass.set_bind_group(0, develop_bind, &[]);
        pass.set_vertex_buffer(0, self.triangle.slice(..));
        pass.draw(0..3, 0..1);
    }
}
