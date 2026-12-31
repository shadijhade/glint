//! Windows metafiles, drawn on a surface in memory: the old ones (WMF) and the enhanced ones (EMF). Both are lists of
//! GDI calls, which GDI makes again. A file from anywhere can have it draw for minutes or run into a fault of its own, so
//! a program draws one in a process that it can end (glint-core's `metafile`).

use super::{MemoryDc, Selected, Surface};
use crate::error::CallError;
use glint_num::size_u32;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::ffi::c_void;
use windows::Win32::Foundation::{COLORREF, LPARAM, POINT, RECT, RECTL};
use windows::Win32::Graphics::Gdi::{
    BS_SOLID, COLORONCOLOR, CloseEnhMetaFile, CreateEnhMetaFileW, ENHMETAHEADER, ENHMETARECORD, EXTLOGPEN,
    EnumEnhMetaFile, EnumMetaFile, ExtCreatePen, GdiFlush, GetCurrentObject, GetEnhMetaFileHeader, GetObjectW,
    HANDLETABLE, HDC, HENHMETAFILE, HGDIOBJ, HMETAFILE, HPEN, LOGBRUSH, LOGPEN, LPtoDP, METARECORD, MM_ANISOTROPIC,
    OBJ_PEN, PEN_STYLE, PS_COSMETIC, PS_ENDCAP_ROUND, PS_GEOMETRIC, PS_JOIN_ROUND, PS_NULL, PS_STYLE_MASK,
    PS_TYPE_MASK, PlayEnhMetaFileRecord, PlayMetaFileRecord, SelectObject, SetEnhMetaFileBits, SetMapMode,
    SetMetaFileBitsEx, SetStretchBltMode, SetViewportExtEx, SetWindowExtEx, SetWindowOrgEx,
};
use windows::core::{Owned, PCWSTR};

/// The records of an old metafile that aren't played, as what draws it says where it goes: `SetMapMode`,
/// `SetViewportOrg`, `SetViewportExt`, `OffsetViewportOrg` and `ScaleViewportExt`. Neither is `Escape`, which is for a
/// printer's driver and has been a way into programs.
const OLD_LEFT_OUT: [u16; 6] = [0x0103, 0x020D, 0x020E, 0x0211, 0x0412, 0x0626];
/// Those of an old one that change how large its units are drawn: `RestoreDC`, `SetWindowExt` and `ScaleWindowExt`.
const OLD_SCALES: [u16; 3] = [0x0127, 0x020C, 0x0410];
/// The records of an enhanced metafile that aren't played: comments, color profiles (which can name a file, on another
/// computer too), what is for a driver, and OpenGL's.
const LEFT_OUT: [u32; 15] = [70, 98, 99, 100, 101, 102, 103, 105, 106, 110, 111, 112, 113, 121, 122];
/// Those of an enhanced one that change how large its units are drawn: `SetWindowExtEx`, `SetViewportExtEx`,
/// `SetMapMode`, `ScaleViewportExtEx`, `ScaleWindowExtEx`, `RestoreDC`, `SetWorldTransform` and
/// `ModifyWorldTransform`.
const SCALES: [u32; 8] = [9, 11, 17, 31, 32, 34, 35, 36];

/// The part of an old metafile that is its picture, in the units it is drawn in. A side is below zero where its axis goes
/// up, or to the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The picture's left edge.
    pub left: i32,
    /// Its top edge.
    pub top: i32,
    /// How far it goes from there to its right edge.
    pub width: i32,
    /// How far it goes to its bottom edge.
    pub height: i32,
}

/// A metafile, drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn<T> {
    /// What was made of its pixels.
    pub made: T,
    /// Some of its lines are thinner than was asked for.
    pub is_thin: bool,
}

