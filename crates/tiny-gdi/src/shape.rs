//! What [`GdiCanvas::fill_shape`](crate::GdiCanvas::fill_shape) and
//! [`GdiCanvas::stroke_shape`](crate::GdiCanvas::stroke_shape) draw. Every
//! coordinate and length is in logical units, like the rest of the canvas.

use crate::{RectF, Rgba};

/// One step of a path. A path begins with a [`Move`](Self::Move).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSeg {
    Move(f32, f32),
    Line(f32, f32),
    /// Two control points, then the end.
    Cubic([f32; 6]),
    /// Ends the contour with a line back to its start.
    Close,
}

/// An outline to fill or stroke.
#[derive(Debug, Clone, Copy)]
pub enum Shape<'a> {
    Path {
        segs: &'a [PathSeg],
        /// Even-odd fill rule instead of non-zero.
        even_odd: bool,
    },
    Rect {
        rect: RectF,
        /// Corner radius, `0` for sharp corners.
        radius: f32,
    },
}

/// What a shape is painted with. Gradient stops are `(offset, color)` pairs in
/// ascending order; before the first and after the last the color stays.
#[derive(Debug, Clone, Copy)]
pub enum Paint<'a> {
    Solid(Rgba),
    Linear {
        from: (f32, f32),
        to: (f32, f32),
        stops: &'a [(f32, Rgba)],
    },
    Radial {
        center: (f32, f32),
        radius: f32,
        stops: &'a [(f32, Rgba)],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCap {
    Flat,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineJoin {
    /// Sharp up to a miter limit of 4, beveled beyond it.
    Miter,
    Round,
    Bevel,
}

/// How a shape is stroked. A width below one device pixel is kept as it is.
#[derive(Debug, Clone, Copy)]
pub struct Stroke<'a> {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    /// Lengths of dashes and gaps in turns. Empty for a solid line.
    pub dashes: &'a [f32],
}
