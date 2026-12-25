pub use kurbo::{Affine, BezPath, Insets, Point, Rect, RoundedRect, RoundedRectRadii, Size, Vec2};

/// Two-pass layout constraints passed into `measure`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxConstraints {
    pub min: Size,
    pub max: Size,
}

impl BoxConstraints {
    pub const UNBOUNDED: Self = Self {
        min: Size::ZERO,
        max: Size::new(f64::INFINITY, f64::INFINITY),
    };

    #[inline]
    pub const fn new(min: Size, max: Size) -> Self {
        Self { min, max }
    }

    #[inline]
    pub const fn tight(size: Size) -> Self {
        Self {
            min: size,
            max: size,
        }
    }

    #[inline]
    pub const fn loose(max: Size) -> Self {
        Self {
            min: Size::ZERO,
            max,
        }
    }

    #[inline]
    pub fn constrain(&self, size: Size) -> Size {
        // Not `clamp`, which panics on a bound that is not a number, and a theme or
        // a style closure can compute one.
        Size::new(
            size.width.max(self.min.width).min(self.max.width),
            size.height.max(self.min.height).min(self.max.height),
        )
    }
}
