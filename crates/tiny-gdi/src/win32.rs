//! Native Win32 GDI + GDI+ implementation for `tiny-gdi`.

mod shape;

use crate::{GdiError, ITALIC, RectF, Rgba, SizeF};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock, PoisonError};
use windows_sys::Win32::Foundation::{HWND, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateRectRgn,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, ETO_OPTIONS, ExtTextOutW, FF_SWISS, FW_BOLD,
    FW_SEMIBOLD, GGI_MARK_NONEXISTING_GLYPHS, GdiFlush, GetCharWidth32W, GetDC, GetGlyphIndicesW,
    GetTextExtentExPointW, GetTextExtentPoint32W, GetTextFaceW, GetTextMetricsW, HBITMAP, HDC,
    HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, RGBQUAD, ReleaseDC, SRCCOPY, SelectClipRgn, SelectObject,
    SetBkMode, SetTextCharacterExtra, SetTextColor, TEXTMETRICW, TRANSPARENT,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    CombineModeReplace, CompositingModeSourceCopy, CompositingModeSourceOver, FillModeAlternate,
    FlushIntentionSync, GdipAddPathArc, GdipClosePathFigure, GdipCreateBitmapFromScan0,
    GdipCreateFromHDC, GdipCreateImageAttributes, GdipCreatePath, GdipCreatePen1,
    GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen,
    GdipDisposeImage, GdipDisposeImageAttributes, GdipDrawEllipse, GdipDrawImageRectRect,
    GdipDrawLine, GdipDrawPath, GdipDrawRectangle, GdipFillEllipse, GdipFillPath,
    GdipFillRectangle, GdipFlush, GdipGraphicsClear, GdipResetClip, GdipSetClipRect,
    GdipSetCompositingMode, GdipSetImageAttributesWrapMode, GdipSetPenColor, GdipSetPenWidth,
    GdipSetPixelOffsetMode, GdipSetSmoothingMode, GdipSetSolidFillColor, GdiplusStartup,
    GdiplusStartupInput, GpBitmap, GpBrush, GpGraphics, GpImage, GpImageAttributes, GpPath, GpPen,
    GpSolidFill, PixelOffsetModeHalf, PixelOffsetModeNone, SmoothingModeAntiAlias,
    SmoothingModeNone, UnitPixel, WrapModeTileFlipXY,
};

pub use windows_sys::Win32::Foundation::HWND as Win32Hwnd;
pub use windows_sys::Win32::Graphics::Gdi::HDC as Win32Hdc;

static GDIPLUS_TOKEN: OnceLock<usize> = OnceLock::new();

fn ensure_gdiplus() -> Result<(), GdiError> {
    if GDIPLUS_TOKEN.get().is_some() {
        return Ok(());
    }
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    let mut token: usize = 0;
    let status = unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
    if status != 0 {
        return Err(GdiError::InitFailed);
    }
    let _ = GDIPLUS_TOKEN.set(token);
    Ok(())
}

/// The families added from memory, which hold every weight under one name.
static PRIVATE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Looks into [`PRIVATE`]. Only [`add_memory_font`] sets it, so that a program
/// that adds no font has none of this.
static IS_PRIVATE: OnceLock<fn(&str) -> bool> = OnceLock::new();

fn listed(family: &str) -> bool {
    PRIVATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|name| name == family)
}

fn is_private(family: &str) -> bool {
    IS_PRIVATE.get().is_some_and(|listed| listed(family))
}

/// Gives GDI the TTF or OTF file in `bytes`, for this process only and until it
/// ends. `family` is the name inside the file, by which text then asks for it;
/// GDI takes the face whose weight is nearest to the one asked for, and draws a
/// variable font at its default weight.
pub fn add_memory_font(family: &str, bytes: &[u8]) -> bool {
    let Ok(length) = u32::try_from(bytes.len()) else {
        return false;
    };
    let count = 0u32;
    // SAFETY: the call copies the bytes before it returns, and writes the count.
    let handle =
        unsafe { AddFontMemResourceEx(bytes.as_ptr().cast(), length, std::ptr::null(), &count) };
    if handle.is_null() {
        return false;
    }
    PRIVATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(family.to_owned());
    IS_PRIVATE.get_or_init(|| listed);
    true
}

/// How far to move the pen after each UTF-16 unit when digits are tabular, and
/// how far right of its place the first one starts. The font to use is selected
/// in `dc` and its character extra is zero, and `cell` is the width of a digit.
fn tabular_advances(dc: HDC, text: &[u16], extra: i32, cell: i32) -> (i32, Vec<i32>) {
    let mut ends = vec![0i32; text.len()];
    let mut size = SIZE::default();
    unsafe {
        GetTextExtentExPointW(
            dc,
            text.as_ptr(),
            text.len() as i32,
            0,
            null_mut(),
            ends.as_mut_ptr(),
            &mut size,
        );
    }
    let mut lead = 0;
    let mut advances: Vec<i32> = Vec::with_capacity(text.len());
    let mut before = 0;
    for (i, (&unit, &end)) in text.iter().zip(&ends).enumerate() {
        let mut advance = end - before;
        before = end;
        if (u16::from(b'0')..=u16::from(b'9')).contains(&unit) {
            // Centred in the cell: what is left of it goes before the digit.
            let left = (cell - advance) / 2;
            match advances.last_mut() {
                Some(previous) if i > 0 => *previous += left,
                _ => lead = left,
            }
            advance = cell - left;
        }
        advances.push(advance + extra);
    }
    (lead, advances)
}

