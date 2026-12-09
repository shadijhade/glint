//! The Direct3D 11 device the engine decodes on, and the textures a frame is scaled into and read back from.

use super::failed;
use crate::media;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
use windows::Win32::Media::MediaFoundation::IMFDXGIDeviceManager;
use windows::core::{BOOL, Interface};

/// `ID3D10Multithread`, which the media engine needs the device to have switched on (it uses the device from its
/// own threads while this one reads frames back). The `windows` features this crate has don't include
/// Direct3D 10, so the four methods are declared here (only their order matters to COM, so the names are Rust's).
#[windows::core::interface("9b7e4e00-342c-4106-a19f-4f2704f689f0")]
unsafe trait ID3D10Multithread: windows::core::IUnknown {
    fn enter(&self);
    fn leave(&self);
    fn set_multithread_protected(&self, protect: BOOL) -> BOOL;
    fn get_multithread_protected(&self) -> BOOL;
}

/// The textures a frame is scaled into and read back from, at one size.
pub(super) struct Target {
    pub(super) size: (u32, u32),
    /// The engine draws into this (a render target the GPU owns).
    pub(super) texture: ID3D11Texture2D,
    /// And it is copied here to be read by the CPU.
    pub(super) staging: ID3D11Texture2D,
}

/// The device the engine decodes on, and the textures for frames.
pub(super) struct Gpu {
    device: ID3D11Device,
    pub(super) context: ID3D11DeviceContext,
    pub(super) manager: IMFDXGIDeviceManager,
    pub(super) target: Option<Target>,
}

impl Gpu {
    /// A device (the GPU's, else the software one), shared with the engine through a DXGI device manager.
    ///
    /// # Errors
    ///
    /// When neither a hardware nor a software device can be made, or the device manager can't be set up (the message
    /// names the step).
    ///
    /// # Safety
    /// Media Foundation is started on this thread.
    pub(super) unsafe fn new() -> Result<Gpu, String> {
        // SAFETY: Media Foundation is started on this thread (this function's contract); the device and its manager
        // are made and used here.
        unsafe {
            let (mut device, mut context) = (None, None);
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
            let mut made = Err("no device".to_string());
            for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                made = make_device(driver, flags, &mut device, &mut context);
                if made.is_ok() {
                    break;
                }
            }
            made?;
            let (device, context) = device.zip(context).ok_or("Direct3D gave no device")?;
            // The engine uses the device from its own threads.
            let multithread: ID3D10Multithread = device.cast().map_err(failed("Direct3D"))?;
            let _ = multithread.set_multithread_protected(BOOL(1));
            let (token, manager) = media::create_dxgi_device_manager().map_err(failed("Media Foundation"))?;
            manager
                .ResetDevice(&device, token)
                .map_err(failed("Media Foundation"))?;
            Ok(Gpu {
                device,
                context,
                manager,
                target: None,
            })
        }
    }

    /// Textures of `size`, unless they are that size already.
    ///
    /// # Safety
    /// The device is the one made in [`Gpu::new`].
    pub(super) unsafe fn retarget(&mut self, size: (u32, u32)) -> bool {
        // SAFETY: the device is the one `Gpu::new` made (this function's contract), and the descriptions and out
        // parameters are locals.
        unsafe {
            if self.target.as_ref().is_some_and(|target| target.size == size) {
                return true;
            }
            self.target = None;
            let mut description = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut texture = None;
            if self
                .device
                .CreateTexture2D(&raw const description, None, Some(&raw mut texture))
                .is_err()
            {
                return false;
            }
            description.Usage = D3D11_USAGE_STAGING;
            description.BindFlags = 0;
            description.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            if self
                .device
                .CreateTexture2D(&raw const description, None, Some(&raw mut staging))
                .is_err()
            {
                return false;
            }
            if let (Some(texture), Some(staging)) = (texture, staging) {
                self.target = Some(Target { size, texture, staging });
                true
            } else {
                false
            }
        }
    }
}

/// `D3D11CreateDevice` for one kind of driver.
///
/// # Errors
///
/// When Windows can't make a device for `driver` (its error message).
///
/// # Safety
/// Plain FFI; the out parameters are the callers'.
unsafe fn make_device(
    driver: D3D_DRIVER_TYPE,
    flags: windows::Win32::Graphics::Direct3D11::D3D11_CREATE_DEVICE_FLAG,
    device: &mut Option<ID3D11Device>,
    context: &mut Option<ID3D11DeviceContext>,
) -> Result<(), String> {
    // SAFETY: plain FFI with out parameters the caller owns.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            driver,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(device),
            None,
            Some(context),
        )
        .map_err(|e| e.message())
    }
}