/// How to draw a metafile.
#[derive(Clone, Copy, Debug)]
pub struct How {
    /// How many pixels it gets from left to right.
    pub width: u32,
    /// How many it gets from top to bottom.
    pub height: u32,
    /// What each byte of the surface is before.
    pub paper: u8,
    /// How many pixels wide its thinnest lines are drawn.
    pub thinnest: u16,
}

/// A metafile in memory.
#[derive(Debug)]
pub enum Metafile {
    /// An old one (WMF), and which part of it is its picture.
    Old(Owned<HMETAFILE>, Frame),
    /// An enhanced one (EMF), which says that itself.
    Enhanced(Owned<HENHMETAFILE>),
}

impl Metafile {
    /// The old metafile whose bytes are `bits`, from its `METAHEADER` on, with the picture in `frame`.
    ///
    /// # Errors
    ///
    /// When Windows doesn't take them for one.
    pub fn old(bits: &[u8], frame: Frame) -> Result<Self, CallError> {
        Ok(Self::Old(old_file(bits)?, frame))
    }

    /// The enhanced metafile whose bytes are `bits`.
    ///
    /// # Errors
    ///
    /// When Windows doesn't take them for one.
    pub fn enhanced(bits: &[u8]) -> Result<Self, CallError> {
        // SAFETY: the call copies `bits`, which it is given with their length.
        let file = unsafe { SetEnhMetaFileBits(bits) };
        if file.is_invalid() {
            return Err(CallError::last("SetEnhMetaFileBits"));
        }
        // SAFETY: a metafile just made, which nothing else owns or deletes.
        Ok(Self::Enhanced(unsafe { Owned::new(file) }))
    }

    /// Draws it as `how` says, over all of a surface of that size, and gives what `make` makes of the surface: each pixel
    /// as blue, green and red, and a byte that says nothing, row by row from the top.
    ///
    /// # Errors
    ///
    /// When GDI can't make the surface. A record that can't be played is passed over.
    pub fn draw<T>(&self, how: How, make: impl FnOnce(&[u8]) -> T) -> Result<Drawn<T>, CallError> {
        let How {
            width,
            height,
            paper,
            thinnest,
        } = how;
        let mut surface = Surface::of(width, height)?;
        surface.pixels_mut().fill(paper);
        let pens = RefCell::new(Pens::of(thinnest));
        {
            let dc = MemoryDc::new()?;
            let _surface_in = Selected::new(&dc, &surface.bitmap);
            // SAFETY: the DC is alive. Its bitmaps are drawn smaller by leaving pixels out, unless the file says how.
            unsafe { SetStretchBltMode(dc.0, COLORONCOLOR) };
            let [right, bottom] = [width, height].map(u32::cast_signed);
            match self {
                Self::Old(file, frame) => {
                    frame.fill(dc.0, right, bottom);
                    play_old(dc.0, **file, &pens);
                }
                Self::Enhanced(file) => {
                    let whole = RECT {
                        left: 0,
                        top: 0,
                        right,
                        bottom,
                    };
                    // SAFETY: the DC and the metafile are alive, `whole` is a local that the call reads, and `pens`
                    // outlives the call, which is the only one to call `enhanced_record`, on this thread.
                    let _ = unsafe {
                        EnumEnhMetaFile(
                            Some(dc.0),
                            **file,
                            Some(enhanced_record),
                            Some((&raw const pens).cast::<c_void>()),
                            Some(&raw const whole),
                        )
                    };
                }
            }
            // The DC goes here, and with it its hold on the pens.
        }
        // SAFETY: no arguments. Once it returns, the drawing is in the pixels.
        let _ = unsafe { GdiFlush() };
        Ok(Drawn {
            made: make(surface.pixels()),
            is_thin: pens.into_inner().is_thin,
        })
    }
}