/// The width of the widest digit, when `text` has digits and the font selected
/// in `dc` gives them different widths. `None` leaves the text to be drawn
/// whole. Its character extra is zero.
fn uneven_digit_cell(dc: HDC, text: &[u16]) -> Option<i32> {
    let digit = |unit: &u16| (u16::from(b'0')..=u16::from(b'9')).contains(unit);
    if !text.iter().any(digit) {
        return None;
    }
    // One call for all ten: this runs for every run of tabular text.
    let mut widths = [0i32; 10];
    if unsafe { GetCharWidth32W(dc, u32::from(b'0'), u32::from(b'9'), widths.as_mut_ptr()) } == 0 {
        return None;
    }
    let widest = widths.into_iter().max()?;
    widths
        .iter()
        .any(|&width| width != widest)
        .then_some(widest)
}

/// Draws `text` from `(x, y)` in the font selected in `dc`, with `advances`
/// after each UTF-16 unit if given. Longer than GDI takes at once, it is drawn
/// in parts.
unsafe fn text_out(dc: HDC, mut x: i32, y: i32, mut text: &[u16], mut advances: Option<&[i32]>) {
    const MOST: usize = 8192;
    while !text.is_empty() {
        let mut len = text.len().min(MOST);
        // Not between the two halves of a character.
        if text
            .get(len)
            .is_some_and(|unit| (0xDC00..0xE000).contains(unit))
        {
            len -= 1;
        }
        let (part, rest) = text.split_at(len);
        let (steps, after) = match advances {
            Some(all) => {
                let (steps, after) = all.split_at(len);
                (Some(steps), Some(after))
            }
            None => (None, None),
        };
        let options: ETO_OPTIONS = 0;
        unsafe {
            ExtTextOutW(
                dc,
                x,
                y,
                options,
                null_mut(),
                part.as_ptr(),
                len as u32,
                steps.map_or(null_mut::<i32>().cast_const(), <[i32]>::as_ptr),
            );
            if !rest.is_empty() {
                x += steps.map_or_else(
                    || {
                        let mut size = SIZE::default();
                        GetTextExtentPoint32W(dc, part.as_ptr(), len as i32, &mut size);
                        size.cx
                    },
                    |steps| steps.iter().sum(),
                );
            }
        }
        (text, advances) = (rest, after);
    }
}

/// The letter spacing in pixels and, when tabular digits need them, how far
/// right of its place the text starts and how far to move after each unit. The
/// character extra of `dc` is zero.
fn placing(
    dc: HDC,
    text: &[u16],
    px: i32,
    (letter, tabular): (i16, bool),
) -> (i32, Option<(i32, Vec<i32>)>) {
    let extra = (px as f32 * f32::from(letter) / 1000.0).round() as i32;
    let cell = tabular.then(|| uneven_digit_cell(dc, text)).flatten();
    (
        extra,
        cell.map(|cell| tabular_advances(dc, text, extra, cell)),
    )
}

/// The size of `text` in the font selected in `dc`, in pixels, with the letter
/// spacing and the digits as `draw` of the canvas places them.
fn extent(dc: HDC, text: &[u16], px: i32, spacing: (i16, bool)) -> SIZE {
    let (extra, placed) = placing(dc, text, px, spacing);
    let mut size = SIZE::default();
    unsafe {
        SetTextCharacterExtra(dc, if placed.is_some() { 0 } else { extra });
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
        if let Some((lead, advances)) = placed {
            size.cx = lead + advances.iter().sum::<i32>();
        }
        SetTextCharacterExtra(dc, 0);
    }
    size
}

/// GDI synthesizes a weight that a family lacks, and keeps real Semibold faces
/// under their own family name ("Segoe UI Semibold"). So weight 600 selects that
/// face when it is installed and otherwise asks for Bold.
fn resolve_gdi_font(dc: HDC, family: &str, pixel_height: i32, weight: u16) -> HFONT {
    if i32::from(weight & !ITALIC) != FW_SEMIBOLD as i32 || is_private(family) {
        return create_gdi_font(family, pixel_height, weight);
    }
    let name = if family.ends_with(" Semibold") {
        family.to_owned()
    } else {
        format!("{family} Semibold")
    };
    let font = create_gdi_font(&name, pixel_height, weight);
    let mut face = [0u16; 32];
    let len = unsafe {
        let old = SelectObject(dc, font);
        let len = GetTextFaceW(dc, face.len() as i32, face.as_mut_ptr());
        SelectObject(dc, old);
        len
    };
    // The returned length includes the terminating NUL.
    let found = String::from_utf16_lossy(&face[..(len.max(1) - 1) as usize]);
    if found.eq_ignore_ascii_case(&name) {
        return font;
    }
    unsafe { DeleteObject(font) };
    create_gdi_font(family, pixel_height, FW_BOLD as u16 | (weight & ITALIC))
}

