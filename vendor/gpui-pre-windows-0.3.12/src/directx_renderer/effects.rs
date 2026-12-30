//! Glint: draws backdrops, pictures that the graphics card works out for every pixel of them from a short list of
//! steps, and does to the picture of the whole window what was asked for once it is drawn. Nothing here is made until
//! a scene has one of the two, and neither is drawn where Windows draws without a graphics card: there the steps of
//! one backdrop take longer than a frame has.

use std::ops::Range;

use super::*;

/// How many levels the picture has of what is bright in the window, the first being half the window's size. The
/// light round what is bright is taken from all of them.
const LEVELS: u32 = 5;

/// What draws backdrops and does what is done to the whole picture.
pub(super) struct EffectsRenderer {
    /// Made with the first backdrop.
    backdrops: Option<PipelineState<BackdropInstance>>,
    /// Made when something is to be done to the whole picture for the first time.
    post: Option<PostRenderer>,
    /// Whether Windows draws without a graphics card.
    is_slow: bool,
}

struct PostRenderer {
    pipeline: PipelineState<PostEffects>,
    /// Draws what is bright of the window, for the light round it.
    bright: PipelineState<PostEffects>,
    /// Stops at the edges of a texture.
    sampler: Option<ID3D11SamplerState>,
    /// Whether the graphics card makes the smaller levels of such a picture by itself.
    makes_levels: bool,
    seen: Option<Seen>,
}

/// The window as it is drawn, for the shader to read while it draws the window anew.
struct Seen {
    texture: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
    width: u32,
    height: u32,
    /// There only while there is light round what is bright.
    bright: Option<Bright>,
}

/// What is bright of the window, at half its size, and in smaller levels that the graphics card makes of that.
struct Bright {
    /// Its first level, to draw on. The texture lives as long as its views.
    target: Option<ID3D11RenderTargetView>,
    view: Option<ID3D11ShaderResourceView>,
    width: u32,
    height: u32,
}

/// A backdrop as the shader reads it: as it lies in memory.
#[derive(Clone, Copy)]
#[repr(C)]
struct BackdropInstance {
    bounds: Bounds<ScaledPixels>,
    content_mask: ContentMask<ScaledPixels>,
    scroll: [f32; 2],
    pointer: [f32; 2],
    zoom: f32,
    time: f32,
    opacity: f32,
    steps: u32,
    colors: [[f32; 4]; 5],
    program: [u32; BackdropProgram::MOST],
    numbers: [[f32; 4]; BackdropProgram::MOST],
}

// What `backdrop.hlsl` and `postfx.hlsl` take them to be.
const _: () = assert!(std::mem::size_of::<BackdropInstance>() == 784);
const _: () = assert!(std::mem::size_of::<PostEffects>() == 144);

impl BackdropInstance {
    fn of(backdrop: &Backdrop) -> Self {
        let inputs = &backdrop.inputs;
        let steps = backdrop.program.steps();
        let mut program = [0; BackdropProgram::MOST];
        for (slot, step) in program.iter_mut().zip(steps) {
            *slot = *step;
        }
        let mut numbers = [[0.; 4]; BackdropProgram::MOST];
        for (slot, number) in numbers.iter_mut().zip(backdrop.program.numbers()) {
            *slot = *number;
        }
        Self {
            bounds: backdrop.bounds,
            content_mask: backdrop.content_mask.clone(),
            scroll: [inputs.scroll.x, inputs.scroll.y],
            pointer: [inputs.pointer.x, inputs.pointer.y],
            zoom: inputs.zoom,
            time: inputs.time,
            opacity: inputs.opacity,
            steps: steps.len().min(BackdropProgram::MOST) as u32,
            colors: inputs.colors.map(|[red, green, blue]| [red, green, blue, 1.]),
            program,
            numbers,
        }
    }
}

impl EffectsRenderer {
    fn new(devices: &DirectXRendererDevices) -> Self {
        Self {
            backdrops: None,
            post: None,
            is_slow: glass::is_drawn_by_the_processor(&devices.adapter),
        }
    }
}

