//! Draws glass: copies what has been drawn so far, blurs it and draws the glass from that.
//!
//! A layer's drawables can't be read, so frames with glass are drawn into a texture of their own
//! and copied to the drawable at the end. Everything glass needs is created when it is first
//! drawn.

use std::{mem, ptr::NonNull};

use anyhow::{Context as _, Result};
use gpui::{
    DevicePixels, GLASS_BLUR_LEVELS, GlassCapture, GlassInstance, PaintGlass, Size, glass_capture,
    glass_padded_size,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{NSRange, NSString};
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLBlitCommandEncoder, MTLClearColor, MTLCommandBuffer,
    MTLCommandEncoder, MTLDevice, MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat,
    MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLSamplerAddressMode,
    MTLSamplerDescriptor, MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLSamplerState, MTLSize,
    MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureType,
    MTLTextureUsage, MTLViewport,
};

const FRAME_FORMAT: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;
const BLURRED_FORMAT: MTLPixelFormat = MTLPixelFormat::RGBA16Float;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type RenderPipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;

/// Matches `GlassBlur` in `glass.metal`.
#[repr(C)]
struct BlurParams {
    source_size: [f32; 2],
    covered_size: [f32; 2],
}

/// The slots of `glass.metal`, which `glass.rs` of gpui_renderer_wgpu assigns when it generates
/// the shader.
mod slot {
    pub(super) const PARAMS_BUFFER: usize = 0;
    pub(super) const SCENE_TEXTURE: usize = 0;
    pub(super) const BLURRED_TEXTURE: usize = 1;
    pub(super) const SAMPLER: usize = 0;
}

pub(crate) struct GlassRenderer {
    shadow_pipeline: RenderPipeline,
    cutout_pipeline: RenderPipeline,
    glass_pipeline: RenderPipeline,
    blur_pipeline: RenderPipeline,
    copy_pipeline: RenderPipeline,
    sampler: Retained<ProtocolObject<dyn MTLSamplerState>>,
    /// Exists only while there is glass to draw.
    frame: Option<GlassFrame>,
}

/// The textures of one frame size.
struct GlassFrame {
    size: Size<DevicePixels>,
    /// The texture that the frame is drawn into.
    target: Texture,
    /// A copy of `target` to read while drawing glass into it.
    scene: Texture,
    blurred: Texture,
    levels: Vec<Texture>,
}

