//! One line of views placed so that the middles of their controls agree, for
//! `align_controls` on a row or a wrapping panel. Labels above a control and
//! messages below it take room without moving the neighbours.

#[derive(Clone, Copy, Default)]
pub(crate) struct ControlLine {
    above: f64,
    below: f64,
    tallest: f64,
}

impl ControlLine {
    /// Takes in a view of `height` whose control is `control`, top and height.
    pub(crate) fn add(&mut self, height: f64, (top, tall): (f64, f64)) {
        let middle = top + tall * 0.5;
        self.above = self.above.max(middle);
        self.below = self.below.max(height - middle);
        self.tallest = self.tallest.max(tall);
    }

    pub(crate) fn height(&self) -> f64 {
        self.above + self.below
    }

    /// How far down the line a view with this control goes.
    pub(crate) fn offset(&self, (top, tall): (f64, f64)) -> f64 {
        self.above - top - tall * 0.5
    }

    /// The line as a control, for one that is itself placed by its control.
    pub(crate) fn control_box(&self) -> (f64, f64) {
        (self.above - self.tallest * 0.5, self.tallest)
    }
}