/// Whether `font` itself lacks a character of `text`, which GDI then takes from
/// a linked font. Surrogate pairs are not asked about: emoji have no weight.
fn lacks_glyphs(dc: HDC, font: HFONT, text: &[u16]) -> bool {
    let beyond: Vec<u16> = text
        .iter()
        .copied()
        .filter(|&c| c >= 0x80 && !(0xD800..=0xDFFF).contains(&c))
        .collect();
    if beyond.is_empty() {
        return false;
    }
    let mut glyphs = vec![0u16; beyond.len()];
    unsafe {
        let old = SelectObject(dc, font);
        GetGlyphIndicesW(
            dc,
            beyond.as_ptr(),
            beyond.len() as i32,
            glyphs.as_mut_ptr(),
            GGI_MARK_NONEXISTING_GLYPHS,
        );
        SelectObject(dc, old);
    }
    glyphs.contains(&0xFFFF)
}

type FontCache = Vec<(String, i32, u16, HFONT)>;

fn cache_get_or_insert(
    cache: &mut FontCache,
    dc: HDC,
    family: &str,
    px: i32,
    weight: u16,
) -> HFONT {
    if let Some(&(_, _, _, font)) = cache
        .iter()
        .find(|(f, p, w, _)| *p == px && *w == weight && f == family)
    {
        return font;
    }
    bound_font_cache(cache);
    let font = resolve_gdi_font(dc, family, px, weight);
    cache.push((family.to_owned(), px, weight, font));
    font
}

/// The font to measure and to draw `text` with. "Segoe UI Semibold" links its
/// missing characters, such as Japanese, to regular faces, so text which has
/// any is set in Bold, whose links are bold.
fn font_for(
    dc: HDC,
    cache: &mut FontCache,
    family: &str,
    px: i32,
    weight: u16,
    text: &[u16],
) -> HFONT {
    let font = cache_get_or_insert(cache, dc, family, px, weight);
    if i32::from(weight & !ITALIC) == FW_SEMIBOLD as i32
        && !is_private(family)
        && lacks_glyphs(dc, font, text)
    {
        return cache_get_or_insert(cache, dc, family, px, FW_BOLD as u16 | (weight & ITALIC));
    }
    font
}

fn create_gdi_font(family: &str, pixel_height: i32, weight: u16) -> HFONT {
    let mut face: [u16; 32] = [0; 32];
    for (dst, src) in face.iter_mut().take(31).zip(family.encode_utf16()) {
        *dst = src;
    }
    unsafe {
        CreateFontW(
            -pixel_height.max(1),
            0,
            0,
            0,
            i32::from(weight & !ITALIC),
            u32::from(weight & ITALIC != 0),
            0,
            0,
            1, // DEFAULT_CHARSET
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            FF_SWISS as u32,
            face.as_ptr(),
        )
    }
}

fn encode_utf16(text: &str) -> Vec<u16> {
    let mut units = Vec::with_capacity(text.len());
    for unit in text.encode_utf16() {
        units.push(unit);
    }
    units
}

fn create_rounded_rect_path(rect: RectF, radius: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    unsafe {
        if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
            return null_mut();
        }
        let max_r = (rect.width * 0.5).min(rect.height * 0.5).max(0.0);
        let r = radius.clamp(0.0, max_r);
        let d = (r * 2.0).max(0.001);
        let x = rect.x;
        let y = rect.y;
        let w = rect.width;
        let h = rect.height;

        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
    path
}

/// Offscreen 32bpp BGRA DIBSection canvas backed by Win32 GDI + GDI+.
pub struct GdiCanvas {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    pixels: *mut u8,
    graphics: *mut GpGraphics,
    solid_brush: *mut GpSolidFill,
    pen: *mut GpPen,
    /// How images are drawn: mirrored beyond their edges.
    images: *mut GpImageAttributes,
    width: u32,
    height: u32,
    dpi_scale: f32,
    clip_stack: Vec<RectF>,
    font_cache: FontCache,
    /// Letter spacing in thousandths of the size, and tabular digits.
    spacing: (i16, bool),
}

// DIB headers and GDI+ stride are signed, and the DIB byte count must fit
// both a DWORD and a Rust slice. Validate before creating native resources.
fn bitmap_layout(w: u32, h: u32) -> Option<(i32, usize)> {
    if w == 0 || h == 0 || h > i32::MAX as u32 {
        return None;
    }
    let stride = w.checked_mul(4)?;
    let len = stride.checked_mul(h)? as usize;
    if len > isize::MAX as usize {
        return None;
    }
    Some((i32::try_from(stride).ok()?, len))
}

fn bound_font_cache(cache: &mut FontCache) {
    if cache.len() >= 128 {
        for (_, _, _, font) in cache.drain(..) {
            if !font.is_null() {
                unsafe {
                    DeleteObject(font);
                }
            }
        }
    }
}

