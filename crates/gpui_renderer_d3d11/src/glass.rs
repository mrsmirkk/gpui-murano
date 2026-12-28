//! Draws glass: copies what has been drawn so far, blurs it and draws the glass from that.

use std::slice;

use anyhow::{Context, Result};
use gpui::{
    DevicePixels, GLASS_BLUR_LEVELS, GlassCapture, GlassInstance, PaintGlass, Size, glass_capture,
    glass_padded_size,
};
use windows::Win32::Graphics::{
    Direct3D::{
        D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        D3D11_SRV_DIMENSION_TEXTURE2D,
    },
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_INV_SRC_ALPHA,
        D3D11_BLEND_ONE, D3D11_BLEND_ZERO, D3D11_BOX, D3D11_RENDER_TARGET_VIEW_DESC,
        D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2D,
        D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_RTV,
        D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT,
        ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
        ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
        ID3D11VertexShader,
    },
    Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC},
};

use crate::directx_renderer::{
    RENDER_TARGET_FORMAT, create_constant_buffer, create_fragment_shader,
    create_opaque_blend_state, create_sum_blend_state, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};

const BLURRED_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

/// Matches the `GlassBlur` constant buffer.
#[repr(C)]
struct BlurParams {
    source_size: [f32; 2],
    covered_size: [f32; 2],
}

pub(crate) struct GlassPipeline {
    shadow: Pass,
    cutout: Pass,
    glass: Pass,
    blur: Pass,
    instance_buffer: Option<ID3D11Buffer>,
    blur_buffer: Option<ID3D11Buffer>,
    /// Exists only while there is glass to draw.
    backdrop: Option<Backdrop>,
}

/// How to draw one part of glass, or a level of the blur.
struct Pass {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    blend_state: ID3D11BlendState,
}

impl Pass {
    fn new(
        device: &ID3D11Device,
        module: ShaderModule,
        blend_state: ID3D11BlendState,
    ) -> Result<Self> {
        Ok(Self {
            vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(module, ShaderStage::Fragment)?)?,
            blend_state,
        })
    }

    fn bind(&self, context: &ID3D11DeviceContext) {
        // SAFETY: All objects belong to the device of `context`, which keeps them alive.
        unsafe {
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(&self.fragment, None);
            context.OMSetBlendState(&self.blend_state, None, 0xFFFFFFFF);
        }
    }
}

/// What glass is drawn into.
pub(crate) struct GlassTarget<'a> {
    pub(crate) texture: &'a ID3D11Texture2D,
    pub(crate) view: &'a Option<ID3D11RenderTargetView>,
    pub(crate) viewport: &'a D3D11_VIEWPORT,
}

/// A copy of the frame and its blurred levels.
struct Backdrop {
    size: Size<DevicePixels>,
    scene: ID3D11Texture2D,
    scene_view: Option<ID3D11ShaderResourceView>,
    blurred_view: Option<ID3D11ShaderResourceView>,
    levels: Vec<BlurLevel>,
}

struct BlurLevel {
    target: Option<ID3D11RenderTargetView>,
    view: Option<ID3D11ShaderResourceView>,
}