impl PostRenderer {
    fn new(device: &ID3D11Device) -> Result<Self> {
        // SAFETY: only asks the device what it can do with pictures of this kind.
        let can = unsafe { device.CheckFormatSupport(RENDER_TARGET_FORMAT) }.unwrap_or(0);
        Ok(Self {
            pipeline: PipelineState::new(
                device,
                "post_pipeline",
                ShaderModule::Post,
                1,
                glass::create_blend_state_that_replaces(device)?,
            )?,
            bright: PipelineState::new(
                device,
                "post_bright_pipeline",
                ShaderModule::PostBright,
                1,
                glass::create_blend_state_that_replaces(device)?,
            )?,
            sampler: glass::create_sampler_that_ends(device)?,
            makes_levels: can & D3D11_FORMAT_SUPPORT_MIP_AUTOGEN.0 as u32 != 0,
            seen: None,
        })
    }
}

impl Seen {
    fn new(device: &ID3D11Device, width: u32, height: u32, with_bright: bool) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: RENDER_TARGET_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: the description outlives the call, and the texture is written to a place of its own.
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
            .context("Creating the copy of the window")?;
        let texture = texture.context("no copy of the window")?;
        let mut view = None;
        // SAFETY: a view of the whole texture, which was made to be read by shaders.
        unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut view)) }?;
        let bright = if with_bright {
            Some(Bright::new(device, width.div_ceil(2), height.div_ceil(2))?)
        } else {
            None
        };
        Ok(Self {
            texture,
            view,
            width,
            height,
            bright,
        })
    }
}

impl Bright {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            // No more than a picture of this size has: each is half of the one before it, down to one pixel.
            MipLevels: LEVELS.min(u32::BITS - width.max(height).max(1).leading_zeros()),
            ArraySize: 1,
            Format: RENDER_TARGET_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            // Only a picture that is drawn on can have its smaller levels made by the graphics card.
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        let mut texture = None;
        // SAFETY: the description outlives the call, and the texture is written to a place of its own.
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
            .context("Creating the picture of what is bright")?;
        let texture = texture.context("no picture of what is bright")?;
        let first = D3D11_RENDER_TARGET_VIEW_DESC {
            Format: RENDER_TARGET_FORMAT,
            ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
            },
        };
        let (mut target, mut view) = (None, None);
        // SAFETY: the description names the first level, which every texture has, and outlives the call. The view is
        // of the whole texture, which was made to be read by shaders.
        unsafe {
            device.CreateRenderTargetView(&texture, Some(&first), Some(&mut target))?;
            device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        }
        Ok(Self {
            target,
            view,
            width,
            height,
        })
    }
}

impl DirectXRenderer {
    /// Gives the backdrops of a scene to the graphics card.
    pub(super) fn upload_backdrops(&mut self, backdrops: &[Backdrop]) -> Result<()> {
        let devices = self.devices.as_ref().context("devices missing")?;
        let effects = self
            .effects
            .get_or_insert_with(|| EffectsRenderer::new(devices));
        if effects.is_slow {
            return Ok(());
        }
        let pipeline = match &mut effects.backdrops {
            Some(pipeline) => pipeline,
            none => none.insert(
                PipelineState::new(
                    &devices.device,
                    "backdrop_pipeline",
                    ShaderModule::Backdrop,
                    1,
                    create_blend_state(&devices.device)?,
                )
                .context("Creating what draws backdrops")?,
            ),
        };
        let instances: Vec<_> = backdrops.iter().map(BackdropInstance::of).collect();
        pipeline.update_buffer(&devices.device, &devices.device_context, &instances)
    }

    /// Draws some of the scene's backdrops over what is painted so far.
    pub(super) fn draw_backdrops(&mut self, range: Range<usize>) -> Result<()> {
        let devices = self.devices.as_ref().context("devices missing")?;
        // There is none where Windows draws without a graphics card.
        let Some(pipeline) = self
            .effects
            .as_ref()
            .and_then(|effects| effects.backdrops.as_ref())
        else {
            return Ok(());
        };
        pipeline.draw_range(
            &devices.device_context,
            self.globals
                .batch_params_buffer
                .as_ref()
                .context("batch params buffer missing")?,
            range.start as u32,
            range.len() as u32,
        )
    }