impl GdiCanvas {
    /// Creates a new offscreen GDI/GDI+ canvas with physical dimensions `(width, height)`.
    pub fn new(width: u32, height: u32, dpi_scale: f32) -> Result<Self, GdiError> {
        ensure_gdiplus()?;
        let width = width.max(1);
        let height = height.max(1);
        let dpi_scale = dpi_scale.max(0.5);

        let mut solid_brush: *mut GpSolidFill = null_mut();
        let mut pen: *mut GpPen = null_mut();
        let mut images: *mut GpImageAttributes = null_mut();
        unsafe {
            let _ = GdipCreateSolidFill(Rgba::BLACK.to_argb(), &mut solid_brush);
            let _ = GdipCreatePen1(Rgba::BLACK.to_argb(), 1.0, UnitPixel, &mut pen);
            // Without it the filter reaches past the image, finds nothing
            // there and fades the edges of one that is scaled.
            if GdipCreateImageAttributes(&mut images) == 0 {
                let _ = GdipSetImageAttributesWrapMode(images, WrapModeTileFlipXY, 0, 0);
            }
        }

        let mut canvas = Self {
            mem_dc: null_mut(),
            bitmap: null_mut(),
            old_bitmap: null_mut(),
            pixels: null_mut(),
            graphics: null_mut(),
            solid_brush,
            pen,
            images,
            width: 0,
            height: 0,
            dpi_scale,
            clip_stack: Vec::new(),
            font_cache: Vec::new(),
            spacing: (0, false),
        };
        canvas.allocate(width, height)?;
        Ok(canvas)
    }

