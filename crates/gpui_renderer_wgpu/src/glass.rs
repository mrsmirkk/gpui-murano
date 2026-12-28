//! Draws glass: copies what has been drawn so far, blurs it and draws the glass from that.
//!
//! A surface's texture can't be read, so frames with glass are drawn into a texture of their own
//! and copied to the surface at the end. Everything glass needs is created when it is first drawn.

use std::num::NonZeroU64;
use std::ops::Range;

use anyhow::{Context as _, Result};
use gpui::{
    DevicePixels, GLASS_BLUR_LEVELS, GlassCapture, GlassInstance, PaintGlass, Scene, Size,
    glass_capture, glass_padded_size,
};

use crate::wgpu_renderer::{DEPTH_FORMAT, FrameQueries, begin_pass};

const GLASS_SHADERS: &str = include_str!("glass.wgsl");

/// Uniform buffer offsets have to be multiples of at most this.
const UNIFORM_STRIDE: u64 = 256;

const INSTANCE_SIZE: u64 = std::mem::size_of::<GlassInstance>() as u64;
const _: () = assert!(INSTANCE_SIZE <= UNIFORM_STRIDE);

/// Matches `GlassBlur` in `glass.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlurParams {
    source_size: [f32; 2],
    covered_size: [f32; 2],
}

pub(crate) struct GlassRenderer {
    pipelines: GlassPipelines,
    sampler: wgpu::Sampler,
    frame_format: wgpu::TextureFormat,
    blurred_format: wgpu::TextureFormat,
    /// Exists only while there is glass to draw.
    frame: Option<GlassFrame>,
}

struct GlassPipelines {
    glass_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    copy_layout: wgpu::BindGroupLayout,
    shadow: wgpu::RenderPipeline,
    cutout: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
}

/// What depends on the size of the frame.
struct GlassFrame {
    size: Size<DevicePixels>,
    /// The texture that the frame is drawn into.
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    copy_bind_group: wgpu::BindGroup,
    /// A copy of `target` to read while drawing glass into it.
    scene: wgpu::Texture,
    scene_view: wgpu::TextureView,
    blurred_view: wgpu::TextureView,
    levels: Vec<BlurLevel>,
    instances: GlassInstances,
}

struct BlurLevel {
    view: wgpu::TextureView,
    /// Reads the level above.
    bind_group: wgpu::BindGroup,
}