    /// Does `pass` to the window as it is drawn: copies it, and draws all of it anew from the copy.
    pub(super) fn draw_post_effects(&mut self, pass: &PostPass) -> Result<()> {
        if pass.effects.is_none() {
            return Ok(());
        }
        let devices = self.devices.as_ref().context("devices missing")?;
        let resources = self.resources.as_ref().context("resources missing")?;
        let effects = self
            .effects
            .get_or_insert_with(|| EffectsRenderer::new(devices));
        if effects.is_slow {
            return Ok(());
        }
        let post = match &mut effects.post {
            Some(post) => post,
            none => none.insert(
                PostRenderer::new(&devices.device)
                    .context("Creating what is done to the whole picture")?,
            ),
        };
        let window = resources
            .render_target
            .as_ref()
            .context("missing render target")?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: only reads what the texture says about itself, into a place of its own.
        unsafe { window.GetDesc(&mut desc) };
        let (width, height) = (desc.Width, desc.Height);
        // Light round what is bright needs a picture of what is bright, in levels that the graphics card makes.
        let with_bright = pass.effects.blurs() && post.makes_levels;
        let fits = |seen: &Seen| {
            seen.width == width && seen.height == height && seen.bright.is_some() == with_bright
        };
        if !post.seen.as_ref().is_some_and(fits) {
            // The old one is given back before there is a new one.
            post.seen = None;
            post.seen = Some(Seen::new(&devices.device, width, height, with_bright)?);
        }
        let seen = post.seen.as_ref().context("no copy of the window")?;
        let context = &devices.device_context;
        let mut effects = pass.effects;
        if seen.bright.is_none() {
            (effects.bloom, effects.glow) = (0., 0.);
        }

        // SAFETY: both textures have the window's size and format, and the copy is read by no shader while it is
        // written.
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.CopySubresourceRegion(&seen.texture, 0, 0, 0, 0, window, 0, None);
        }
        if let Some(bright) = &seen.bright {
            post.bright
                .update_buffer(&devices.device, context, &[effects])?;
            // SAFETY: the target is alive as long as `seen` is, and is read by no shader while it is drawn on.
            unsafe {
                context.PSSetShaderResources(2, Some(&[None]));
                context.OMSetRenderTargets(Some(slice::from_ref(&bright.target)), None);
                context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: bright.width as f32,
                    Height: bright.height as f32,
                    MaxDepth: 1.0,
                    ..Default::default()
                }]));
            }
            post.bright.draw_with_texture(
                context,
                slice::from_ref(&seen.view),
                slice::from_ref(&post.sampler),
                1,
            )?;
            // SAFETY: the window's own target and viewport, as they were set when the frame began. The picture is no
            // longer drawn on when its smaller levels are made and when it is given to the shader.
            unsafe {
                context.OMSetRenderTargets(Some(slice::from_ref(&resources.render_target_view)), None);
                context.RSSetViewports(Some(slice::from_ref(&resources.viewport)));
                context.GenerateMips(bright.view.as_ref());
                context.PSSetShaderResources(2, Some(slice::from_ref(&bright.view)));
            }
        }
        post.pipeline
            .update_buffer(&devices.device, context, &[effects])?;
        // The window's own target and viewport are set: every batch leaves them so.
        post.pipeline.draw_with_texture(
            context,
            slice::from_ref(&seen.view),
            slice::from_ref(&post.sampler),
            1,
        )?;
        // SAFETY: takes the pictures away from the shaders, so that they can be written again.
        unsafe {
            context.VSSetShaderResources(0, Some(&[None]));
            context.PSSetShaderResources(0, Some(&[None]));
            context.PSSetShaderResources(2, Some(&[None]));
        }
        Ok(())
    }
}