/// The old metafile whose bytes are `bits`.
///
/// # Errors
///
/// When Windows doesn't take them for one.
fn old_file(bits: &[u8]) -> Result<Owned<HMETAFILE>, CallError> {
    // SAFETY: the call copies `bits`, which it is given with their length.
    let file = unsafe { SetMetaFileBitsEx(bits) };
    if file.is_invalid() {
        return Err(CallError::last("SetMetaFileBitsEx"));
    }
    // SAFETY: a metafile just made, which nothing else owns or deletes.
    Ok(unsafe { Owned::new(file) })
}

/// Plays all of `file` on `dc`, with its lines as wide as `pens` says.
fn play_old(dc: HDC, file: HMETAFILE, pens: &RefCell<Pens>) {
    let data = LPARAM(std::ptr::from_ref(pens).expose_provenance().cast_signed());
    // SAFETY: the DC and the metafile are alive, and `pens` outlives the call, which is the only one to call
    // `old_record`, on this thread.
    let _ = unsafe { EnumMetaFile(dc, file, Some(old_record), Some(data)) };
}

/// Where the old metafile of `bits` draws, for one that doesn't say how large it is. `None` when it draws nothing.
///
/// # Errors
///
/// When Windows doesn't take the bytes for one, or can't make another to draw it in.
pub fn drawn_in(bits: &[u8]) -> Result<Option<Frame>, CallError> {
    let file = old_file(bits)?;
    // SAFETY: no file, no frame and no words: the metafile is made in memory, as the screen is.
    let dc = unsafe { CreateEnhMetaFileW(None, PCWSTR::null(), None, PCWSTR::null()) };
    if dc.is_invalid() {
        return Err(CallError::last("CreateEnhMetaFileW"));
    }
    play_old(dc, *file, &RefCell::new(Pens::of(0)));
    // SAFETY: the DC is the one made above, and is closed once, here.
    let again = unsafe { CloseEnhMetaFile(dc) };
    if again.is_invalid() {
        return Err(CallError::last("CloseEnhMetaFile"));
    }
    // SAFETY: a metafile just made, which nothing else owns or deletes.
    let again = unsafe { Owned::new(again) };
    let mut header = ENHMETAHEADER::default();
    // SAFETY: the metafile is alive, and `header` is a local as large as the call is told.
    if unsafe { GetEnhMetaFileHeader(*again, size_u32::<ENHMETAHEADER>(), Some(&raw mut header)) } == 0 {
        return Err(CallError::last("GetEnhMetaFileHeader"));
    }
    let RECTL {
        left,
        top,
        right,
        bottom,
    } = header.rclBounds;
    // Its last pixels are in it. One that draws nothing ends before it begins.
    let side = |from: i32, to: i32| to.checked_sub(from)?.checked_add(1).filter(|side| *side > 0);
    Ok(side(left, right).zip(side(top, bottom)).map(|(width, height)| Frame {
        left,
        top,
        width,
        height,
    }))
}

impl Frame {
    /// Has `dc` draw this part over its first `right` by `bottom` pixels.
    fn fill(self, dc: HDC, right: i32, bottom: i32) {
        // SAFETY: the DC is alive, and nothing is asked for the values before.
        unsafe {
            SetMapMode(dc, MM_ANISOTROPIC);
            let _ = SetWindowOrgEx(dc, self.left, self.top, None);
            let _ = SetWindowExtEx(dc, self.width, self.height, None);
            let _ = SetViewportExtEx(dc, right, bottom, None);
        }
    }
}

