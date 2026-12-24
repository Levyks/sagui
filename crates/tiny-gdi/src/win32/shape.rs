//! Paths and gradient paint with GDI+.

use super::*;
use crate::{LineCap, LineJoin, Paint, PathSeg, Shape, Stroke};
use windows_sys::Win32::Graphics::GdiPlus::{
    DashCapFlat, DashCapRound, FillModeWinding, GdipAddPathBezier, GdipAddPathEllipse,
    GdipAddPathLine, GdipAddPathRectangle, GdipCreateLineBrush, GdipCreatePathGradientFromPath,
    GdipCreatePen2, GdipGetPathWorldBounds, GdipSetLinePresetBlend, GdipSetPathFillMode,
    GdipSetPathGradientCenterPoint, GdipSetPathGradientPresetBlend, GdipSetPenDashArray,
    GdipSetPenLineCap197819, GdipSetPenLineJoin, GdipSetPenMiterLimit, GdipStartPathFigure,
    GdipWidenPath, GpLineGradient, GpPathGradient, LineCapFlat, LineCapRound, LineCapSquare,
    LineJoinBevel, LineJoinMiterClipped, LineJoinRound, PointF, RectF as Bounds,
    SmoothingModeAntiAlias8x8, WrapModeTileFlipXY,
};

impl GdiCanvas {
    pub fn fill_shape(&mut self, shape: &Shape<'_>, paint: &Paint<'_>) {
        let path = self.shape_path(shape);
        if path.is_null() {
            return;
        }
        let brush = self.paint_brush(path, 0.0, paint);
        if !brush.is_null() {
            unsafe {
                GdipSetSmoothingMode(self.graphics, SmoothingModeAntiAlias8x8);
                GdipFillPath(self.graphics, brush, path);
                GdipSetSmoothingMode(self.graphics, SmoothingModeAntiAlias);
                GdipDeleteBrush(brush);
            }
        }
        unsafe { GdipDeletePath(path) };
    }

    pub fn stroke_shape(&mut self, shape: &Shape<'_>, paint: &Paint<'_>, stroke: &Stroke<'_>) {
        let width = stroke.width * self.dpi_scale;
        if width <= 0.0 || !width.is_finite() {
            return;
        }
        let path = self.shape_path(shape);
        if path.is_null() {
            return;
        }
        // A miter reaches at most four half widths beyond the outline.
        let brush = self.paint_brush(path, width * 2.0, paint);
        if !brush.is_null() {
            let (cap, dash_cap) = match stroke.cap {
                LineCap::Flat => (LineCapFlat, DashCapFlat),
                LineCap::Round => (LineCapRound, DashCapRound),
                LineCap::Square => (LineCapSquare, DashCapFlat),
            };
            let join = match stroke.join {
                LineJoin::Miter => LineJoinMiterClipped,
                LineJoin::Round => LineJoinRound,
                LineJoin::Bevel => LineJoinBevel,
            };
            // GDI+ counts dashes in pen widths, and an odd pattern twice over
            // has the meaning of swapping dashes and gaps on every repeat.
            let repeat = 1 + stroke.dashes.len() % 2;
            let dashes: Vec<f32> = (0..repeat)
                .flat_map(|_| stroke.dashes)
                .map(|d| (d * self.dpi_scale).max(0.15) / width)
                .collect();
            let mut pen: *mut GpPen = null_mut();
            unsafe {
                if GdipCreatePen2(brush, width, UnitPixel, &mut pen) == 0 {
                    GdipSetPenLineCap197819(pen, cap, cap, dash_cap);
                    GdipSetPenLineJoin(pen, join);
                    GdipSetPenMiterLimit(pen, 4.0);
                    if !dashes.is_empty() {
                        GdipSetPenDashArray(pen, dashes.as_ptr(), dashes.len() as i32);
                    }
                    // Drawing with the pen rounds thin widths down to one
                    // pixel. The outline of the stroke, filled, keeps them.
                    if GdipWidenPath(path, pen, null_mut(), 0.1) == 0 {
                        GdipSetPathFillMode(path, FillModeWinding);
                        GdipSetSmoothingMode(self.graphics, SmoothingModeAntiAlias8x8);
                        GdipFillPath(self.graphics, brush, path);
                        GdipSetSmoothingMode(self.graphics, SmoothingModeAntiAlias);
                    }
                    GdipDeletePen(pen);
                }
                GdipDeleteBrush(brush);
            }
        }
        unsafe { GdipDeletePath(path) };
    }

    /// The outline in device pixels, to be deleted by the caller.
    fn shape_path(&self, shape: &Shape<'_>) -> *mut GpPath {
        let s = self.dpi_scale;
        match *shape {
            Shape::Rect { rect, radius } => {
                let r = self.to_px_rect(rect);
                if radius > 0.01 {
                    return create_rounded_rect_path(r, radius * s);
                }
                let mut path: *mut GpPath = null_mut();
                unsafe {
                    if GdipCreatePath(FillModeAlternate, &mut path) == 0 {
                        GdipAddPathRectangle(path, r.x, r.y, r.width, r.height);
                    }
                }
                path
            }
            Shape::Path { segs, even_odd } => {
                let mode = if even_odd {
                    FillModeAlternate
                } else {
                    FillModeWinding
                };
                let mut path: *mut GpPath = null_mut();
                if unsafe { GdipCreatePath(mode, &mut path) } != 0 {
                    return null_mut();
                }
                let (mut from, mut start) = ((0.0, 0.0), (0.0, 0.0));
                for &seg in segs {
                    unsafe {
                        match seg {
                            PathSeg::Move(x, y) => {
                                GdipStartPathFigure(path);
                                from = (x * s, y * s);
                                start = from;
                            }
                            PathSeg::Line(x, y) => {
                                let to = (x * s, y * s);
                                GdipAddPathLine(path, from.0, from.1, to.0, to.1);
                                from = to;
                            }
                            PathSeg::Cubic(p) => {
                                let [a, b, c, d, x, y] = p.map(|v| v * s);
                                GdipAddPathBezier(path, from.0, from.1, a, b, c, d, x, y);
                                from = (x, y);
                            }
                            PathSeg::Close => {
                                GdipClosePathFigure(path);
                                from = start;
                            }
                        }
                    }
                }
                path
            }
        }
    }