    fn release_surface(&mut self) {
        unsafe {
            if !self.graphics.is_null() {
                GdipDeleteGraphics(self.graphics);
                self.graphics = null_mut();
            }
            if !self.mem_dc.is_null() {
                if !self.old_bitmap.is_null() {
                    SelectObject(self.mem_dc, self.old_bitmap);
                    self.old_bitmap = null_mut();
                }
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                    self.bitmap = null_mut();
                }
                DeleteDC(self.mem_dc);
                self.mem_dc = null_mut();
            }
        }
        self.pixels = null_mut();
        self.width = 0;
        self.height = 0;
    }

    fn allocate(&mut self, width: u32, height: u32) -> Result<(), GdiError> {
        let (_, len) = bitmap_layout(width, height).ok_or(GdiError::AllocationFailed)?;
        let mem_dc = unsafe { CreateCompatibleDC(null_mut()) };
        if mem_dc.is_null() {
            return Err(GdiError::AllocationFailed);
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: len as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };

        let mut bits: *mut c_void = null_mut();
        let bitmap =
            unsafe { CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
        if bitmap.is_null() || bits.is_null() {
            unsafe { DeleteDC(mem_dc) };
            return Err(GdiError::AllocationFailed);
        }

        let old_bitmap = unsafe { SelectObject(mem_dc, bitmap) };
        if old_bitmap.is_null() || old_bitmap as isize == -1 {
            unsafe {
                DeleteObject(bitmap);
                DeleteDC(mem_dc);
            }
            return Err(GdiError::AllocationFailed);
        }

        let mut graphics: *mut GpGraphics = null_mut();
        let status = unsafe { GdipCreateFromHDC(mem_dc, &mut graphics) };
        if status != 0 || graphics.is_null() {
            unsafe {
                SelectObject(mem_dc, old_bitmap);
                DeleteObject(bitmap);
                DeleteDC(mem_dc);
            }
            return Err(GdiError::AllocationFailed);
        }

        unsafe {
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
            GdipSetCompositingMode(graphics, CompositingModeSourceOver);
        }

        // Commit only after the new bitmap and graphics context both exist.
        self.release_surface();
        self.clip_stack.clear();
        self.mem_dc = mem_dc;
        self.bitmap = bitmap;
        self.old_bitmap = old_bitmap;
        self.pixels = bits as *mut u8;
        self.graphics = graphics;
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Resizes the backing DIBSection if dimensions changed. Returns `true` if reallocated.
    pub fn resize(&mut self, width: u32, height: u32, dpi_scale: f32) -> Result<bool, GdiError> {
        let width = width.max(1);
        let height = height.max(1);
        let changed = self.width != width || self.height != height;
        if changed {
            self.allocate(width, height)?;
        }
        self.dpi_scale = dpi_scale.max(0.5);
        Ok(changed)
    }

    #[inline]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[inline]
    pub fn dpi_scale(&self) -> f32 {
        self.dpi_scale
    }

    /// Raw 32bpp BGRA pixel slice (`width * height * 4` bytes).
    pub fn pixels_bgra(&self) -> &[u8] {
        if self.pixels.is_null() {
            return &[];
        }
        let (_, len) = bitmap_layout(self.width, self.height).expect("validated DIB");
        if !self.sync_pixels() {
            return &[];
        }
        // SAFETY: the checked top-down 32bpp DIB has exactly this stride
        // and remains owned by self. Drawing and resize require exclusive access.
        unsafe { std::slice::from_raw_parts(self.pixels, len) }
    }

    #[inline]
    fn to_px_rect(&self, r: RectF) -> RectF {
        let s = self.dpi_scale;
        RectF::new(r.x * s, r.y * s, r.width * s, r.height * s)
    }

    fn apply_current_clip(&mut self) {
        unsafe {
            if let Some(&clip) = self.clip_stack.last() {
                GdipSetClipRect(
                    self.graphics,
                    clip.x,
                    clip.y,
                    clip.width,
                    clip.height,
                    CombineModeReplace,
                );
                let rgn = CreateRectRgn(
                    clip.x.floor() as i32,
                    clip.y.floor() as i32,
                    (clip.x + clip.width).ceil() as i32,
                    (clip.y + clip.height).ceil() as i32,
                );
                SelectClipRgn(self.mem_dc, rgn);
                DeleteObject(rgn);
            } else {
                GdipResetClip(self.graphics);
                SelectClipRgn(self.mem_dc, null_mut());
            }
        }
    }

    pub fn reset_clip(&mut self) {
        self.clip_stack.clear();
        self.apply_current_clip();
    }

    pub fn push_clip(&mut self, rect: RectF) {
        let raw = self.to_px_rect(rect);
        // Snap clip rects to integer physical pixels so GDI+ and GDI32 regions match exactly.
        let x0 = raw.x.floor();
        let y0 = raw.y.floor();
        let x1 = (raw.x + raw.width).ceil();
        let y1 = (raw.y + raw.height).ceil();
        let px = RectF::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0));
        let next = match self.clip_stack.last().copied() {
            Some(prev) => prev.intersect(px),
            None => px,
        };
        self.clip_stack.push(next);
        self.apply_current_clip();
    }

    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
        self.apply_current_clip();
    }

    /// Clears either the entire surface or the active clip region with `color`.
    pub fn clear(&mut self, color: Rgba) {
        unsafe {
            if let Some(&clip) = self.clip_stack.last() {
                // Disable antialiasing & half-pixel offset during SourceCopy clear so
                // boundary pixels are never blended with transparent black (0,0,0,0).
                GdipSetSmoothingMode(self.graphics, SmoothingModeNone);
                GdipSetPixelOffsetMode(self.graphics, PixelOffsetModeNone);
                GdipSetCompositingMode(self.graphics, CompositingModeSourceCopy);
                if !self.solid_brush.is_null() {
                    GdipSetSolidFillColor(self.solid_brush, color.to_argb());
                    GdipFillRectangle(
                        self.graphics,
                        self.solid_brush as *mut GpBrush,
                        clip.x,
                        clip.y,
                        clip.width,
                        clip.height,
                    );
                }
                GdipSetCompositingMode(self.graphics, CompositingModeSourceOver);
                GdipSetPixelOffsetMode(self.graphics, PixelOffsetModeHalf);
                GdipSetSmoothingMode(self.graphics, SmoothingModeAntiAlias);
            } else {
                GdipGraphicsClear(self.graphics, color.to_argb());
            }
        }
    }

    pub fn fill_rect(&mut self, rect: RectF, color: Rgba) {
        if color.a == 0 || rect.width <= 0.0 || rect.height <= 0.0 || self.solid_brush.is_null() {
            return;
        }
        let r = self.to_px_rect(rect);
        unsafe {
            GdipSetSolidFillColor(self.solid_brush, color.to_argb());
            GdipFillRectangle(
                self.graphics,
                self.solid_brush as *mut GpBrush,
                r.x,
                r.y,
                r.width,
                r.height,
            );
        }
    }

    pub fn fill_rounded_rect(&mut self, rect: RectF, radius: f32, color: Rgba) {
        if color.a == 0 || rect.width <= 0.0 || rect.height <= 0.0 || self.solid_brush.is_null() {
            return;
        }
        if radius <= 0.01 {
            self.fill_rect(rect, color);
            return;
        }
        let r = self.to_px_rect(rect);
        let rad = radius * self.dpi_scale;
        unsafe {
            let path = create_rounded_rect_path(r, rad);
            if path.is_null() {
                return;
            }
            GdipSetSolidFillColor(self.solid_brush, color.to_argb());
            GdipFillPath(self.graphics, self.solid_brush as *mut GpBrush, path);
            GdipDeletePath(path);
        }
    }

    pub fn stroke_rect(&mut self, rect: RectF, color: Rgba, width: f32) {
        if color.a == 0
            || width <= 0.0
            || rect.width <= 0.0
            || rect.height <= 0.0
            || self.pen.is_null()
        {
            return;
        }
        let r = self.to_px_rect(rect);
        let w = (width * self.dpi_scale).max(1.0);
        let half = w * 0.5;
        unsafe {
            GdipSetPenColor(self.pen, color.to_argb());
            GdipSetPenWidth(self.pen, w);
            GdipDrawRectangle(
                self.graphics,
                self.pen,
                r.x + half,
                r.y + half,
                (r.width - w).max(0.0),
                (r.height - w).max(0.0),
            );
        }
    }

    pub fn stroke_rounded_rect(&mut self, rect: RectF, radius: f32, color: Rgba, width: f32) {
        if color.a == 0
            || width <= 0.0
            || rect.width <= 0.0
            || rect.height <= 0.0
            || self.pen.is_null()
        {
            return;
        }
        if radius <= 0.01 {
            self.stroke_rect(rect, color, width);
            return;
        }
        let r = self.to_px_rect(rect);
        let w = (width * self.dpi_scale).max(1.0);
        let half = w * 0.5;
        let inset = RectF::new(
            r.x + half,
            r.y + half,
            (r.width - w).max(0.0),
            (r.height - w).max(0.0),
        );
        let rad = (radius * self.dpi_scale - half).max(0.0);
        unsafe {
            let path = create_rounded_rect_path(inset, rad);
            if path.is_null() {
                return;
            }
            GdipSetPenColor(self.pen, color.to_argb());
            GdipSetPenWidth(self.pen, w);
            GdipDrawPath(self.graphics, self.pen, path);
            GdipDeletePath(path);
        }
    }

    pub fn draw_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgba, width: f32) {
        if color.a == 0 || width <= 0.0 || self.pen.is_null() {
            return;
        }
        let s = self.dpi_scale;
        let w = (width * s).max(1.0);
        unsafe {
            GdipSetPenColor(self.pen, color.to_argb());
            GdipSetPenWidth(self.pen, w);
            GdipDrawLine(self.graphics, self.pen, x0 * s, y0 * s, x1 * s, y1 * s);
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Rgba) {
        if color.a == 0 || radius <= 0.0 || self.solid_brush.is_null() {
            return;
        }
        let s = self.dpi_scale;
        let d = radius * 2.0 * s;
        unsafe {
            GdipSetSolidFillColor(self.solid_brush, color.to_argb());
            GdipFillEllipse(
                self.graphics,
                self.solid_brush as *mut GpBrush,
                (cx - radius) * s,
                (cy - radius) * s,
                d,
                d,
            );
        }
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Rgba, width: f32) {
        if color.a == 0 || radius <= 0.0 || width <= 0.0 || self.pen.is_null() {
            return;
        }
        let s = self.dpi_scale;
        let w = (width * s).max(1.0);
        let d = radius * 2.0 * s;
        unsafe {
            GdipSetPenColor(self.pen, color.to_argb());
            GdipSetPenWidth(self.pen, w);
            GdipDrawEllipse(
                self.graphics,
                self.pen,
                (cx - radius) * s,
                (cy - radius) * s,
                d,
                d,
            );
        }
    }

    /// Draws a straight-alpha RGBA8 image into `rect` with GDI+ scaling.
    pub fn draw_image_rgba(&mut self, rect: RectF, img_w: u32, img_h: u32, rgba: &[u8]) {
        if img_w == 0 || img_h == 0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let Some((stride, len)) = bitmap_layout(img_w, img_h) else {
            return;
        };
        if rgba.len() < len {
            return;
        }
        // Convert RGBA -> BGRA for GDI+ PixelFormat32bppARGB (0x26200A).
        let mut bgra = vec![0u8; len];
        for (dst, src) in bgra
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0)
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
        let r = self.to_px_rect(rect);
        const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;
        let mut bmp: *mut GpBitmap = null_mut();
        unsafe {
            if GdipCreateBitmapFromScan0(
                img_w as i32,
                img_h as i32,
                stride,
                PIXEL_FORMAT_32BPP_ARGB,
                bgra.as_mut_ptr(),
                &mut bmp,
            ) == 0
                && !bmp.is_null()
            {
                GdipDrawImageRectRect(
                    self.graphics,
                    bmp as *mut GpImage,
                    r.x,
                    r.y,
                    r.width,
                    r.height,
                    0.0,
                    0.0,
                    img_w as f32,
                    img_h as f32,
                    UnitPixel,
                    self.images,
                    0,
                    null_mut(),
                );
                GdipDisposeImage(bmp as *mut GpImage);
            }
        }
    }

    /// Draws crisp native ClearType text via Win32 `ExtTextOutW` using the default `"Segoe UI"` font.
    pub fn draw_text(&mut self, text: &str, x: f32, y: f32, font_size: f32, color: Rgba) {
        self.draw_text_styled(text, x, y, font_size, "Segoe UI", 400, color);
    }

    /// Sets the letter spacing, in thousandths of the font size, and whether
    /// digits take equal widths, for the text drawn from now on.
    pub fn set_text_spacing(&mut self, letter: i16, tabular: bool) {
        self.spacing = (letter, tabular);
    }

    /// Draws crisp native ClearType text with an explicit font family and weight
    /// (a Win32 `lfWeight`: 400 normal, 600 semibold, 700 bold). A family without
    /// an installed Semibold face draws 600 in Bold. Add [`ITALIC`](crate::ITALIC)
    /// to the weight for italic.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_styled(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        font_size: f32,
        family: &str,
        weight: u16,
        color: Rgba,
    ) {
        if text.is_empty() || color.a == 0 {
            return;
        }
        let px_size = (font_size * self.dpi_scale).round() as i32;
        let wide = encode_utf16(text);
        let font = font_for(
            self.mem_dc,
            &mut self.font_cache,
            family,
            px_size.max(1),
            weight,
            &wide,
        );
        let px_x = (x * self.dpi_scale).round() as i32;
        let px_y = (y * self.dpi_scale).round() as i32;
        // A leaning letter can start a little left of the origin and end past
        // its advance.
        let italic = weight & ITALIC != 0;
        let lead = if italic { px_size / 4 } else { 0 };

        if color.a < 255 {
            // GDI text ignores the alpha channel. Render just the visible
            // text area into a temporary mask, then source-over with GDI+.
            let size = unsafe {
                let old = SelectObject(self.mem_dc, font);
                let size = extent(self.mem_dc, &wide, px_size, self.spacing);
                SelectObject(self.mem_dc, old);
                size
            };
            let left = px_x.saturating_sub(lead).max(0);
            let top = px_y.max(0);
            let right = px_x
                .saturating_add(size.cx)
                .saturating_add(px_size)
                .min(self.width as i32);
            let bottom = px_y
                .saturating_add(size.cy)
                .saturating_add(px_size)
                .min(self.height as i32);
            if right <= left || bottom <= top {
                return;
            }
            let w = (right - left) as u32;
            let h = (bottom - top) as u32;
            let Ok(mut mask) = Self::new(w, h, 1.) else {
                return;
            };
            mask.clear(Rgba::BLACK);
            mask.spacing = self.spacing;
            mask.draw_text_styled(
                text,
                (px_x - left) as f32,
                (px_y - top) as f32,
                px_size as f32,
                family,
                weight,
                Rgba::WHITE,
            );
            let pixels = mask.pixels_bgra();
            let mut rgba = Vec::with_capacity(pixels.len());
            for px in pixels.as_chunks::<4>().0 {
                // Grayscale coverage avoids colored subpixel fringes on alpha.
                let coverage = (px[0] as u32 + px[1] as u32 + px[2] as u32) / 3;
                rgba.extend_from_slice(&[
                    color.r,
                    color.g,
                    color.b,
                    ((coverage * color.a as u32 + 127) / 255) as u8,
                ]);
            }
            let s = self.dpi_scale;
            self.draw_image_rgba(
                RectF::new(left as f32 / s, top as f32 / s, w as f32 / s, h as f32 / s),
                w,
                h,
                &rgba,
            );
            return;
        }
        unsafe {
            GdipFlush(self.graphics, FlushIntentionSync);
            let old_font = SelectObject(self.mem_dc, font);
            SetBkMode(self.mem_dc, TRANSPARENT as i32);
            SetTextColor(self.mem_dc, color.to_colorref());
            let (extra, placed) = placing(self.mem_dc, &wide, px_size, self.spacing);
            // ExtTextOutW places the letters as GetTextExtentPoint32W measures
            // them; DrawTextW would kern, and carets would drift.
            if let Some((lead, advances)) = placed {
                text_out(self.mem_dc, px_x + lead, px_y, &wide, Some(&advances));
            } else {
                SetTextCharacterExtra(self.mem_dc, extra);
                text_out(self.mem_dc, px_x, px_y, &wide, None);
                SetTextCharacterExtra(self.mem_dc, 0);
            }
            SelectObject(self.mem_dc, old_font);
        }
    }

    fn sync_pixels(&self) -> bool {
        unsafe {
            let ok = self.graphics.is_null() || GdipFlush(self.graphics, FlushIntentionSync) == 0;
            GdiFlush() != 0 && ok
        }
    }

    /// Flush both GDI+ and batched GDI drawing to the DIB.
    pub fn flush(&mut self) {
        self.sync_pixels();
    }

    /// Blits the offscreen surface (or just `dirty_px`) to a Win32 `HWND` via `BitBlt`.
    pub fn present_to_hwnd(&mut self, hwnd: isize, dirty_px: Option<(i32, i32, i32, i32)>) -> bool {
        if hwnd == 0 || self.mem_dc.is_null() {
            return false;
        }
        self.flush();
        let hwnd_ptr = hwnd as HWND;
        unsafe {
            let dst_dc = GetDC(hwnd_ptr);
            if dst_dc.is_null() {
                return false;
            }
            let (x, y, w, h) = match dirty_px {
                Some((dx, dy, dw, dh)) => {
                    let x0 = dx.clamp(0, self.width as i32);
                    let y0 = dy.clamp(0, self.height as i32);
                    let x1 = (dx + dw).clamp(x0, self.width as i32);
                    let y1 = (dy + dh).clamp(y0, self.height as i32);
                    (x0, y0, x1 - x0, y1 - y0)
                }
                None => (0, 0, self.width as i32, self.height as i32),
            };
            let ok = if w > 0 && h > 0 {
                BitBlt(dst_dc, x, y, w, h, self.mem_dc, x, y, SRCCOPY) != 0
            } else {
                true
            };
            ReleaseDC(hwnd_ptr, dst_dc);
            ok
        }
    }
}

