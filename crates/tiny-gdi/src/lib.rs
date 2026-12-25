//! `tiny-gdi`: lightweight, standalone Win32 GDI + GDI+ 2D drawing canvas.
//!
//! Designed to have zero heavy dependencies (only `windows-sys` on Windows) so
//! applications can render crisp antialiased shapes and native ClearType text
//! to an offscreen DIBSection and blit directly to an `HWND` with minimal RAM
//! and binary size.

use std::fmt;

mod shape;
#[cfg(not(windows))]
mod stub;
#[cfg(windows)]
mod win32;

#[cfg(not(windows))]
pub use stub::{GdiCanvas, GdiTextMeasurer, add_memory_font};
#[cfg(windows)]
pub use win32::{GdiCanvas, GdiTextMeasurer, Win32Hdc, Win32Hwnd, add_memory_font};

pub use shape::{LineCap, LineJoin, Paint, PathSeg, Shape, Stroke};

/// Or this into a font weight for italic. GDI takes the family's italic face,
/// or slants the upright one when there is none.
pub const ITALIC: u16 = 0x8000;

/// Straight-alpha RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const BLACK: Self = Self::new(0, 0, 0, 255);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);

    #[inline]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Packed 32-bit `0xAARRGGBB` value used by GDI+.
    #[inline]
    pub const fn to_argb(self) -> u32 {
        ((self.a as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Packed Win32 `COLORREF` (`0x00BBGGRR`) used by GDI32 text APIs.
    #[inline]
    pub const fn to_colorref(self) -> u32 {
        ((self.b as u32) << 16) | ((self.g as u32) << 8) | (self.r as u32)
    }
}

/// Logical-coordinate rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectF {
    #[inline]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.width).min(other.x + other.width);
        let y1 = (self.y + self.height).min(other.y + other.height);
        Self {
            x: x0,
            y: y0,
            width: (x1 - x0).max(0.0),
            height: (y1 - y0).max(0.0),
        }
    }
}

/// Logical-coordinate 2D size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SizeF {
    pub width: f32,
    pub height: f32,
}

impl SizeF {
    #[inline]
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Errors returned by `tiny-gdi` surface operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GdiError {
    InitFailed,
    AllocationFailed,
    InvalidSurface,
    UnsupportedPlatform,
}

impl fmt::Display for GdiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InitFailed => write!(f, "failed to initialize GDI+"),
            Self::AllocationFailed => write!(f, "failed to allocate GDI offscreen surface"),
            Self::InvalidSurface => write!(f, "invalid GDI surface dimensions"),
            Self::UnsupportedPlatform => write!(f, "tiny-gdi requires Windows"),
        }
    }
}

impl std::error::Error for GdiError {}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn offscreen_canvas_clears_draws_and_clips() {
        let mut canvas = GdiCanvas::new(100, 60, 1.0).expect("GDI canvas init");
        canvas.clear(Rgba::rgb(255, 255, 255));
        canvas.fill_rounded_rect(
            RectF::new(10.0, 10.0, 40.0, 30.0),
            6.0,
            Rgba::rgb(20, 100, 220),
        );
        canvas.draw_text("Hi", 16.0, 16.0, 14.0, Rgba::WHITE);
        canvas.flush();

        let px = canvas.pixels_bgra();
        assert_eq!(px.len(), 100 * 60 * 4);
        let bg_idx = (2 * 100 + 2) * 4;
        assert_eq!(
            (px[bg_idx], px[bg_idx + 1], px[bg_idx + 2]),
            (255, 255, 255)
        );
        let fg_idx = (25 * 100 + 12) * 4;
        assert!(
            px[fg_idx] > 180 && px[fg_idx + 2] < 60,
            "expected blue pixel, got BGRA {:?}",
            &px[fg_idx..fg_idx + 4]
        );
    }

    #[test]
    fn native_text_measurer_measures_proportional_widths() {
        let measurer = GdiTextMeasurer::new().expect("GDI measurer init");
        let narrow = measurer.measure_text("iii", 14.0);
        let wide = measurer.measure_text("WWW", 14.0);
        assert!(
            wide.width > narrow.width,
            "WWW ({}) should be wider than iii ({})",
            wide.width,
            narrow.width
        );
        assert!(wide.height >= 14.0);
    }

    #[test]
    fn clipped_dirty_clear_at_fractional_dpi_leaves_no_dark_edges() {
        let mut canvas = GdiCanvas::new(100, 80, 1.25).expect("GDI canvas init");
        canvas.clear(Rgba::rgb(246, 247, 249));
        // Push a fractional-DPI dirty clip rect and clear with the same light background.
        canvas.push_clip(RectF::new(10.3, 10.3, 40.5, 30.5));
        canvas.clear(Rgba::rgb(246, 247, 249));
        canvas.reset_clip();
        canvas.flush();

        let px = canvas.pixels_bgra();
        for chunk in px.as_chunks::<4>().0 {
            assert!(
                chunk[0] >= 240 && chunk[1] >= 240 && chunk[2] >= 240,
                "unexpected dark edge pixel BGRA={chunk:?}"
            );
        }
    }
}