    /// A brush for `path`, to be deleted by the caller, or null when there is
    /// nothing to paint. `reach` is how far a stroke goes beyond the path.
    fn paint_brush(&self, path: *mut GpPath, reach: f32, paint: &Paint<'_>) -> *mut GpBrush {
        let s = self.dpi_scale;
        let solid = |color: Rgba| {
            let mut brush: *mut GpSolidFill = null_mut();
            if color.a != 0 {
                unsafe { GdipCreateSolidFill(color.to_argb(), &mut brush) };
            }
            brush.cast::<GpBrush>()
        };
        let stops = match *paint {
            Paint::Solid(color) => return solid(color),
            Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => stops,
        };
        let (Some(&(_, first)), Some(&(_, last))) = (stops.first(), stops.last()) else {
            return null_mut();
        };
        let mut bounds = Bounds {
            X: 0.0,
            Y: 0.0,
            Width: 0.0,
            Height: 0.0,
        };
        unsafe { GdipGetPathWorldBounds(path, &mut bounds, null_mut(), null_mut()) };
        let (x0, y0) = (bounds.X - reach, bounds.Y - reach);
        let (x1, y1) = (
            x0 + bounds.Width + 2.0 * reach,
            y0 + bounds.Height + 2.0 * reach,
        );
        let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
        let mut colors = Vec::with_capacity(stops.len() + 2);
        let mut positions = Vec::with_capacity(stops.len() + 2);
        let mut blend = |position: f32, color: Rgba| {
            positions.push(position);
            colors.push(color.to_argb());
        };
        match *paint {
            Paint::Solid(_) => null_mut(),
            Paint::Linear { from, to, .. } => {
                let (d, from) = (
                    ((to.0 - from.0) * s, (to.1 - from.1) * s),
                    (from.0 * s, from.1 * s),
                );
                let length = d.0 * d.0 + d.1 * d.1;
                if length <= f32::EPSILON {
                    return solid(first);
                }
                // A line brush repeats beyond its two points, so they are moved
                // out past the shape and the stops squeezed in between.
                let (mut lo, mut hi) = (0.0f32, 1.0f32);
                for c in corners {
                    let t = ((c.0 - from.0) * d.0 + (c.1 - from.1) * d.1) / length;
                    lo = lo.min(t);
                    hi = hi.max(t);
                }
                let margin = 1.0 / length.sqrt();
                let (lo, hi) = (lo - margin, hi + margin);
                blend(0.0, first);
                for &(offset, color) in stops {
                    blend((offset.clamp(0.0, 1.0) - lo) / (hi - lo), color);
                }
                blend(1.0, last);
                let at = |t: f32| PointF {
                    X: from.0 + d.0 * t,
                    Y: from.1 + d.1 * t,
                };
                let mut brush: *mut GpLineGradient = null_mut();
                unsafe {
                    if GdipCreateLineBrush(
                        &at(lo),
                        &at(hi),
                        first.to_argb(),
                        last.to_argb(),
                        WrapModeTileFlipXY,
                        &mut brush,
                    ) == 0
                    {
                        GdipSetLinePresetBlend(
                            brush,
                            colors.as_ptr(),
                            positions.as_ptr(),
                            colors.len() as i32,
                        );
                    }
                }
                brush.cast()
            }
            Paint::Radial { center, radius, .. } => {
                let (cx, cy) = (center.0 * s, center.1 * s);
                let radius = (radius * s).max(0.01);
                // A path gradient paints nothing outside its path, so the circle
                // is grown to hold the shape, and the stops shrunk to match.
                let outer = corners
                    .iter()
                    .fold(radius, |r, c| r.max((c.0 - cx).hypot(c.1 - cy)))
                    + 1.0;
                // Its positions run from the circle inwards to the center.
                blend(0.0, last);
                for &(offset, color) in stops.iter().rev() {
                    blend(1.0 - offset.clamp(0.0, 1.0) * radius / outer, color);
                }
                blend(1.0, first);
                let mut circle: *mut GpPath = null_mut();
                let mut brush: *mut GpPathGradient = null_mut();
                unsafe {
                    if GdipCreatePath(FillModeAlternate, &mut circle) == 0 {
                        let side = outer * 2.0;
                        GdipAddPathEllipse(circle, cx - outer, cy - outer, side, side);
                        if GdipCreatePathGradientFromPath(circle, &mut brush) == 0 {
                            // Left alone it is the middle of the flattened
                            // points, which is off by a pixel.
                            GdipSetPathGradientCenterPoint(brush, &PointF { X: cx, Y: cy });
                            GdipSetPathGradientPresetBlend(
                                brush,
                                colors.as_ptr(),
                                positions.as_ptr(),
                                colors.len() as i32,
                            );
                        }
                        GdipDeletePath(circle);
                    }
                }
                brush.cast()
            }
        }
    }
}
