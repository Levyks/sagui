//! Column and row geometry. Nothing here knows about items.

/// A column that wants a width.
pub(crate) struct Wish {
    pub column: usize,
    pub zone: Zone,
    /// A share of the free space, or an exact width.
    pub flex: Option<f64>,
    pub width: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Zone {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placed {
    pub column: usize,
    pub zone: Zone,
    /// From the start of its zone.
    pub x: f64,
    pub width: f64,
}

/// The placed columns in screen order, and the width of each zone.
#[derive(Default)]
pub(crate) struct Columns {
    pub placed: Vec<Placed>,
    pub left: f64,
    pub center: f64,
    pub right: f64,
    pub viewport: f64,
}

impl Columns {
    /// Shares `viewport` between the columns. Flexible columns split what the
    /// exact ones leave, within their limits. `spare` is the least the middle
    /// keeps: pins are ignored when they would leave less.
    pub fn solve(wishes: &[Wish], viewport: f64, spare: f64) -> Self {
        let clamp = |wish: &Wish, width: f64| width.min(wish.max).max(wish.min);
        let mut widths: Vec<Option<f64>> = wishes
            .iter()
            .map(|w| w.flex.is_none().then(|| clamp(w, w.width)))
            .collect();
        // Settle the flexible columns that hit a limit, then share again.
        loop {
            let used: f64 = widths.iter().flatten().sum();
            let weight: f64 = wishes
                .iter()
                .zip(&widths)
                .filter(|(_, w)| w.is_none())
                .filter_map(|(wish, _)| wish.flex)
                .sum();
            let unit = if weight > 0. {
                (viewport - used).max(0.) / weight
            } else {
                0.
            };
            let mut settled = false;
            for (wish, slot) in wishes.iter().zip(&mut widths) {
                if slot.is_none() {
                    let share = unit * wish.flex.unwrap_or(0.);
                    let limited = clamp(wish, share);
                    if limited != share {
                        *slot = Some(limited);
                        settled = true;
                    }
                }
            }
            if !settled {
                for (wish, slot) in wishes.iter().zip(&mut widths) {
                    slot.get_or_insert(unit * wish.flex.unwrap_or(0.));
                }
                break;
            }
        }
        let pinned: f64 = wishes
            .iter()
            .zip(&widths)
            .filter(|(w, _)| w.zone != Zone::Center)
            .filter_map(|(_, w)| *w)
            .sum();
        let pins = pinned <= viewport - spare;
        let mut columns = Self {
            viewport,
            ..Self::default()
        };
        for zone in [Zone::Left, Zone::Center, Zone::Right] {
            let mut x = 0.;
            for (wish, width) in wishes.iter().zip(&widths) {
                let effective = if pins { wish.zone } else { Zone::Center };
                if effective == zone {
                    let width = width.unwrap_or(0.);
                    columns.placed.push(Placed {
                        column: wish.column,
                        zone,
                        x,
                        width,
                    });
                    x += width;
                }
            }
            match zone {
                Zone::Left => columns.left = x,
                Zone::Center => columns.center = x,
                Zone::Right => columns.right = x,
            }
        }
        columns
    }

    /// The part of the viewport the middle columns scroll in.
    pub fn middle(&self) -> f64 {
        (self.viewport - self.left - self.right).max(0.)
    }

    pub fn max_scroll(&self) -> f64 {
        (self.center - self.middle()).max(0.)
    }

    /// The left and right edge of a column, in the viewport.
    pub fn span(&self, placed: &Placed, scroll: f64) -> (f64, f64) {
        let start = match placed.zone {
            Zone::Left => 0.,
            Zone::Center => self.left - scroll,
            // Right pins sit at the edge, or after the last column when the
            // columns do not reach it.
            Zone::Right => (self.viewport - self.right).min(self.left + self.center),
        };
        (start + placed.x, start + placed.x + placed.width)
    }

    /// The span a zone is clipped to.
    pub fn zone_span(&self, zone: Zone) -> (f64, f64) {
        match zone {
            Zone::Left => (0., self.left),
            Zone::Center => (self.left, (self.viewport - self.right).max(self.left)),
            Zone::Right => (self.viewport - self.right, self.viewport),
        }
    }

    pub fn find(&self, column: usize) -> Option<&Placed> {
        self.placed.iter().find(|p| p.column == column)
    }

    /// The column drawn at `x` of the viewport.
    pub fn at(&self, x: f64, scroll: f64) -> Option<&Placed> {
        self.placed.iter().find(|placed| {
            let (x0, x1) = self.span(placed, scroll);
            let (z0, z1) = self.zone_span(placed.zone);
            x >= x0.max(z0) && x < x1.min(z1)
        })
    }

    /// How far to scroll so that a middle column shows.
    pub fn reveal(&self, column: usize, scroll: f64) -> f64 {
        match self.find(column) {
            Some(p) if p.zone == Zone::Center => scroll
                .max(p.x + p.width - self.middle())
                .min(p.x)
                .clamp(0., self.max_scroll()),
            _ => scroll,
        }
    }
}

/// Where each line of the body is. Uniform lines cost nothing however many
/// there are: only lines that are taller than the rest are listed.
#[derive(Default)]
pub(crate) struct Lines {
    count: usize,
    base: f64,
    /// Top of every line and the end, when each has its own height.
    dense: Option<Vec<f64>>,
    /// Line, and the added height of it and all listed before it.
    extra: Vec<(usize, f64)>,
}

impl Lines {
    pub fn uniform(count: usize, base: f64) -> Self {
        Self {
            count,
            base,
            dense: None,
            extra: Vec::new(),
        }
    }

    pub fn each(heights: impl Iterator<Item = f64>) -> Self {
        let mut top = 0.;
        let mut dense = vec![0.];
        for height in heights {
            top += height;
            dense.push(top);
        }
        Self {
            count: dense.len() - 1,
            base: 0.,
            dense: Some(dense),
            extra: Vec::new(),
        }
    }

    /// Adds height to some lines.
    pub fn grow(&mut self, mut extra: Vec<(usize, f64)>) {
        extra.retain(|&(line, add)| line < self.count && add != 0.);
        sagui_core::sort_slice_by(&mut extra, &mut |a, b| a.0.cmp(&b.0));
        let mut sum = 0.;
        for entry in &mut extra {
            sum += entry.1;
            entry.1 = sum;
        }
        self.extra = extra;
    }

    pub fn top(&self, line: usize) -> f64 {
        let line = line.min(self.count);
        let plain = match &self.dense {
            Some(dense) => dense[line],
            None => line as f64 * self.base,
        };
        let before = self.extra.partition_point(|&(l, _)| l < line);
        plain + before.checked_sub(1).map_or(0., |i| self.extra[i].1)
    }

    pub fn height(&self, line: usize) -> f64 {
        self.top(line + 1) - self.top(line)
    }

    pub fn total(&self) -> f64 {
        self.top(self.count)
    }

    /// The line covering `y`, or the last one past the end.
    pub fn at(&self, y: f64) -> usize {
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let middle = (low + high) / 2;
            if self.top(middle + 1) <= y {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low.min(self.count.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(column: usize, zone: Zone, flex: Option<f64>, width: f64) -> Wish {
        Wish {
            column,
            zone,
            flex,
            width,
            min: 50.,
            max: 1000.,
        }
    }

    #[test]
    fn flexible_columns_share_what_is_left_and_overflow_scrolls() {
        let wishes = [
            wish(0, Zone::Left, None, 50.),
            wish(1, Zone::Center, Some(3.), 0.),
            wish(2, Zone::Center, Some(1.), 0.),
        ];
        let columns = Columns::solve(&wishes, 450., 80.);
        assert_eq!(columns.find(1).unwrap().width, 300.);
        assert_eq!(columns.find(2).unwrap().width, 100.);
        assert_eq!(columns.max_scroll(), 0.);
        // Below the minimum they stop shrinking and the middle scrolls.
        let narrow = Columns::solve(&wishes, 130., 80.);
        assert_eq!(narrow.center, 100.);
        assert_eq!(narrow.max_scroll(), 20.);
        // A minimum that is reached leaves the rest to the others.
        let squeezed = Columns::solve(&wishes, 210., 80.);
        assert_eq!(squeezed.find(2).unwrap().width, 50.);
        assert_eq!(squeezed.find(1).unwrap().width, 110.);
    }

    #[test]
    fn pins_are_dropped_when_they_leave_no_room() {
        let wishes = [
            wish(0, Zone::Left, None, 100.),
            wish(1, Zone::Center, None, 100.),
            wish(2, Zone::Right, None, 100.),
        ];
        let columns = Columns::solve(&wishes, 250., 80.);
        assert!(columns.placed.iter().all(|p| p.zone == Zone::Center));
        assert_eq!(columns.max_scroll(), 50.);
    }

    #[test]
    fn lines_with_extra_height_keep_their_places() {
        let mut lines = Lines::uniform(100_000, 10.);
        assert_eq!(lines.at(55.), 5);
        lines.grow(vec![(7, 20.), (2, 5.)]);
        assert_eq!(lines.top(2), 20.);
        assert_eq!(lines.height(2), 15.);
        assert_eq!(lines.top(8), 105.);
        assert_eq!(lines.at(104.), 7);
        assert_eq!(lines.total(), 1_000_025.);
        let dense = Lines::each([10., 30., 20.].into_iter());
        assert_eq!((dense.top(2), dense.total(), dense.at(39.)), (40., 60., 1));
        assert_eq!(dense.at(500.), 2);
        assert_eq!(Lines::uniform(0, 10.).at(3.), 0);
    }
}
