//! Pages of PDFs drawn by Windows' own PDF reader (`Windows.Data.Pdf`), at the size asked for in pixels.
//!
//! `PdfPage::RenderToStreamAsync` takes a size in a display's units and draws as many pixels more as that display's
//! scale says, and it can't be told or asked which display that is. The renderer Windows has for Direct3D apps
//! draws the same picture, takes its size in pixels, and needs no picture file in between.

use crate::direct3d::Device;
use crate::error::{CallError, Named};
use std::ffi::c_void;
use std::sync::LazyLock;
use windows::Data::Pdf::PdfPage;
use windows::Win32::Foundation::{E_POINTER, ERROR_MOD_NOT_FOUND, POINT};
use windows::Win32::Graphics::Direct2D::Common::D2D_COLOR_F;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::D3D11_CREATE_DEVICE_BGRA_SUPPORT;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::WinRT::Pdf::{IPdfRendererNative, PDF_RENDER_PARAMS};
use windows::core::{HRESULT, Interface, s, w};

/// `HRESULT PdfCreateRenderer(IDXGIDevice*, IPdfRendererNative**)`, of windows.data.pdf.interop.h.
type Create = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
type Found = unsafe extern "system" fn() -> isize;

/// The function, looked up once for the process and not linked, so that Windows' PDF reader is loaded when a page is
/// first drawn and not whenever Glint starts. Its DLL stays loaded for the life of the process.
static CREATE: LazyLock<Option<Create>> = LazyLock::new(|| {
    // SAFETY: the function is looked up by its documented name in a system DLL that stays loaded, and cast to its
    // documented signature.
    unsafe {
        let reader = LoadLibraryExW(w!("windows.data.pdf.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        Some(std::mem::transmute::<Found, Create>(GetProcAddress(
            reader,
            s!("PdfCreateRenderer"),
        )?))
    }
});

/// Draws pages of PDFs, one at a time. Others can draw on other threads meanwhile.
///
/// It draws on Windows' software device, which is as fast for a page as the GPU and draws it the same on every PC.
pub struct PageRenderer {
    device: Device,
    renderer: IPdfRendererNative,
}

impl PageRenderer {
    /// Makes one.
    ///
    /// # Errors
    ///
    /// When Windows has no PDF reader, or can't make the device.
    pub fn new() -> Result<Self, CallError> {
        let create = CREATE
            .ok_or_else(|| ERROR_MOD_NOT_FOUND.to_hresult().into())
            .named("PdfCreateRenderer")?;
        let device = Device::new(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT)?;
        let shared: IDXGIDevice = device.raw().cast().named("IUnknown::QueryInterface")?;
        let mut renderer = std::ptr::null_mut();
        // SAFETY: `shared` is alive and `renderer` a local. On success it holds one reference to the renderer, which
        // `from_raw` takes over.
        let renderer = unsafe {
            create(shared.as_raw(), &raw mut renderer).and_then(|| {
                if renderer.is_null() {
                    return Err(E_POINTER.into());
                }
                Ok(IPdfRendererNative::from_raw(renderer))
            })
        }
        .named("PdfCreateRenderer")?;
        Ok(Self { device, renderer })
    }

    /// All of `page` on white, `width` by `height` pixels: opaque BGRA, row after row from the top.
    ///
    /// # Errors
    ///
    /// When the page can't be drawn, or a side is 0 or longer than a texture can have (16,384 pixels or more). After an
    /// error this renderer may draw nothing more: its device is lost when the memory runs out.
    pub fn draw(&mut self, page: &PdfPage, width: u32, height: u32) -> Result<Vec<u8>, CallError> {
        let canvas = self.device.canvas((width, height))?;
        let surface: IDXGISurface = canvas.texture().cast().named("IUnknown::QueryInterface")?;
        let how = PDF_RENDER_PARAMS {
            DestinationWidth: width,
            DestinationHeight: height,
            BackgroundColor: D2D_COLOR_F {
                r: 1.,
                g: 1.,
                b: 1.,
                a: 1.,
            },
            // As `PdfPageRenderOptions` has it unless told otherwise: the page's colors are its author's.
            IgnoreHighContrast: 1,
            // The part of the page to draw: none named is all of it.
            ..PDF_RENDER_PARAMS::default()
        };
        // SAFETY: the page and the surface are alive, the surface is of the device the renderer was made for, and
        // `how` outlives the call. `&mut self` keeps a second page off the device until this one is drawn.
        unsafe {
            self.renderer
                .RenderPageToSurface(page, &surface, POINT::default(), Some(&raw const how))
        }
        .named("IPdfRendererNative::RenderPageToSurface")?;
        canvas.read()
    }
}
