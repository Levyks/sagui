//! A branch sliding open or closed. The rows are laid out as they end up; this
//! only says where to draw them on their way.

use sagui_core::animation::{RevealFrame, RowReveal};

/// The layout as it was when the user toggled a branch, until the rows that
/// follow from it appear.
pub(super) struct Toggle {
    pub branch: usize,
    pub open: bool,
    /// Rows on screen before.
    pub rows: usize,
    /// The first row below the branch and all it holds.
    pub after: Option<usize>,
    /// The rows in view that closing takes away.
    pub leaving: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Motion {
    pub reveal: RowReveal,
    pub toggle: Option<Toggle>,
    /// Rows that have left the layout and are still drawn, in order.
    pub ghosts: Vec<usize>,
    /// The height that moves, when fully shown.
    pub travel: f64,
    /// Changes with every movement, for what caches the rows it covers.
    pub run: u64,
}

impl Motion {
    pub fn stop(&mut self) {
        self.toggle = None;
        self.ghosts.clear();
        self.reveal.stop();
    }

    /// The `count` rows from `first` appeared, or are leaving with `ghosts`.
    pub fn start(&mut self, first: usize, count: usize, height: f64, view: f64, open: bool) {
        self.travel = height.min(view);
        self.run += 1;
        if open {
            self.ghosts.clear();
            self.reveal.open(first, count, height, view);
        } else {
            self.reveal.close(first, height, view);
        }
    }

    /// Follows the items to their new places. Gone ones are dropped.
    pub fn moved(&mut self, to: impl Fn(usize) -> Option<usize>) {
        self.ghosts = self.ghosts.iter().filter_map(|&i| to(i)).collect();
        self.toggle = self.toggle.take().and_then(|mut t| {
            t.branch = to(t.branch)?;
            if let Some(after) = t.after {
                t.after = Some(to(after)?);
            }
            t.leaving = t.leaving.iter().filter_map(|&i| to(i)).collect();
            Some(t)
        });
    }

    /// The frame last painted, if rows are moving.
    pub fn painted(&self) -> Option<RevealFrame> {
        self.reveal.painted()
    }
}