struct GlassInstances {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// The first format that this adapter can draw into and filter. Blurring in 8 bits per channel
/// works too, but shows steps in smooth gradients.
pub(crate) fn blurred_format(adapter: &wgpu::Adapter) -> wgpu::TextureFormat {
    let preferred = wgpu::TextureFormat::Rgba16Float;
    let features = adapter.get_texture_format_features(preferred);
    let usages = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    if features.allowed_usages.contains(usages)
        && features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
    {
        preferred
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    }
}

impl GlassRenderer {
    pub(crate) fn new(
        device: &wgpu::Device,
        frame_format: wgpu::TextureFormat,
        blurred_format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            pipelines: GlassPipelines::new(device, frame_format, blurred_format),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("glass_sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                // Every lookup names a whole level.
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            }),
            frame_format,
            blurred_format,
            frame: None,
        }
    }

    /// Frees the memory that only frames with glass need.
    pub(crate) fn release_frame(&mut self) {
        self.frame = None;
    }

    /// Prepares for drawing `scene` and returns the texture to draw it into.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> wgpu::TextureView {
        if self.frame.as_ref().is_some_and(|frame| frame.size != size) {
            // Free the old textures before creating new ones.
            self.frame = None;
        }
        let frame = self.frame.get_or_insert_with(|| {
            GlassFrame::new(
                device,
                queue,
                &self.pipelines,
                &self.sampler,
                self.frame_format,
                self.blurred_format,
                size,
            )
        });

        let byte_len = scene.glasses.len() as u64 * UNIFORM_STRIDE;
        if frame.instances.buffer.size() < byte_len {
            frame.instances = GlassInstances::new(
                device,
                &self.pipelines,
                &self.sampler,
                &frame.scene_view,
                &frame.blurred_view,
                byte_len.next_power_of_two(),
            );
        }
        let mut bytes = vec![0; byte_len as usize];
        for (glass, bytes) in scene
            .glasses
            .iter()
            .zip(bytes.chunks_exact_mut(UNIFORM_STRIDE as usize))
        {
            let instance = GlassInstance::new(glass, size);
            bytes[..INSTANCE_SIZE as usize].copy_from_slice(instance.as_bytes());
        }
        queue.write_buffer(&frame.instances.buffer, 0, &bytes);

        frame.target_view.clone()
    }

    /// Copies and blurs the parts of the frame that can be seen through `glasses`.
    pub(crate) fn capture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        glasses: &[PaintGlass],
        mut queries: Option<&mut (dyn FrameQueries + 'static)>,
    ) -> Result<()> {
        let frame = self.frame.as_ref().context("missing glass frame")?;
        let (width, height) = (frame.target.width(), frame.target.height());
        let GlassCapture { areas, levels } = glass_capture(glasses, frame.size);
        for area in &areas {
            let origin = wgpu::Origin3d {
                x: area.left,
                y: area.top,
                z: 0,
            };
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    origin,
                    ..frame.target.as_image_copy()
                },
                wgpu::TexelCopyTextureInfo {
                    origin,
                    ..frame.scene.as_image_copy()
                },
                wgpu::Extent3d {
                    width: area.right.min(width) - area.left,
                    height: area.bottom.min(height) - area.top,
                    depth_or_array_layers: 1,
                },
            );
        }
        for (index, level) in frame.levels.iter().take(levels as usize).enumerate() {
            let scale = 2 << index;
            let mut pass = begin_pass(
                encoder,
                "glass_blur_pass",
                &level.view,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                None,
                &mut queries,
            );
            pass.set_pipeline(&self.pipelines.blur);
            pass.set_bind_group(0, &level.bind_group, &[]);
            for area in &areas {
                pass.set_viewport(
                    (area.left / scale) as f32,
                    (area.top / scale) as f32,
                    ((area.right - area.left) / scale) as f32,
                    ((area.bottom - area.top) / scale) as f32,
                    0.0,
                    1.0,
                );
                pass.draw(0..3, 0..1);
            }
            if let Some(queries) = queries.as_deref_mut() {
                queries.pass_ending(&mut pass);
            }
        }
        Ok(())
    }

    /// Draws `glasses`, which are at `range` of the scene given to [`Self::prepare`] and have to
    /// have been captured. Binds a group of its own at index 0.
    pub(crate) fn draw(
        &self,
        glasses: &[PaintGlass],
        range: Range<usize>,
        pass: &mut wgpu::RenderPass<'_>,
    ) -> Result<()> {
        let frame = self.frame.as_ref().context("missing glass frame")?;
        let bind = |pass: &mut wgpu::RenderPass<'_>, index: usize| {
            let offset = u32::try_from(index as u64 * UNIFORM_STRIDE)
                .context("too much glass in the scene")?;
            pass.set_bind_group(0, &frame.instances.bind_group, &[offset]);
            anyhow::Ok(())
        };
        // The shadow of one glass can reach another, so all of them are drawn first.
        pass.set_pipeline(&self.pipelines.shadow);
        for (index, _) in range
            .clone()
            .zip(glasses)
            .filter(|(_, glass)| glass.has_shadow())
        {
            bind(pass, index)?;
            pass.draw(0..4, 0..1);
        }
        for index in range {
            bind(pass, index)?;
            for pipeline in [&self.pipelines.cutout, &self.pipelines.glass] {
                pass.set_pipeline(pipeline);
                pass.draw(0..4, 0..1);
            }
        }
        Ok(())
    }

    /// Copies the finished frame to `output`.
    pub(crate) fn finish(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        mut queries: Option<&mut (dyn FrameQueries + 'static)>,
    ) -> Result<()> {
        let frame = self.frame.as_ref().context("missing glass frame")?;
        let mut pass = begin_pass(
            encoder,
            "glass_copy_pass",
            output,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            None,
            &mut queries,
        );
        pass.set_pipeline(&self.pipelines.copy);
        pass.set_bind_group(0, &frame.copy_bind_group, &[]);
        pass.draw(0..3, 0..1);
        if let Some(queries) = queries {
            queries.pass_ending(&mut pass);
        }
        Ok(())
    }
}

