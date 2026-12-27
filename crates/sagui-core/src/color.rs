//! Color, gradient brushes, and stroke styling primitives (equivalent to MewUI's `Color`,
//! `Brush`, `LinearGradientBrush`, `RadialGradientBrush`, and `StrokeStyle`).

use crate::geometry::Point;

/// Straight-alpha sRGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn from_hex(rgb: u32) -> Self {
        Self::rgb(
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
        )
    }

    #[inline]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }
}

/// A color stop along a linear or radial gradient (`offset` in `0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}

impl GradientStop {
    pub const fn new(offset: f32, color: Color) -> Self {
        Self { offset, color }
    }
}

/// Linear gradient paint from `start` to `end`.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearGradient {
    pub start: Point,
    pub end: Point,
    pub stops: Vec<GradientStop>,
}

/// Radial gradient paint centered at `center` with `radius`.
#[derive(Debug, Clone, PartialEq)]
pub struct RadialGradient {
    pub center: Point,
    pub radius: f64,
    pub stops: Vec<GradientStop>,
}

/// Stroke line cap style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StrokeLineCap {
    #[default]
    Flat,
    Round,
    Square,
}

/// Stroke line join style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StrokeLineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// Complete stroke configuration including width, cap, join, and optional dash pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeStyle {
    pub width: f64,
    pub cap: StrokeLineCap,
    pub join: StrokeLineJoin,
    pub dash_pattern: Vec<f64>,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            width: 1.0,
            cap: StrokeLineCap::Flat,
            join: StrokeLineJoin::Miter,
            dash_pattern: Vec::new(),
        }
    }
}

impl StrokeStyle {
    pub fn solid(width: f64) -> Self {
        Self {
            width,
            ..Default::default()
        }
    }

    pub fn dashed(width: f64, dashes: impl Into<Vec<f64>>) -> Self {
        Self {
            width,
            dash_pattern: dashes.into(),
            ..Default::default()
        }
    }
}

/// Fill or stroke paint source (solid color, linear gradient, or radial gradient).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Brush {
    Solid(Color),
    LinearGradient(LinearGradient),
    RadialGradient(RadialGradient),
}

impl Brush {
    /// Returns a representative solid color (exact for `Solid`, first stop for gradients).
    pub fn primary_color(&self) -> Color {
        match self {
            Self::Solid(c) => *c,
            Self::LinearGradient(g) => g
                .stops
                .first()
                .map(|s| s.color)
                .unwrap_or(Color::TRANSPARENT),
            Self::RadialGradient(g) => g
                .stops
                .first()
                .map(|s| s.color)
                .unwrap_or(Color::TRANSPARENT),
        }
    }

    pub fn linear(start: Point, end: Point, stops: Vec<GradientStop>) -> Self {
        Self::LinearGradient(LinearGradient { start, end, stops })
    }

    pub fn radial(center: Point, radius: f64, stops: Vec<GradientStop>) -> Self {
        Self::RadialGradient(RadialGradient {
            center,
            radius,
            stops,
        })
    }
}

impl From<LinearGradient> for Brush {
    fn from(gradient: LinearGradient) -> Self {
        Self::LinearGradient(gradient)
    }
}

impl From<RadialGradient> for Brush {
    fn from(gradient: RadialGradient) -> Self {
        Self::RadialGradient(gradient)
    }
}

impl From<Color> for Brush {
    #[inline]
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gradient_is_a_brush() {
        let stops = vec![GradientStop {
            offset: 0.0,
            color: Color::BLACK,
        }];
        let linear = LinearGradient {
            start: Point::ORIGIN,
            end: Point::new(1.0, 0.0),
            stops: stops.clone(),
        };
        let radial = RadialGradient {
            center: Point::ORIGIN,
            radius: 1.0,
            stops,
        };
        assert_eq!(Brush::from(linear.clone()), Brush::LinearGradient(linear));
        assert_eq!(Brush::from(radial.clone()), Brush::RadialGradient(radial));
    }
}
