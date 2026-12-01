use crate::geometry::{BoxConstraints, Rect, Size};

/// Context passed during the `measure` and `arrange` layout passes.
#[derive(Debug, Default)]
pub struct LayoutCx {
    dpi_scale: f64,
}

impl LayoutCx {
    pub fn new(dpi_scale: f64) -> Self {
        Self { dpi_scale }
    }

    #[inline]
    pub fn dpi_scale(&self) -> f64 {
        self.dpi_scale
    }
}

/// Two-pass WPF/MewUI-style layout contract.
pub trait Layout {
    /// Returns the desired size given `constraints`.
    fn measure(&mut self, cx: &mut LayoutCx, constraints: BoxConstraints) -> Size;

    /// Positions this element and its children inside `bounds`.
    fn arrange(&mut self, cx: &mut LayoutCx, bounds: Rect);
}
