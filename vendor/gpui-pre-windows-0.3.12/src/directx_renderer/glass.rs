//! Glint: draws glass. What is painted so far is copied out of the window, made smaller level by level, and the glass
//! is drawn from that: a level of half the size is one that is blurred twice as far.

use std::ops::Range;

use super::*;

/// How many levels there are, the first being the window as it is.
const LEVELS: u32 = 6;
/// What the size of the copy can be divided by, so that each level is half of the one before it.
const WHOLE: u32 = 1 << (LEVELS - 1);

/// What draws glass, and the textures it is drawn from.
pub(super) struct GlassRenderer {
    glass: PipelineState<Glass>,
    level: PipelineState<GlassLevel>,
    /// Stops at the edges of a texture, where the renderer's own starts again at the other side.
    sampler: Option<ID3D11SamplerState>,
    painted: Option<Painted>,
    /// Whether Windows draws without a graphics card.
    is_slow: bool,
}

/// What is painted so far, in levels.
struct Painted {
    texture: ID3D11Texture2D,
    all: Option<ID3D11ShaderResourceView>,
    levels: Vec<Level>,
    /// The size of the first level.
    width: u32,
    height: u32,
}

struct Level {
    target: Option<ID3D11RenderTargetView>,
    view: Option<ID3D11ShaderResourceView>,
}

/// How one level is drawn from the one before it. The shader reads it as it lies in memory.
#[derive(Clone, Copy)]
#[repr(C)]
struct GlassLevel {
    area: [f32; 4],
    pixel: [f32; 2],
    last: [f32; 2],
}

/// A part of the window, in pixels.
#[derive(Clone, Copy)]
struct Area {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Area {
    /// What the glasses look at, inside of a window of this size.
    fn of(glasses: &[Glass], width: u32, height: u32) -> Option<Self> {
        let looked_at = glasses
            .iter()
            .map(Glass::looks_at)
            .reduce(|all, one| all.union(&one))?;
        let within = |at: ScaledPixels, most: u32| at.as_f32().clamp(0., most as f32);
        let area = Self {
            left: within(looked_at.left(), width).floor() as u32,
            top: within(looked_at.top(), height).floor() as u32,
            right: within(looked_at.right(), width).ceil() as u32,
            bottom: within(looked_at.bottom(), height).ceil() as u32,
        };
        (area.left < area.right && area.top < area.bottom).then_some(area)
    }

    /// The part of the level `level` that shows it, as parts of a level that is `width` to `height`, with a pixel more
    /// on each side. At the window's edge it goes on to the end of the texture.
    fn in_level(self, level: u32, width: u32, height: u32) -> [f32; 4] {
        let pixel = 1u32 << level;
        let from = |at: u32, size: u32| (at / pixel).saturating_sub(1) as f32 * pixel as f32 / size as f32;
        let to = |at: u32, size: u32| {
            ((at.div_ceil(pixel) + 1) * pixel).min(size) as f32 / size as f32
        };
        [
            from(self.left, width),
            from(self.top, height),
            to(self.right, width),
            to(self.bottom, height),
        ]
    }
}

impl GlassRenderer {
    fn new(devices: &DirectXRendererDevices) -> Result<Self> {
        let device = &devices.device;
        Ok(Self {
            glass: PipelineState::new(
                device,
                "glass_pipeline",
                ShaderModule::Glass,
                8,
                create_blend_state_for_glass(device)?,
            )?,
            level: PipelineState::new(
                device,
                "glass_level_pipeline",
                ShaderModule::GlassLevel,
                1,
                create_blend_state_that_replaces(device)?,
            )?,
            sampler: create_sampler_that_ends(device)?,
            painted: None,
            is_slow: is_drawn_by_the_processor(&devices.adapter),
        })
    }

    pub(super) fn is_slow(&self) -> bool {
        self.is_slow
    }