/// Plays a record of an old metafile.
///
/// # Safety
///
/// `EnumMetaFile` calls this with what is its own, and `data` is the `RefCell<Pens>` that it was given.
unsafe extern "system" fn old_record(
    dc: HDC,
    objects: *const HANDLETABLE,
    record: *const METARECORD,
    count: i32,
    data: LPARAM,
) -> i32 {
    // SAFETY: the record is whole while this runs. It is read where it is, as nothing says that it is aligned.
    let function = unsafe { (&raw const (*record).rdFunction).read_unaligned() };
    if OLD_LEFT_OUT.contains(&function) {
        return 1;
    }
    let pens = std::ptr::with_exposed_provenance::<RefCell<Pens>>(data.0.cast_unsigned());
    // SAFETY: as the caller vouches. `EnumMetaFile` calls this on the thread that it was called on.
    let mut pens = unsafe { &*pens }.borrow_mut();
    pens.widen(dc);
    // SAFETY: as the caller vouches, for the DC, the record and the table of `count` objects.
    unsafe {
        let _ = PlayMetaFileRecord(dc, table(objects, count), record);
    }
    pens.is_new |= OLD_SCALES.contains(&function);
    1
}

/// Plays a record of an enhanced metafile.
///
/// # Safety
///
/// `EnumEnhMetaFile` calls this with what is its own, and `data` is the `RefCell<Pens>` that it was given.
unsafe extern "system" fn enhanced_record(
    dc: HDC,
    objects: *const HANDLETABLE,
    record: *const ENHMETARECORD,
    count: i32,
    data: LPARAM,
) -> i32 {
    // SAFETY: the record is whole while this runs. It is read where it is, as nothing says that it is aligned.
    let kind = unsafe { (&raw const (*record).iType).read_unaligned() }.0;
    if LEFT_OUT.contains(&kind) {
        return 1;
    }
    let pens = std::ptr::with_exposed_provenance::<RefCell<Pens>>(data.0.cast_unsigned());
    // SAFETY: as the caller vouches. `EnumEnhMetaFile` calls this on the thread that it was called on.
    let mut pens = unsafe { &*pens }.borrow_mut();
    pens.widen(dc);
    // SAFETY: as the caller vouches, for the DC, the record and the table of `count` objects.
    unsafe {
        let _ = PlayEnhMetaFileRecord(dc, table(objects, count), record);
    }
    pens.is_new |= SCALES.contains(&kind);
    1
}

/// The table of `count` objects at `objects`.
///
/// # Safety
///
/// It has as many, and is there for as long as what is given here.
unsafe fn table<'a>(objects: *const HANDLETABLE, count: i32) -> &'a [HANDLETABLE] {
    match usize::try_from(count) {
        // SAFETY: as the caller vouches.
        Ok(count) if !objects.is_null() => unsafe { std::slice::from_raw_parts(objects, count) },
        _ => &[],
    }
}

/// How a pen draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line {
    style: PEN_STYLE,
    color: COLORREF,
    /// In the units of what is drawn. One pixel is meant by zero.
    width: u32,
    /// It is a pixel wide however large the drawing is.
    is_one_pixel: bool,
}

/// Wider pens in place of those that draw lines thinner than is wanted. A picture that is drawn larger to be made smaller
/// again, for smooth edges, would have its thinnest lines all but gone.
struct Pens {
    /// In pixels. Nothing is widened for zero.
    thinnest: u16,
    /// The pen that was looked at last, which is as wide as it can be.
    seen: HGDIOBJ,
    /// How large a unit is drawn may have changed since.
    is_new: bool,
    made: Vec<(Line, Owned<HPEN>)>,
    /// A line stayed thinner than was wanted.
    is_thin: bool,
}

impl Pens {
    /// How many pens are made. A process has 10,000 objects of GDI's at most.
    const MOST: usize = 1000;

    fn of(thinnest: u16) -> Self {
        Self {
            thinnest,
            seen: HGDIOBJ::default(),
            is_new: true,
            made: Vec::new(),
            is_thin: false,
        }
    }

