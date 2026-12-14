//! The Direct3D 11 device the engine decodes on, and the texture a frame is scaled into and read back from.

use crate::direct3d::{Canvas, Device};
use crate::error::{CallError, Named};
use crate::media;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT};
use windows::Win32::Media::MediaFoundation::IMFDXGIDeviceManager;

/// The device the engine decodes on, and the texture for frames.
pub(super) struct Gpu {
    device: Device,
    pub(super) manager: IMFDXGIDeviceManager,
    /// What the engine draws frames into, at the size they are wanted.
    pub(super) canvas: Option<Canvas>,
}

impl Gpu {
    /// A device (the GPU's, else the software one), shared with the engine through a DXGI device manager.
    ///
    /// # Errors
    ///
    /// When neither a hardware nor a software device can be made (the software one's error), or the device manager
    /// can't be set up.
    ///
    /// # Safety
    /// Media Foundation is started on this thread.
    pub(super) unsafe fn new() -> Result<Gpu, CallError> {
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        let device =
            Device::new(D3D_DRIVER_TYPE_HARDWARE, flags).or_else(|_| Device::new(D3D_DRIVER_TYPE_WARP, flags))?;
        let (token, manager) = media::create_dxgi_device_manager()?;
        // SAFETY: Media Foundation is started on this thread (this function's contract), and the token came with the
        // manager.
        unsafe { manager.ResetDevice(device.raw(), token) }.named("IMFDXGIDeviceManager::ResetDevice")?;
        Ok(Gpu {
            device,
            manager,
            canvas: None,
        })
    }

    /// Makes the texture for frames `size`, unless it is that already. False when there is none of that size.
    pub(super) fn resize(&mut self, size: (u32, u32)) -> bool {
        if self.canvas.as_ref().is_none_or(|canvas| canvas.size() != size) {
            // The old one goes before the new one takes its memory.
            self.canvas = None;
            self.canvas = self.device.canvas(size).ok();
        }
        self.canvas.is_some()
    }
}