    /// The textures for a window of this size.
    fn painted(&mut self, device: &ID3D11Device, width: u32, height: u32) -> Result<&Painted> {
        let (width, height) = (
            width.next_multiple_of(WHOLE),
            height.next_multiple_of(WHOLE),
        );
        let fits = |painted: &Painted| painted.width == width && painted.height == height;
        if !self.painted.as_ref().is_some_and(fits) {
            // The old ones are given back before there are new ones.
            self.painted = None;
        }
        match &mut self.painted {
            Some(painted) => Ok(painted),
            none => Ok(none.insert(Painted::new(device, width, height)?)),
        }
    }
}

impl Painted {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: LEVELS,
            ArraySize: 1,
            Format: RENDER_TARGET_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: the description outlives the call, and the texture is written to a place of its own.
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
            .context("Creating the texture behind glass")?;
        let texture = texture.context("no texture behind glass")?;
        let mut all = None;
        // SAFETY: a view of the whole texture, which was made to be read by shaders.
        unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut all)) }?;
        let levels = (0..LEVELS)
            .map(|level| Level::new(device, &texture, level))
            .collect::<Result<_>>()?;
        Ok(Self {
            texture,
            all,
            levels,
            width,
            height,
        })
    }
}

impl Level {
    fn new(device: &ID3D11Device, texture: &ID3D11Texture2D, level: u32) -> Result<Self> {
        let seen = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: RENDER_TARGET_FORMAT,
            ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: level,
                    MipLevels: 1,
                },
            },
        };
        let drawn = D3D11_RENDER_TARGET_VIEW_DESC {
            Format: RENDER_TARGET_FORMAT,
            ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_RTV { MipSlice: level },
            },
        };
        let (mut target, mut view) = (None, None);
        // SAFETY: both descriptions name a level that the texture has, and outlive the calls.
        unsafe {
            device.CreateShaderResourceView(texture, Some(&seen), Some(&mut view))?;
            device.CreateRenderTargetView(texture, Some(&drawn), Some(&mut target))?;
        }
        Ok(Self { target, view })
    }
}

impl DirectXRenderer {
    /// Gives the glasses of a scene to the graphics card.
    pub(super) fn upload_glasses(&mut self, glasses: &[Glass]) -> Result<()> {
        let devices = self.devices.as_ref().context("devices missing")?;
        let renderer = match &mut self.glass {
            Some(renderer) => renderer,
            none => none.insert(GlassRenderer::new(devices).context("Creating what draws glass")?),
        };
        renderer
            .glass
            .update_buffer(&devices.device, &devices.device_context, glasses)
    }