impl Drop for GdiCanvas {
    fn drop(&mut self) {
        self.release_surface();
        unsafe {
            if !self.solid_brush.is_null() {
                GdipDeleteBrush(self.solid_brush as *mut GpBrush);
                self.solid_brush = null_mut();
            }
            if !self.pen.is_null() {
                GdipDeletePen(self.pen);
                self.pen = null_mut();
            }
            if !self.images.is_null() {
                GdipDisposeImageAttributes(self.images);
                self.images = null_mut();
            }
        }
        for (_, _, _, font) in self.font_cache.drain(..) {
            if !font.is_null() {
                unsafe { DeleteObject(font) };
            }
        }
    }
}

/// Lightweight native Win32 ClearType text measurer (`GetTextExtentPoint32W`).
pub struct GdiTextMeasurer {
    mem_dc: HDC,
    default_family: String,
    font_cache: RefCell<FontCache>,
    dpi_scale: std::cell::Cell<f32>,
    spacing: std::cell::Cell<(i16, bool)>,
}

impl GdiTextMeasurer {
    /// Sets the device scale text will be drawn at (see [`GdiCanvas::new`]). Measuring
    /// then uses the exact hinted font [`GdiCanvas::draw_text_styled`] selects
    /// (`round(font_size * dpi_scale)` px) and divides back to logical units.
    pub fn set_dpi_scale(&self, dpi_scale: f32) {
        self.dpi_scale
            .set(if dpi_scale > 0.0 { dpi_scale } else { 1.0 });
    }