impl GlassPipelines {
    fn new(
        device: &wgpu::Device,
        frame_format: wgpu::TextureFormat,
        blurred_format: wgpu::TextureFormat,
    ) -> Self {
        let uniform = |size: u64, has_dynamic_offset| wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset,
                min_binding_size: NonZeroU64::new(size),
            },
            count: None,
        };
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler = wgpu::BindGroupLayoutEntry {
            binding: 3,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let glass_layout = layout(
            "glass_layout",
            &[
                uniform(INSTANCE_SIZE, true),
                texture(1),
                texture(2),
                sampler,
            ],
        );
        let blur_layout = layout(
            "glass_blur_layout",
            &[
                uniform(std::mem::size_of::<BlurParams>() as u64, false),
                texture(1),
                sampler,
            ],
        );
        let copy_layout = layout("glass_copy_layout", &[texture(1)]);

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_shaders"),
            source: wgpu::ShaderSource::Wgsl(GLASS_SHADERS.into()),
        });
        let pipeline = |label,
                        layout: &wgpu::BindGroupLayout,
                        vertex,
                        fragment,
                        topology,
                        format,
                        blend,
                        depth_stencil| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let glass_pipeline = |label, vertex, fragment, src_factor, dst_factor| {
            let component = wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            };
            pipeline(
                label,
                &glass_layout,
                vertex,
                fragment,
                wgpu::PrimitiveTopology::TriangleStrip,
                frame_format,
                Some(wgpu::BlendState {
                    color: component,
                    alpha: component,
                }),
                // Glass is over everything that was drawn before it.
                Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
            )
        };
        let shadow = glass_pipeline(
            "glass_shadow",
            "vs_glass_shadow",
            "fs_glass_shadow",
            wgpu::BlendFactor::One,
            wgpu::BlendFactor::OneMinusSrcAlpha,
        );
        let cutout = glass_pipeline(
            "glass_cutout",
            "vs_glass",
            "fs_glass_cutout",
            wgpu::BlendFactor::Zero,
            wgpu::BlendFactor::OneMinusSrcAlpha,
        );
        let glass = glass_pipeline(
            "glass",
            "vs_glass",
            "fs_glass",
            wgpu::BlendFactor::One,
            wgpu::BlendFactor::One,
        );
        let blur = pipeline(
            "glass_blur",
            &blur_layout,
            "vs_glass_fill",
            "fs_glass_blur",
            wgpu::PrimitiveTopology::TriangleList,
            blurred_format,
            None,
            None,
        );
        let copy = pipeline(
            "glass_copy",
            &copy_layout,
            "vs_glass_fill",
            "fs_glass_copy",
            wgpu::PrimitiveTopology::TriangleList,
            frame_format,
            None,
            None,
        );
        Self {
            glass_layout,
            blur_layout,
            copy_layout,
            shadow,
            cutout,
            glass,
            blur,
            copy,
        }
    }
}