    /// Draws some of the scene's glasses over what is painted so far.
    pub(super) fn draw_glasses(&mut self, glasses: &[Glass], range: Range<usize>) -> Result<()> {
        let Some(area) = Area::of(&glasses[range.clone()], self.width, self.height) else {
            return Ok(());
        };
        let devices = self.devices.as_ref().context("devices missing")?;
        let resources = self.resources.as_ref().context("resources missing")?;
        let renderer = self.glass.as_mut().context("glass missing")?;
        renderer.painted(&devices.device, self.width, self.height)?;
        let painted = renderer.painted.as_ref().context("nothing behind glass")?;
        let context = &devices.device_context;

        copy_window(context, resources, painted, area)?;
        for level in 1..LEVELS {
            let whole = 1u32 << (level - 1);
            let pixel = [
                whole as f32 / painted.width as f32,
                whole as f32 / painted.height as f32,
            ];
            let last = |size: u32, pixel: f32| (size.div_ceil(whole) as f32 - 0.5) * pixel;
            let data = GlassLevel {
                area: area.in_level(level, painted.width, painted.height),
                pixel,
                last: [last(self.width, pixel[0]), last(self.height, pixel[1])],
            };
            renderer
                .level
                .update_buffer(&devices.device, context, &[data])?;
            // SAFETY: the views are alive as long as `painted` is, and no level is read while it is drawn.
            unsafe {
                context.PSSetShaderResources(0, Some(&[None]));
                context.OMSetRenderTargets(
                    Some(slice::from_ref(&painted.levels[level as usize].target)),
                    None,
                );
                context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: (painted.width >> level) as f32,
                    Height: (painted.height >> level) as f32,
                    MaxDepth: 1.0,
                    ..Default::default()
                }]));
            }
            renderer.level.draw_with_texture(
                context,
                slice::from_ref(&painted.levels[level as usize - 1].view),
                slice::from_ref(&renderer.sampler),
                1,
            )?;
        }

        // SAFETY: the window's own target and viewport, as they were set when the frame began.
        unsafe {
            context.OMSetRenderTargets(Some(slice::from_ref(&resources.render_target_view)), None);
            context.RSSetViewports(Some(slice::from_ref(&resources.viewport)));
        }
        renderer.glass.draw_range_with_texture(
            context,
            slice::from_ref(&painted.all),
            self.globals
                .batch_params_buffer
                .as_ref()
                .context("batch params buffer missing")?,
            slice::from_ref(&renderer.sampler),
            range.start as u32,
            range.len() as u32,
        )?;
        // SAFETY: takes the textures away from the shaders, so that they can be drawn on again.
        unsafe {
            context.VSSetShaderResources(0, Some(&[None]));
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

/// Copies the part `area` of the window, as it is painted so far, into the first level.
fn copy_window(
    context: &ID3D11DeviceContext,
    resources: &DirectXResources,
    painted: &Painted,
    area: Area,
) -> Result<()> {
    let window = resources
        .render_target
        .as_ref()
        .context("missing render target")?;
    let part = D3D11_BOX {
        left: area.left,
        top: area.top,
        front: 0,
        right: area.right,
        bottom: area.bottom,
        back: 1,
    };
    // SAFETY: both textures have the same format, and the part lies inside of the window, which is no larger than the
    // copy.
    unsafe {
        context.PSSetShaderResources(0, Some(&[None]));
        context.CopySubresourceRegion(
            &painted.texture,
            0,
            area.left,
            area.top,
            0,
            window,
            0,
            Some(&part),
        );
    }
    Ok(())
}

/// Glass has in it what is behind it, so it takes its place instead of being mixed with it. The shader says apart from
/// the color how much of the pixel it covers: a window can be see-through where the glass is.
fn create_blend_state_for_glass(device: &ID3D11Device) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0].BlendEnable = true.into();
    desc.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
    desc.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
    desc.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC1_COLOR;
    desc.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC1_ALPHA;
    desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    create_blend_state_of(device, &desc)
}

pub(super) fn create_blend_state_that_replaces(device: &ID3D11Device) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    create_blend_state_of(device, &desc)
}

fn create_blend_state_of(
    device: &ID3D11Device,
    desc: &D3D11_BLEND_DESC,
) -> Result<ID3D11BlendState> {
    let mut state = None;
    // SAFETY: the description outlives the call, and the state is written to a place of its own.
    unsafe { device.CreateBlendState(desc, Some(&mut state)) }?;
    state.context("no blend state")
}

pub(super) fn create_sampler_that_ends(device: &ID3D11Device) -> Result<Option<ID3D11SamplerState>> {
    let desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D11_COMPARISON_ALWAYS,
        MaxLOD: D3D11_FLOAT32_MAX,
        ..Default::default()
    };
    let mut sampler = None;
    // SAFETY: the description outlives the call, and the sampler is written to a place of its own.
    unsafe { device.CreateSamplerState(&desc, Some(&mut sampler)) }?;
    Ok(sampler)
}

/// Whether what Windows draws with is no graphics card but a program (WARP), as in a virtual machine.
pub(super) fn is_drawn_by_the_processor(adapter: &IDXGIAdapter1) -> bool {
    // SAFETY: only reads what the adapter says about itself.
    unsafe { adapter.GetDesc1() }
        .is_ok_and(|desc| desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0)
}