    pub fn dpi_scale(&self) -> f32 {
        self.dpi_scale.get()
    }

    pub fn new() -> Result<Self, GdiError> {
        Self::with_family("Segoe UI")
    }

    pub fn with_family(family: impl Into<String>) -> Result<Self, GdiError> {
        let mem_dc = unsafe { CreateCompatibleDC(null_mut()) };
        if mem_dc.is_null() {
            return Err(GdiError::AllocationFailed);
        }
        Ok(Self {
            mem_dc,
            default_family: family.into(),
            font_cache: RefCell::new(Vec::new()),
            dpi_scale: std::cell::Cell::new(1.0),
            spacing: Default::default(),
        })
    }

    pub fn measure_text(&self, text: &str, font_size: f32) -> SizeF {
        let family = self.default_family.clone();
        self.measure_text_styled(text, font_size, &family, 400)
    }

    /// As [`GdiCanvas::set_text_spacing`], for what is measured from now on.
    pub fn set_text_spacing(&self, letter: i16, tabular: bool) {
        self.spacing.set((letter, tabular));
    }

    /// Measures `text` with an explicit font family and weight (same font
    /// selection as [`GdiCanvas::draw_text_styled`]).
    #[inline(never)]
    pub fn measure_text_styled(
        &self,
        text: &str,
        font_size: f32,
        family: &str,
        weight: u16,
    ) -> SizeF {
        if text.is_empty() {
            return SizeF::new(0.0, font_size * 1.3);
        }
        // Same pixel size as `GdiCanvas::draw_text_styled` (hinted advances differ per
        // pixel size, so measuring at any other size drifts from what is painted).
        let scale = self.dpi_scale.get();
        let px = (font_size * scale).round().max(1.0) as i32;
        let wide = encode_utf16(text);
        let font = font_for(
            self.mem_dc,
            &mut self.font_cache.borrow_mut(),
            family,
            px,
            weight,
            &wide,
        );
        let sz = unsafe {
            let old = SelectObject(self.mem_dc, font);
            let sz = extent(self.mem_dc, &wide, px, self.spacing.get());
            SelectObject(self.mem_dc, old);
            sz
        };
        SizeF::new(sz.cx as f32 / scale, sz.cy as f32 / scale)
    }