impl GlassPipeline {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        let sum = |source, destination| create_sum_blend_state(device, source, destination);
        Ok(Self {
            shadow: Pass::new(
                device,
                ShaderModule::GlassShadow,
                sum(D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA)?,
            )?,
            cutout: Pass::new(
                device,
                ShaderModule::GlassCutout,
                sum(D3D11_BLEND_ZERO, D3D11_BLEND_INV_SRC_ALPHA)?,
            )?,
            glass: Pass::new(
                device,
                ShaderModule::Glass,
                sum(D3D11_BLEND_ONE, D3D11_BLEND_ONE)?,
            )?,
            blur: Pass::new(
                device,
                ShaderModule::GlassBlur,
                create_opaque_blend_state(device)?,
            )?,
            instance_buffer: create_constant_buffer::<GlassInstance>(device)?,
            blur_buffer: create_constant_buffer::<BlurParams>(device)?,
            backdrop: None,
        })
    }

    /// Frees the memory that only glass needs.
    pub(crate) fn release_backdrop(&mut self) {
        self.backdrop = None;
    }

    /// Draws `glasses` over `target`. Leaves the render target, the viewport and the constant
    /// buffers changed; the caller has to set them again.
    pub(crate) fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        target: GlassTarget,
        glasses: &[PaintGlass],
    ) -> Result<()> {
        let size = Size {
            width: DevicePixels(target.viewport.Width as i32),
            height: DevicePixels(target.viewport.Height as i32),
        };
        if self
            .backdrop
            .as_ref()
            .is_none_or(|backdrop| backdrop.size != size)
        {
            self.backdrop = None;
            self.backdrop = Some(Backdrop::new(device, size)?);
        }
        let backdrop = self.backdrop.as_ref().context("missing glass backdrop")?;
        let instance_buffer = self
            .instance_buffer
            .as_ref()
            .context("missing glass buffer")?;

        // SAFETY: The sampler belongs to the device of `context`, which copies the slice.
        unsafe { context.PSSetSamplers(0, Some(slice::from_ref(sampler))) };
        self.blur(context, backdrop, target.texture, glasses)?;

        // SAFETY: As above. Without a depth buffer the depth test always passes: glass is over
        // everything that was drawn before it.
        unsafe {
            context.OMSetRenderTargets(Some(slice::from_ref(target.view)), None);
            context.RSSetViewports(Some(slice::from_ref(target.viewport)));
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetConstantBuffers(0, Some(slice::from_ref(&self.instance_buffer)));
            context.PSSetConstantBuffers(0, Some(slice::from_ref(&self.instance_buffer)));
            context.PSSetShaderResources(
                0,
                Some(&[backdrop.scene_view.clone(), backdrop.blurred_view.clone()]),
            );
        }
        // SAFETY: The vertex shaders need no buffers other than the bound ones.
        let draw = || unsafe { context.Draw(4, 0) };
        // The shadow of one glass can reach another, so all of them are drawn first.
        self.shadow.bind(context);
        for glass in glasses.iter().filter(|glass| glass.has_shadow()) {
            update_buffer(context, instance_buffer, &[GlassInstance::new(glass, size)])?;
            draw();
        }
        for glass in glasses {
            update_buffer(context, instance_buffer, &[GlassInstance::new(glass, size)])?;
            for pass in [&self.cutout, &self.glass] {
                pass.bind(context);
                draw();
            }
        }
        // SAFETY: Unbinds the textures, which are written before the next glass.
        unsafe { context.PSSetShaderResources(0, Some(&[None, None])) };
        Ok(())
    }

    /// Copies and blurs the parts of `frame` that can be seen through `glasses`.
    fn blur(
        &self,
        context: &ID3D11DeviceContext,
        backdrop: &Backdrop,
        frame: &ID3D11Texture2D,
        glasses: &[PaintGlass],
    ) -> Result<()> {
        let blur_buffer = self
            .blur_buffer
            .as_ref()
            .context("missing glass blur buffer")?;
        let viewport = [backdrop.size.width.0 as u32, backdrop.size.height.0 as u32];
        let padded = glass_padded_size(backdrop.size);
        let GlassCapture { areas, levels } = glass_capture(glasses, backdrop.size);

        self.blur.bind(context);
        // SAFETY: The areas lie within the textures, which belong to the device of `context` and
        // aren't bound as render targets and shader resources at once.
        unsafe {
            context.PSSetShaderResources(0, Some(&[None, None]));
            for area in &areas {
                context.CopySubresourceRegion(
                    &backdrop.scene,
                    0,
                    area.left,
                    area.top,
                    0,
                    frame,
                    0,
                    Some(&D3D11_BOX {
                        left: area.left,
                        top: area.top,
                        front: 0,
                        right: area.right.min(viewport[0]),
                        bottom: area.bottom.min(viewport[1]),
                        back: 1,
                    }),
                );
            }
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.PSSetConstantBuffers(1, Some(slice::from_ref(&self.blur_buffer)));
        }

        let mut source = &backdrop.scene_view;
        for (index, level) in backdrop.levels.iter().take(levels as usize).enumerate() {
            let source_scale = (1u32 << index) as f32;
            let source_size = if index == 0 { viewport } else { padded };
            update_buffer(
                context,
                blur_buffer,
                &[BlurParams {
                    source_size: source_size.map(|length| length as f32 / source_scale),
                    covered_size: viewport.map(|length| length as f32 / source_scale),
                }],
            )?;
            let scale = 2 << index;
            // SAFETY: As above.
            unsafe {
                context.PSSetShaderResources(0, Some(&[None]));
                context.OMSetRenderTargets(Some(slice::from_ref(&level.target)), None);
                context.PSSetShaderResources(0, Some(slice::from_ref(source)));
                for area in &areas {
                    context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                        TopLeftX: (area.left / scale) as f32,
                        TopLeftY: (area.top / scale) as f32,
                        Width: ((area.right - area.left) / scale) as f32,
                        Height: ((area.bottom - area.top) / scale) as f32,
                        MinDepth: 0.0,
                        MaxDepth: 1.0,
                    }]));
                    context.Draw(3, 0);
                }
            }
            source = &level.view;
        }
        Ok(())
    }
}

impl Backdrop {
    fn new(device: &ID3D11Device, size: Size<DevicePixels>) -> Result<Self> {
        let scene = create_texture(
            device,
            [size.width.0 as u32, size.height.0 as u32],
            1,
            RENDER_TARGET_FORMAT,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
        )?;
        let blurred = create_texture(
            device,
            glass_padded_size(size).map(|length| length / 2),
            GLASS_BLUR_LEVELS,
            BLURRED_FORMAT,
            (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        )?;

        let mut scene_view = None;
        let mut blurred_view = None;
        // SAFETY: The textures were created with this device and can be bound to shaders.
        unsafe {
            device.CreateShaderResourceView(&scene, None, Some(&mut scene_view))?;
            device.CreateShaderResourceView(&blurred, None, Some(&mut blurred_view))?;
        }

        let levels = (0..GLASS_BLUR_LEVELS)
            .map(|level| {
                let target_desc = D3D11_RENDER_TARGET_VIEW_DESC {
                    Format: BLURRED_FORMAT,
                    ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_RTV { MipSlice: level },
                    },
                };
                let view_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: BLURRED_FORMAT,
                    ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV {
                            MostDetailedMip: level,
                            MipLevels: 1,
                        },
                    },
                };
                let mut target = None;
                let mut view = None;
                // SAFETY: `blurred` has this level and was created for both kinds of view.
                unsafe {
                    device.CreateRenderTargetView(
                        &blurred,
                        Some(&target_desc),
                        Some(&mut target),
                    )?;
                    device.CreateShaderResourceView(&blurred, Some(&view_desc), Some(&mut view))?;
                }
                Ok(BlurLevel { target, view })
            })
            .collect::<Result<_>>()?;

        Ok(Self {
            size,
            scene,
            scene_view,
            blurred_view,
            levels,
        })
    }
}

fn create_texture(
    device: &ID3D11Device,
    [width, height]: [u32; 2],
    levels: u32,
    format: DXGI_FORMAT,
    bind_flags: u32,
) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: levels,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind_flags,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut texture = None;
    // SAFETY: `desc` is valid for the call and there is no initial data.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
        .context("creating a glass texture")?;
    texture.context("missing glass texture")
}
