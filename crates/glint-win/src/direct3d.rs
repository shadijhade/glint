//! Direct3D 11 devices, and textures that something draws into and whose pixels are then read back. The media engine
//! draws a video's frames into one, and Windows' PDF reader a page.

use crate::error::{CallError, Named};
use windows::Win32::Foundation::{E_POINTER, E_UNEXPECTED, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_FLAG, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
use windows::core::{Error, Interface};

/// A device and the context that runs its commands, which takes the calls of several threads one after the other.
pub(crate) struct Device {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
}

impl Device {
    /// A device of `driver`'s kind.
    ///
    /// # Errors
    ///
    /// When Windows can't make one.
    pub(crate) fn new(driver: D3D_DRIVER_TYPE, flags: D3D11_CREATE_DEVICE_FLAG) -> Result<Self, CallError> {
        let (mut device, mut context) = (None, None);
        // SAFETY: the out parameters are locals that outlive the call, and the other pointers are null, which stand for
        // the first adapter and the usual feature levels.
        unsafe {
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                driver,
                HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )
        }
        .named("D3D11CreateDevice")?;
        let (device, context) = device
            .zip(context)
            .ok_or_else(|| Error::from(E_POINTER))
            .named("D3D11CreateDevice")?;
        // What draws on the device may do so from threads of its own while this side reads pictures back.
        let multithread: ID3D11Multithread = device.cast().named("IUnknown::QueryInterface")?;
        // SAFETY: the device is alive. The answer, what was set before, has no use here.
        let _ = unsafe { multithread.SetMultithreadProtected(true) };
        Ok(Self { device, context })
    }

    /// The device itself, for the part of Windows that draws on it.
    pub(crate) fn raw(&self) -> &ID3D11Device {
        &self.device
    }

    /// A texture of `size` pixels to draw into.
    ///
    /// # Errors
    ///
    /// When a side is 0 or longer than the device takes (16,384 pixels or more), or there is no memory for it.
    pub(crate) fn canvas(&self, size: (u32, u32)) -> Result<Canvas, CallError> {
        let drawn = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0.cast_unsigned(),
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let read = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
            ..drawn
        };
        Ok(Canvas {
            context: self.context.clone(),
            texture: self.texture(&drawn)?,
            staging: self.texture(&read)?,
            size,
        })
    }

    /// An empty texture.
    ///
    /// # Errors
    ///
    /// When the device can't make it.
    fn texture(&self, description: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D, CallError> {
        let mut texture = None;
        // SAFETY: the description and the out parameter outlive the call, and no first contents are given.
        unsafe { self.device.CreateTexture2D(description, None, Some(&raw mut texture)) }
            .and_then(|()| texture.ok_or_else(|| E_POINTER.into()))
            .named("ID3D11Device::CreateTexture2D")
    }
}

/// A texture to draw into, with the copy of it that the CPU reads.
pub(crate) struct Canvas {
    context: ID3D11DeviceContext,
    texture: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    size: (u32, u32),
}

impl Canvas {
    /// Its width and height in pixels.
    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The texture to draw into.
    pub(crate) fn texture(&self) -> &ID3D11Texture2D {
        &self.texture
    }

    /// What is drawn in it: opaque BGRA pixels, row after row from the top.
    ///
    /// # Errors
    ///
    /// When the device was lost, or has no memory left.
    pub(crate) fn read(&self) -> Result<Vec<u8>, CallError> {
        let (width, height) = self.size;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the textures are alive, of one size and format, and of the context's device. `Map` waits for the copy,
        // and then `pData` points at `height` rows, each `RowPitch` bytes after the one before, until `Unmap`, after
        // which nothing here reads them.
        let pixels = unsafe {
            self.context.CopyResource(&self.staging, &self.texture);
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
                .named("ID3D11DeviceContext::Map")?;
            let pitch = mapped.RowPitch as usize;
            let pixels = (!mapped.pData.is_null())
                .then(|| std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * height as usize))
                .and_then(|surface| packed_opaque(surface, pitch, width, height));
            self.context.Unmap(&self.staging, 0);
            pixels
        };
        pixels
            .ok_or_else(|| Error::from(E_UNEXPECTED))
            .named("ID3D11DeviceContext::Map")
    }
}

/// The pixels of a mapped surface of `height` rows that start `pitch` bytes apart, packed at `width` pixels a row and
/// made opaque. `None` for an empty size, or a surface smaller than the size says.
fn packed_opaque(surface: &[u8], pitch: usize, width: u32, height: u32) -> Option<Vec<u8>> {
    let (row, rows) = (width as usize * 4, height as usize);
    if row == 0 || rows == 0 || pitch < row || pitch.checked_mul(rows).is_none_or(|size| surface.len() < size) {
        return None;
    }
    let mut bgra = Vec::with_capacity(row * rows);
    for line in surface.chunks_exact(pitch).take(rows) {
        bgra.extend_from_slice(&line[..row]);
    }
    // The video processor leaves alpha at 0, which premultiplied drawing shows as nothing.
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    Some(bgra)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, ID3D11RenderTargetView};

    #[test]
    fn a_surface_is_packed_row_by_row_without_its_padding_and_made_opaque() {
        // Two rows of one pixel each, each padded to eight bytes.
        let surface = [1, 2, 3, 0, 9, 9, 9, 9, 4, 5, 6, 0, 9, 9, 9, 9];
        assert_eq!(packed_opaque(&surface, 8, 1, 2), Some(vec![1, 2, 3, 255, 4, 5, 6, 255]));
        let tight = packed_opaque(&surface, 4, 1, 4).expect("four rows of one pixel");
        assert_eq!(tight, [1, 2, 3, 255, 9, 9, 9, 255, 4, 5, 6, 255, 9, 9, 9, 255]);
        assert_eq!(packed_opaque(&surface, 2, 1, 2), None, "rows shorter than a pixel");
        assert_eq!(packed_opaque(&surface, 8, 1, 3), None, "fewer rows than the height");
        assert_eq!(packed_opaque(&surface, 8, 0, 2), None, "no width");
        assert_eq!(packed_opaque(&surface, 8, 1, 0), None, "no height");
    }

    #[test]
    fn what_is_drawn_into_a_canvas_is_read_back_at_its_size() {
        let device = Device::new(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT).expect("a software device");
        // Rows of 12 bytes, which a device pads.
        let canvas = device.canvas((3, 2)).expect("a small texture");
        assert_eq!(canvas.size(), (3, 2));
        let mut view: Option<ID3D11RenderTargetView> = None;
        // SAFETY: the texture is of this device and alive, and the view is a local.
        unsafe {
            device
                .device
                .CreateRenderTargetView(canvas.texture(), None, Some(&raw mut view))
                .expect("a view of the texture");
            let view = view.expect("a view of the texture");
            device.context.ClearRenderTargetView(&view, &[1., 0.2, 0., 0.]);
        }
        assert_eq!(canvas.read().expect("its pixels"), [0, 51, 255, 255].repeat(6));
    }

    #[test]
    fn a_canvas_of_no_size_or_far_too_large_is_refused() {
        let device = Device::new(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT).expect("a software device");
        for size in [(0, 5), (5, 0), (u32::MAX, 1)] {
            match device.canvas(size) {
                Ok(canvas) => panic!("a texture of {size:?}: {:?}", canvas.size()),
                Err(refused) => assert_eq!(refused.call(), "ID3D11Device::CreateTexture2D", "{size:?}"),
            }
        }
        assert!(device.canvas((16_384, 1)).is_ok());
    }
}