    /// The ascent of the font [`measure_text_styled`](Self::measure_text_styled)
    /// selects: from the top of a line to its baseline.
    pub fn baseline(&self, font_size: f32, family: &str, weight: u16) -> Option<f32> {
        let scale = self.dpi_scale.get();
        let px = (font_size * scale).round().max(1.0) as i32;
        let font = {
            let mut cache = self.font_cache.borrow_mut();
            cache_get_or_insert(&mut cache, self.mem_dc, family, px, weight)
        };
        let mut metrics = unsafe { std::mem::zeroed::<TEXTMETRICW>() };
        let found = unsafe {
            let old = SelectObject(self.mem_dc, font);
            let found = GetTextMetricsW(self.mem_dc, &mut metrics);
            SelectObject(self.mem_dc, old);
            found
        };
        (found != 0).then_some(metrics.tmAscent as f32 / scale)
    }
}

impl Drop for GdiTextMeasurer {
    fn drop(&mut self) {
        for (_, _, _, font) in self.font_cache.borrow_mut().drain(..) {
            if !font.is_null() {
                unsafe { DeleteObject(font) };
            }
        }
        if !self.mem_dc.is_null() {
            unsafe { DeleteDC(self.mem_dc) };
            self.mem_dc = null_mut();
        }
    }
}

#[test]
fn checked_bitmap_extents_and_transactional_resize() {
    assert_eq!(bitmap_layout(2, 3), Some((8, 24)));
    for pair in [
        (u32::MAX, 1),
        (1, u32::MAX),
        (1 << 29, 1),
        (65536, 65536),
        (0, 0),
    ] {
        assert!(bitmap_layout(pair.0, pair.1).is_none());
    }
    let mut canvas = GdiCanvas::new(8, 8, 1.).unwrap();
    canvas.clear(Rgba::rgb(12, 34, 56));
    let before = canvas.pixels_bgra().to_vec();
    assert_eq!(&before[..3], &[56, 34, 12]);
    assert!(canvas.resize(u32::MAX, 3, 2.).is_err());
    assert_eq!(canvas.dpi_scale(), 1.);
    assert_eq!(canvas.pixels_bgra(), before);
    assert!(canvas.resize(20, 10, 2.).unwrap());
    assert_eq!(canvas.pixels_bgra().len(), 800);
}

#[test]
fn text_uses_opacity() {
    let mut canvas = GdiCanvas::new(80, 45, 1.).unwrap();
    canvas.clear(Rgba::BLACK);
    canvas.draw_text("H", 4., 4., 26., Rgba::new(255, 255, 255, 100));
    let max = canvas
        .pixels_bgra()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[0])
        .max()
        .unwrap();
    assert!(
        max > 0 && max <= 101,
        "expected dimmer text, blue was {max}"
    );
}