    /// Puts a wider pen into `dc` in place of the one in it, if that is thinner than is wanted.
    fn widen(&mut self, dc: HDC) {
        if self.thinnest <= 1 {
            return;
        }
        // SAFETY: the DC is alive.
        let pen = unsafe { GetCurrentObject(dc, OBJ_PEN) };
        if pen.is_invalid() || (pen == self.seen && !self.is_new) {
            return;
        }
        (self.seen, self.is_new) = (pen, false);
        let Some(line) = line_of(pen) else { return };
        let wanted = f64::from(self.thinnest);
        let unit = unit_of(dc);
        let width = if line.is_one_pixel {
            1.0
        } else {
            f64::from(line.width.max(1)) * unit
        };
        if width >= wanted || unit <= 0.0 {
            return;
        }
        // Too large a unit can't be a line's width: one of them is wider than is wanted by far.
        let units = (wanted / unit).ceil();
        if units * unit > 2.0 * wanted || units > f64::from(i32::MAX) {
            self.is_thin = true;
            return;
        }
        let wide = Line {
            width: glint_num::saturating_u32(units),
            is_one_pixel: false,
            ..line
        };
        let Some(pen) = self.pen(wide) else {
            self.is_thin = true;
            return;
        };
        // SAFETY: the DC is alive, and the pen for as long as `self`, which outlives it.
        unsafe { SelectObject(dc, pen) };
        self.seen = pen;
    }

    /// The pen that draws `line`.
    fn pen(&mut self, line: Line) -> Option<HGDIOBJ> {
        if let Some((_, pen)) = self.made.iter().find(|(made, _)| *made == line) {
            return Some((**pen).into());
        }
        if self.made.len() >= Self::MOST {
            return None;
        }
        let brush = LOGBRUSH {
            lbStyle: BS_SOLID,
            lbColor: line.color,
            lbHatch: 0,
        };
        let style = PS_GEOMETRIC | line.style | PS_ENDCAP_ROUND | PS_JOIN_ROUND;
        // SAFETY: `brush` is a local that the call reads, and there are no lengths of dashes.
        let pen = unsafe { ExtCreatePen(style, line.width, &raw const brush, None) };
        if pen.is_invalid() {
            return None;
        }
        // SAFETY: a pen just made, which nothing else owns or deletes.
        self.made.push((line, unsafe { Owned::new(pen) }));
        Some(pen.into())
    }
}

/// How `pen` draws. `None` for one that draws nothing, or something else than a color.
fn line_of(pen: HGDIOBJ) -> Option<Line> {
    /// A pen with its own dashes has up to 16 lengths after the rest.
    #[repr(C)]
    #[derive(Default)]
    struct Any {
        pen: EXTLOGPEN,
        lengths: [u32; 16],
    }
    let mut any = Any::default();
    let size = size_u32::<Any>().cast_signed();
    // SAFETY: the pen is alive, and `any` is a local as large as the call is told.
    let got = unsafe { GetObjectW(pen, size, Some((&raw mut any).cast())) };
    let got = u32::try_from(got).unwrap_or(0);
    let (style, color, width, is_one_pixel) = match got.cmp(&size_u32::<LOGPEN>()) {
        Ordering::Less => return None,
        Ordering::Equal => {
            // SAFETY: the call wrote a LOGPEN, which is no larger than `any` nor more strictly aligned.
            let pen = unsafe { (&raw const any).cast::<LOGPEN>().read() };
            let width = pen.lopnWidth.x.unsigned_abs();
            (PEN_STYLE(pen.lopnStyle.cast_signed()), pen.lopnColor, width, width == 0)
        }
        Ordering::Greater if any.pen.elpBrushStyle != BS_SOLID.0 => return None,
        Ordering::Greater => {
            let style = PEN_STYLE(any.pen.elpPenStyle.cast_signed());
            let is_cosmetic = style & PS_TYPE_MASK == PS_COSMETIC;
            (style, any.pen.elpColor, any.pen.elpWidth, is_cosmetic)
        }
    };
    let style = style & PS_STYLE_MASK;
    // Its own dashes and every other pixel (the styles from 7 on) can't be kept with another width.
    let style = if style.0 > 6 { PEN_STYLE(0) } else { style };
    (style != PS_NULL).then_some(Line {
        style,
        color,
        width,
        is_one_pixel,
    })
}