impl GlassFrame {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &GlassPipelines,
        sampler: &wgpu::Sampler,
        frame_format: wgpu::TextureFormat,
        blurred_format: wgpu::TextureFormat,
        size: Size<DevicePixels>,
    ) -> Self {
        let viewport = [size.width.0 as u32, size.height.0 as u32];
        let padded = glass_padded_size(size);
        let texture = |label, [width, height]: [u32; 2], levels, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let target = texture(
            "glass_frame",
            viewport,
            1,
            frame_format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let scene = texture(
            "glass_scene",
            viewport,
            1,
            frame_format,
            wgpu::TextureUsages::COPY_DST,
        );
        let blurred = texture(
            "glass_blurred",
            padded.map(|length| length / 2),
            GLASS_BLUR_LEVELS,
            blurred_format,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let target_view = target.create_view(&Default::default());
        let scene_view = scene.create_view(&Default::default());
        let blurred_view = blurred.create_view(&Default::default());

        let copy_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_copy_bind_group"),
            layout: &pipelines.copy_layout,
            entries: &[texture_entry(1, &target_view)],
        });

        let blur_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass_blur_params"),
            size: UNIFORM_STRIDE * GLASS_BLUR_LEVELS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut levels = Vec::<BlurLevel>::new();
        for index in 0..GLASS_BLUR_LEVELS {
            let (source, source_size) = match levels.last() {
                Some(level) => (&level.view, padded),
                None => (&scene_view, viewport),
            };
            let source_scale = (1u32 << index) as f32;
            let offset = index as u64 * UNIFORM_STRIDE;
            queue.write_buffer(
                &blur_params,
                offset,
                bytemuck::bytes_of(&BlurParams {
                    source_size: source_size.map(|length| length as f32 / source_scale),
                    covered_size: viewport.map(|length| length as f32 / source_scale),
                }),
            );
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glass_blur_bind_group"),
                layout: &pipelines.blur_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &blur_params,
                            offset,
                            size: NonZeroU64::new(std::mem::size_of::<BlurParams>() as u64),
                        }),
                    },
                    texture_entry(1, source),
                    sampler_entry(sampler),
                ],
            });
            let view = blurred.create_view(&wgpu::TextureViewDescriptor {
                label: Some("glass_blur_level"),
                base_mip_level: index,
                mip_level_count: Some(1),
                ..Default::default()
            });
            levels.push(BlurLevel { view, bind_group });
        }

        let instances = GlassInstances::new(
            device,
            pipelines,
            sampler,
            &scene_view,
            &blurred_view,
            16 * UNIFORM_STRIDE,
        );
        Self {
            size,
            target,
            target_view,
            copy_bind_group,
            scene,
            scene_view,
            blurred_view,
            levels,
            instances,
        }
    }
}

impl GlassInstances {
    fn new(
        device: &wgpu::Device,
        pipelines: &GlassPipelines,
        sampler: &wgpu::Sampler,
        scene_view: &wgpu::TextureView,
        blurred_view: &wgpu::TextureView,
        byte_len: u64,
    ) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass_instances"),
            size: byte_len,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_bind_group"),
            layout: &pipelines.glass_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buffer,
                        offset: 0,
                        size: NonZeroU64::new(INSTANCE_SIZE),
                    }),
                },
                texture_entry(1, scene_view),
                texture_entry(2, blurred_view),
                sampler_entry(sampler),
            ],
        });
        Self { buffer, bind_group }
    }
}