impl GlassRenderer {
    pub(crate) fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        let sampler_descriptor = MTLSamplerDescriptor::new();
        sampler_descriptor.setMinFilter(MTLSamplerMinMagFilter::Linear);
        sampler_descriptor.setMagFilter(MTLSamplerMinMagFilter::Linear);
        // Every lookup names a whole level.
        sampler_descriptor.setMipFilter(MTLSamplerMipFilter::Nearest);
        sampler_descriptor.setSAddressMode(MTLSamplerAddressMode::ClampToEdge);
        sampler_descriptor.setTAddressMode(MTLSamplerAddressMode::ClampToEdge);
        let glass_pipeline = |label, functions, source, destination| {
            build_pipeline_state(
                device,
                library,
                label,
                functions,
                FRAME_FORMAT,
                MTLPixelFormat::Depth32Float,
                Some([source, destination]),
            )
        };
        Ok(Self {
            shadow_pipeline: glass_pipeline(
                "glass_shadow",
                ["vs_glass_shadow", "fs_glass_shadow"],
                MTLBlendFactor::One,
                MTLBlendFactor::OneMinusSourceAlpha,
            )?,
            cutout_pipeline: glass_pipeline(
                "glass_cutout",
                ["vs_glass", "fs_glass_cutout"],
                MTLBlendFactor::Zero,
                MTLBlendFactor::OneMinusSourceAlpha,
            )?,
            glass_pipeline: glass_pipeline(
                "glass",
                ["vs_glass", "fs_glass"],
                MTLBlendFactor::One,
                MTLBlendFactor::One,
            )?,
            blur_pipeline: build_pipeline_state(
                device,
                library,
                "glass_blur",
                ["vs_glass_fill", "fs_glass_blur"],
                BLURRED_FORMAT,
                MTLPixelFormat::Invalid,
                None,
            )?,
            copy_pipeline: build_pipeline_state(
                device,
                library,
                "glass_copy",
                ["vs_glass_fill", "fs_glass_copy"],
                FRAME_FORMAT,
                MTLPixelFormat::Invalid,
                None,
            )?,
            sampler: device
                .newSamplerStateWithDescriptor(&sampler_descriptor)
                .context("creating glass sampler")?,
            frame: None,
        })
    }

    /// Frees the memory that only frames with glass need. Command buffers keep what they use.
    pub(crate) fn release_frame(&mut self) {
        self.frame = None;
    }

    /// Returns the texture to draw a frame with glass into.
    pub(crate) fn prepare(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        size: Size<DevicePixels>,
    ) -> Result<Texture> {
        if let Some(frame) = &self.frame
            && frame.size == size
        {
            return Ok(frame.target.clone());
        }
        // Free the old textures before creating new ones.
        self.frame = None;
        let frame = GlassFrame::new(device, size)?;
        Ok(self.frame.insert(frame).target.clone())
    }

    /// Copies and blurs the parts of the frame that can be seen through `glasses`.
    pub(crate) fn capture(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        glasses: &[PaintGlass],
    ) -> Result<()> {
        let frame = self.frame.as_ref().context("missing glass frame")?;
        let GlassCapture { areas, levels } = glass_capture(glasses, frame.size);
        if areas.is_empty() {
            return Ok(());
        }

        let blit = command_buffer
            .blitCommandEncoder()
            .context("creating glass blit encoder")?;
        for area in &areas {
            let (left, top) = (area.left as usize, area.top as usize);
            let origin = MTLOrigin {
                x: left,
                y: top,
                z: 0,
            };
            let size = MTLSize {
                width: (area.right as usize).min(frame.target.width()) - left,
                height: (area.bottom as usize).min(frame.target.height()) - top,
                depth: 1,
            };
            // SAFETY: The area is within both textures, which have the same size and format.
            unsafe {
                blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &frame.target, 0, 0, origin, size, &frame.scene, 0, 0, origin,
                );
            }
        }
        blit.endEncoding();

        let viewport = [frame.size.width.0 as u32, frame.size.height.0 as u32];
        let padded = glass_padded_size(frame.size);
        let mut source = &frame.scene;
        for (index, level) in frame.levels.iter().take(levels as usize).enumerate() {
            let source_scale = (1u32 << index) as f32;
            let source_size = if index == 0 { viewport } else { padded };
            let params = BlurParams {
                source_size: source_size.map(|length| length as f32 / source_scale),
                covered_size: viewport.map(|length| length as f32 / source_scale),
            };
            let encoder = begin_pass(command_buffer, level)?;
            encoder.setRenderPipelineState(&self.blur_pipeline);
            // SAFETY: The parameters are copied and match the shader's struct, and the texture
            // and the sampler match the shader's slots.
            unsafe {
                encoder.setFragmentBytes_length_atIndex(
                    NonNull::from(&params).cast(),
                    mem::size_of_val(&params),
                    slot::PARAMS_BUFFER,
                );
                encoder.setFragmentTexture_atIndex(Some(source), slot::SCENE_TEXTURE);
                encoder.setFragmentSamplerState_atIndex(Some(&self.sampler), slot::SAMPLER);
            }
            let scale = 2 << index;
            for area in &areas {
                encoder.setViewport(MTLViewport {
                    originX: (area.left / scale) as f64,
                    originY: (area.top / scale) as f64,
                    width: ((area.right - area.left) / scale) as f64,
                    height: ((area.bottom - area.top) / scale) as f64,
                    znear: 0.0,
                    zfar: 1.0,
                });
                // SAFETY: The vertex shader makes the three vertices up without any buffer.
                unsafe {
                    encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3)
                };
            }
            encoder.endEncoding();
            source = level;
        }
        Ok(())
    }

    /// Draws `glasses`, which have to have been captured. The depth test has to pass.
    pub(crate) fn draw(
        &self,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
        glasses: &[PaintGlass],
    ) -> Result<()> {
        let frame = self.frame.as_ref().context("missing glass frame")?;
        // SAFETY: The textures and the sampler match the shader's slots.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&frame.scene), slot::SCENE_TEXTURE);
            encoder.setFragmentTexture_atIndex(Some(&frame.blurred), slot::BLURRED_TEXTURE);
            encoder.setFragmentSamplerState_atIndex(Some(&self.sampler), slot::SAMPLER);
        }
        let draw = |glass: &PaintGlass, pipelines: &[&RenderPipeline]| {
            let instance = GlassInstance::new(glass, frame.size);
            let bytes = NonNull::from(&instance).cast();
            let length = mem::size_of_val(&instance);
            // SAFETY: The instance is copied and matches the shader's struct in both stages.
            unsafe {
                encoder.setVertexBytes_length_atIndex(bytes, length, slot::PARAMS_BUFFER);
                encoder.setFragmentBytes_length_atIndex(bytes, length, slot::PARAMS_BUFFER);
            }
            for pipeline in pipelines {
                encoder.setRenderPipelineState(pipeline);
                // SAFETY: The vertex shader makes the four vertices up from the instance.
                unsafe {
                    encoder.drawPrimitives_vertexStart_vertexCount(
                        MTLPrimitiveType::TriangleStrip,
                        0,
                        4,
                    );
                }
            }
        };
        // The shadow of one glass can reach another, so all of them are drawn first.
        for glass in glasses.iter().filter(|glass| glass.has_shadow()) {
            draw(glass, &[&self.shadow_pipeline]);
        }
        for glass in glasses {
            draw(glass, &[&self.cutout_pipeline, &self.glass_pipeline]);
        }
        Ok(())
    }

    /// Copies the finished frame to `output`.
    pub(crate) fn finish(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        output: &ProtocolObject<dyn MTLTexture>,
    ) -> Result<()> {
        let frame = self.frame.as_ref().context("missing glass frame")?;
        let encoder = begin_pass(command_buffer, output)?;
        encoder.setRenderPipelineState(&self.copy_pipeline);
        // SAFETY: The texture matches the shader's slot, and the vertex shader makes the three
        // vertices up without any buffer.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&frame.target), slot::SCENE_TEXTURE);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
        Ok(())
    }
}

