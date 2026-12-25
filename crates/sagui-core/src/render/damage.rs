use crate::geometry::{Point, Rect};

const MOST: usize = 4;

/// The places of a frame that changed: at most four rectangles in DIPs, held in
/// place. Changes far apart stay apart, so that what is between them is not
/// drawn again.
///
/// ```ignore
/// let mut damage = Damage::from(Rect::new(0.0, 0.0, 16.0, 16.0));
/// damage.add(Rect::new(900.0, 600.0, 916.0, 616.0));
/// assert_eq!(damage.rects().len(), 2);
/// ```
#[derive(Clone, Copy, Default)]
pub struct Damage {
    rects: [Rect; MOST],
    len: usize,
}

impl Damage {
    /// The rectangles. No two of them overlap.
    pub fn rects(&self) -> &[Rect] {
        &self.rects[..self.len]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether one of the rectangles holds the point.
    pub fn contains(&self, point: Point) -> bool {
        self.rects().iter().any(|rect| rect.contains(point))
    }

    /// The one rectangle around everything, for a target that redraws no less.
    pub fn bounds(&self) -> Rect {
        let rects = self.rects().iter().copied();
        rects.reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO)
    }

    /// Adds a changed rectangle. It is united with one that it overlaps or
    /// whose union with it is not much larger than both, and, when there would
    /// be more than four, the two that waste the least are united.
    #[inline(never)]
    pub fn add(&mut self, rect: Rect) {
        if rect.width() <= 0. || rect.height() <= 0. {
            return;
        }
        let waste = |a: Rect, b: Rect| a.union(b).area() - a.area() - b.area();
        let mut new = rect;
        loop {
            let near = self.rects().iter().position(|&old| {
                let overlap =
                    new.x0 < old.x1 && new.x1 > old.x0 && new.y0 < old.y1 && new.y1 > old.y0;
                overlap || waste(old, new) <= (old.area() + new.area()) * 0.25
            });
            if let Some(i) = near {
                new = new.union(self.remove(i));
                continue;
            }
            if self.len < MOST {
                self.rects[self.len] = new;
                self.len += 1;
                return;
            }
            // The cheapest pair of the five; `MOST` stands for the new one.
            let at = |i: usize| if i == MOST { new } else { self.rects[i] };
            let (mut best, mut pair) = (f64::INFINITY, (0, MOST));
            for i in 0..MOST {
                for j in i + 1..=MOST {
                    let cost = waste(at(i), at(j));
                    if cost < best {
                        (best, pair) = (cost, (i, j));
                    }
                }
            }
            let (i, j) = pair;
            if j == MOST {
                new = new.union(self.remove(i));
            } else {
                // The higher first, so that the lower one stays where it is.
                let merged = self.remove(j).union(self.remove(i));
                self.rects[self.len] = new;
                self.len += 1;
                new = merged;
            }
        }
    }

    fn remove(&mut self, i: usize) -> Rect {
        let rect = self.rects[i];
        self.len -= 1;
        self.rects[i] = self.rects[self.len];
        rect
    }

    /// The rectangles grown to the edges of the pixels at `scale`, so that a
    /// clip cuts them exactly.
    #[inline(never)]
    pub fn snapped(&self, scale: f64) -> Self {
        let mut out = Self::default();
        for r in self.rects() {
            // An edge a hair past a boundary, as binary fractions leave it, is
            // on that boundary.
            out.add(Rect::new(
                (r.x0 * scale + 1e-6).floor() / scale,
                (r.y0 * scale + 1e-6).floor() / scale,
                (r.x1 * scale - 1e-6).ceil() / scale,
                (r.y1 * scale - 1e-6).ceil() / scale,
            ));
        }
        out
    }
}

impl From<Rect> for Damage {
    fn from(rect: Rect) -> Self {
        let mut damage = Self::default();
        damage.add(rect);
        damage
    }
}

impl PartialEq for Damage {
    fn eq(&self, other: &Self) -> bool {
        self.rects() == other.rects()
    }
}

impl std::fmt::Debug for Damage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.rects()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64) -> Rect {
        Rect::new(x, y, x + 10., y + 10.)
    }

    #[test]
    fn far_places_stay_apart_and_near_ones_unite() {
        let mut damage = Damage::from(square(0., 0.));
        damage.add(square(500., 500.));
        assert_eq!(damage.rects(), [square(0., 0.), square(500., 500.)]);
        // Beside the first, and then over it.
        damage.add(square(11., 0.));
        damage.add(square(5., 2.));
        assert_eq!(damage.rects().len(), 2);
        assert!(damage.rects().contains(&Rect::new(0., 0., 21., 12.)));
        damage.add(Rect::ZERO);
        assert_eq!(damage.rects().len(), 2);
    }

    #[test]
    fn a_fifth_place_unites_the_cheapest_pair() {
        let mut damage = Damage::default();
        for at in [(0., 0.), (500., 0.), (0., 500.), (500., 500.), (540., 500.)] {
            damage.add(square(at.0, at.1));
        }
        assert_eq!(damage.rects().len(), 4);
        assert!(damage.rects().contains(&Rect::new(500., 500., 550., 510.)));
    }

    #[test]
    fn whatever_is_added_is_covered_without_overlaps() {
        let mut seed = 7_u64;
        let mut below = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((seed >> 33) % n) as f64
        };
        for _ in 0..500 {
            let mut damage = Damage::default();
            let mut all = Vec::new();
            for _ in 0..12 {
                let (x, y) = (below(900), below(600));
                let rect = Rect::new(x, y, x + 1. + below(200), y + 1. + below(60));
                damage.add(rect);
                all.push(rect);
                let parts = damage.rects();
                for r in &all {
                    assert!(
                        parts.iter().any(|p| p.union(*r) == *p),
                        "{r:?} in {parts:?}"
                    );
                }
                for (i, a) in parts.iter().enumerate() {
                    for b in &parts[i + 1..] {
                        let meet = a.intersect(*b);
                        assert!(meet.width() <= 0. || meet.height() <= 0., "{a:?} {b:?}");
                    }
                }
            }
        }
    }
}
