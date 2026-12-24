//! One line of views placed so that the middles of their controls agree, for
//! `align_controls` on a row or a wrapping panel. Labels above a control and
//! messages below it take room without moving the neighbours.

use sagui_core::style::Alignment;

#[derive(Clone, Copy, Default)]
pub(crate) struct ControlLine {
    above: f64,
    below: f64,
    tallest: f64,
    /// The tallest view that places itself.
    free: f64,
}

impl ControlLine {
    /// Takes in a view of `height` whose control is `control`, top and height.
    /// One with a `v_align` of its own only needs room.
    pub(crate) fn add(&mut self, own: Alignment, height: f64, (top, tall): (f64, f64)) {
        if own != Alignment::Stretch {
            self.free = self.free.max(height);
            return;
        }
        let middle = top + tall * 0.5;
        self.above = self.above.max(middle);
        self.below = self.below.max(height - middle);
        self.tallest = self.tallest.max(tall);
    }

    pub(crate) fn height(&self) -> f64 {
        (self.above + self.below).max(self.free)
    }

    /// How far down the line such a view goes.
    pub(crate) fn offset(&self, own: Alignment, height: f64, (top, tall): (f64, f64)) -> f64 {
        match own {
            Alignment::Stretch => self.above - top - tall * 0.5,
            Alignment::Start => 0.0,
            Alignment::Center => (self.height() - height) * 0.5,
            Alignment::End => self.height() - height,
        }
    }

    /// The line as a control, for one that is itself placed by its control.
    pub(crate) fn control_box(&self) -> (f64, f64) {
        if self.tallest > 0.0 {
            (self.above - self.tallest * 0.5, self.tallest)
        } else {
            (0.0, self.height())
        }
    }
}