impl GlassFrame {
    fn new(device: &ProtocolObject<dyn MTLDevice>, size: Size<DevicePixels>) -> Result<Self> {
        let viewport = [size.width.0 as u32, size.height.0 as u32];
        let blurred = create_texture(
            device,
            glass_padded_size(size).map(|length| length / 2),
            GLASS_BLUR_LEVELS as usize,
            BLURRED_FORMAT,
            MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead,
        )?;
        let levels = (0..GLASS_BLUR_LEVELS as usize)
            .map(|level| {
                // SAFETY: The texture has this level and a single slice.
                unsafe {
                    blurred.newTextureViewWithPixelFormat_textureType_levels_slices(
                        BLURRED_FORMAT,
                        MTLTextureType::Type2D,
                        NSRange {
                            location: level,
                            length: 1,
                        },
                        NSRange {
                            location: 0,
                            length: 1,
                        },
                    )
                }
                .context("creating a view of a glass blur level")
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            size,
            target: create_texture(
                device,
                viewport,
                1,
                FRAME_FORMAT,
                MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead,
            )?,
            scene: create_texture(
                device,
                viewport,
                1,
                FRAME_FORMAT,
                MTLTextureUsage::ShaderRead,
            )?,
            blurred,
            levels,
        })
    }
}

fn create_texture(
    device: &ProtocolObject<dyn MTLDevice>,
    [width, height]: [u32; 2],
    levels: usize,
    format: MTLPixelFormat,
    usage: MTLTextureUsage,
) -> Result<Texture> {
    let descriptor = MTLTextureDescriptor::new();
    // SAFETY: The dimensions are positive, and halve evenly for each of the levels.
    unsafe {
        descriptor.setWidth(width as usize);
        descriptor.setHeight(height as usize);
        descriptor.setMipmapLevelCount(levels);
    }
    descriptor.setPixelFormat(format);
    descriptor.setUsage(usage);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device
        .newTextureWithDescriptor(&descriptor)
        .context("allocating glass texture")
}

/// Begins a pass that draws into all of `texture` that matters.
fn begin_pass(
    command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
    texture: &ProtocolObject<dyn MTLTexture>,
) -> Result<Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>> {
    let descriptor = MTLRenderPassDescriptor::new();
    // SAFETY: Index zero is within the render pass's color attachment array.
    let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    attachment.setTexture(Some(texture));
    attachment.setLoadAction(MTLLoadAction::Clear);
    attachment.setClearColor(MTLClearColor {
        red: 0.,
        green: 0.,
        blue: 0.,
        alpha: 0.,
    });
    attachment.setStoreAction(MTLStoreAction::Store);
    command_buffer
        .renderCommandEncoderWithDescriptor(&descriptor)
        .context("creating glass render encoder")
}

/// Without `blend_factors`, what is drawn replaces what is there. With them, the two are multiplied
/// by the first and the second one and added.
fn build_pipeline_state(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    label: &str,
    [vertex_name, fragment_name]: [&str; 2],
    pixel_format: MTLPixelFormat,
    depth_format: MTLPixelFormat,
    blend_factors: Option<[MTLBlendFactor; 2]>,
) -> Result<RenderPipeline> {
    let function = |name: &str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .with_context(|| format!("locating glass function {name}"))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setLabel(Some(&NSString::from_str(label)));
    descriptor.setVertexFunction(Some(function(vertex_name)?.as_ref()));
    descriptor.setFragmentFunction(Some(function(fragment_name)?.as_ref()));
    // SAFETY: Index zero is within the pipeline's color attachment array.
    let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    attachment.setPixelFormat(pixel_format);
    if let Some([source, destination]) = blend_factors {
        attachment.setBlendingEnabled(true);
        attachment.setRgbBlendOperation(MTLBlendOperation::Add);
        attachment.setAlphaBlendOperation(MTLBlendOperation::Add);
        attachment.setSourceRGBBlendFactor(source);
        attachment.setSourceAlphaBlendFactor(source);
        attachment.setDestinationRGBBlendFactor(destination);
        attachment.setDestinationAlphaBlendFactor(destination);
    }
    descriptor.setDepthAttachmentPixelFormat(depth_format);
    device
        .newRenderPipelineStateWithDescriptor_error(&descriptor)
        .with_context(|| format!("creating {label} render pipeline"))
}