fn texture_entry(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

fn sampler_entry(sampler: &wgpu::Sampler) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding: 3,
        resource: wgpu::BindingResource::Sampler(sampler),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use naga::back::{glsl, msl};
    use naga::valid::{Capabilities, ModuleInfo, ValidationFlags, Validator};

    use super::*;

    const ENTRY_POINTS: [(naga::ShaderStage, &str); 8] = [
        (naga::ShaderStage::Vertex, "vs_glass_shadow"),
        (naga::ShaderStage::Fragment, "fs_glass_shadow"),
        (naga::ShaderStage::Vertex, "vs_glass"),
        (naga::ShaderStage::Fragment, "fs_glass_cutout"),
        (naga::ShaderStage::Fragment, "fs_glass"),
        (naga::ShaderStage::Vertex, "vs_glass_fill"),
        (naga::ShaderStage::Fragment, "fs_glass_blur"),
        (naga::ShaderStage::Fragment, "fs_glass_copy"),
    ];

    fn module() -> (naga::Module, ModuleInfo) {
        let module = naga::front::wgsl::parse_str(GLASS_SHADERS).expect("shader should parse");
        let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .expect("shader should validate");
        (module, info)
    }

    /// Slots that `gpui_renderer_metal` binds: the uniforms are buffer 0, the frame and its blurred
    /// levels are textures 0 and 1, and the sampler is sampler 0.
    fn metal_bindings() -> msl::BindingMap {
        let target = |binding, target| (naga::ResourceBinding { group: 0, binding }, target);
        [
            target(
                0,
                msl::BindTarget {
                    buffer: Some(0),
                    ..Default::default()
                },
            ),
            target(
                1,
                msl::BindTarget {
                    texture: Some(0),
                    ..Default::default()
                },
            ),
            target(
                2,
                msl::BindTarget {
                    texture: Some(1),
                    ..Default::default()
                },
            ),
            target(
                3,
                msl::BindTarget {
                    sampler: Some(msl::BindSamplerTarget::Resource(0)),
                    ..Default::default()
                },
            ),
        ]
        .into_iter()
        .collect()
    }

    /// The Metal renderer can't read WGSL, so it uses a translation that is checked in.
    #[test]
    fn glass_metal_is_generated_from_glass_wgsl() {
        let (module, info) = module();
        let options = msl::Options {
            lang_version: (2, 4),
            per_entry_point_map: ENTRY_POINTS
                .iter()
                .map(|(_, name)| {
                    (
                        name.to_string(),
                        msl::EntryPointResources {
                            resources: metal_bindings(),
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            fake_missing_bindings: false,
            force_loop_bounding: false,
            ..Default::default()
        };
        let (metal, _) =
            msl::write_string(&module, &info, &options, &msl::PipelineOptions::default())
                .expect("shader should translate to Metal");
        let metal = format!(
            "// Generated from `glass.wgsl` of gpui_renderer_wgpu, which says how to do it again. \
             Don't edit.\n//\n// Contains a port of rust-glass 0.4.0, Copyright (c) 2026 Mohammad \
             Amara, used under the\n// MIT license (see LICENSE-rust-glass-MIT).\n\n{metal}"
        );

        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../gpui_renderer_metal/src/glass.metal");
        if std::env::var_os("UPDATE_GLASS_METAL").is_some() {
            std::fs::write(&path, &metal).expect("writing glass.metal");
        }
        let checked_in = std::fs::read_to_string(&path)
            .expect("reading glass.metal")
            .replace("\r\n", "\n");
        assert!(
            checked_in == metal,
            "glass.metal is out of date: run `UPDATE_GLASS_METAL=1 cargo test -p \
             gpui_renderer_wgpu glass_metal`"
        );
    }

    #[test]
    fn glass_shader_translates_to_webgl() {
        let (module, info) = module();
        let options = glsl::Options {
            version: glsl::Version::Embedded {
                version: 300,
                is_webgl: true,
            },
            ..Default::default()
        };
        for (shader_stage, entry_point) in ENTRY_POINTS {
            let pipeline_options = glsl::PipelineOptions {
                shader_stage,
                entry_point: entry_point.to_string(),
                multiview: None,
            };
            let mut source = String::new();
            glsl::Writer::new(
                &mut source,
                &module,
                &info,
                &options,
                &pipeline_options,
                naga::proc::BoundsCheckPolicies::default(),
            )
            .and_then(|mut writer| writer.write().map(drop))
            .unwrap_or_else(|error| panic!("{entry_point} should translate to GLSL: {error}"));
        }
    }
}