/// How many pixels one of the units is that `dc` draws in, the larger of across and down.
fn unit_of(dc: HDC) -> f64 {
    /// So many units are measured, as pixels are whole.
    const MEASURED: i32 = 10_000;
    let mut points = [(0, 0), (MEASURED, 0), (0, MEASURED)].map(|(x, y)| POINT { x, y });
    // SAFETY: the DC is alive, and the points are locals that the call writes.
    if !unsafe { LPtoDP(dc, &mut points) }.as_bool() {
        return 0.0;
    }
    let [from, across, down] = points;
    let length = |to: POINT| {
        let [x, y] = [(to.x, from.x), (to.y, from.y)].map(|(to, from)| f64::from(to) - f64::from(from));
        x.hypot(y) / f64::from(MEASURED)
    };
    length(across).max(length(down))
}

/// A metafile that GDI records on the spot, for tests here and above.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{CloseEnhMetaFile, CreateEnhMetaFileW, HDC, HENHMETAFILE, Owned, PCWSTR, RECT, SetMapMode};
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{
        BLACK_PEN, CreateSolidBrush, FillRect, GetDeviceCaps, GetEnhMetaFileBits, GetStockObject, HORZRES, HORZSIZE,
        LineTo, MM_ANISOTROPIC, MoveToEx, SelectObject, SetViewportExtEx, SetWindowExtEx, VERTRES, VERTSIZE,
    };

    /// The bytes of an enhanced metafile of 2 by 1 inches: a red square over its left half, and a line of one pixel across
    /// its right half.
    ///
    /// # Panics
    ///
    /// When GDI doesn't record it.
    #[must_use]
    pub fn recorded() -> Vec<u8> {
        recorded_with((5080, 2540), |dc| {
            let square = RECT {
                left: 0,
                top: 0,
                right: 2540,
                bottom: 2540,
            };
            // SAFETY: the DC is alive, and the brush and the square are locals that the calls read.
            unsafe {
                let red = Owned::new(CreateSolidBrush(COLORREF(0x0000_00FF)));
                FillRect(dc, &raw const square, *red);
                SelectObject(dc, GetStockObject(BLACK_PEN));
                let _ = MoveToEx(dc, 2540, 1270, None);
                let _ = LineTo(dc, 5080, 1270);
            }
        })
    }

    /// The bytes of an enhanced metafile of so many hundredths of a millimeter, which are its units too, with what `draw`
    /// draws.
    ///
    /// # Panics
    ///
    /// When GDI doesn't record.
    fn recorded_with((width, height): (i32, i32), draw: impl FnOnce(HDC)) -> Vec<u8> {
        let frame = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        // SAFETY: `frame` is a local that the call reads, and there are no names. The DC is closed once, and the metafile
        // is this value's to delete.
        let file: Owned<HENHMETAFILE> = unsafe {
            let dc = CreateEnhMetaFileW(None, PCWSTR::null(), Some(&raw const frame), PCWSTR::null());
            assert!(!dc.is_invalid(), "GDI records");
            SetMapMode(dc, MM_ANISOTROPIC);
            let caps = |of| GetDeviceCaps(Some(dc), of);
            let _ = SetWindowExtEx(dc, caps(HORZSIZE) * 100, caps(VERTSIZE) * 100, None);
            let _ = SetViewportExtEx(dc, caps(HORZRES), caps(VERTRES), None);
            draw(dc);
            Owned::new(CloseEnhMetaFile(dc))
        };
        // SAFETY: the metafile is alive. The first call says how many bytes there are, and the second fills as many.
        unsafe {
            let mut bytes = vec![0; GetEnhMetaFileBits(*file, None) as usize];
            assert!(GetEnhMetaFileBits(*file, Some(&mut bytes)) > 0, "it was recorded");
            bytes
        }
    }
}
