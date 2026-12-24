//! The shape of an iframe: its visible part without the holes, as a CSS path.

use sagui_core::geometry::Rect;
use sagui_core::tree::NativeHole;
use std::fmt::Write;

/// What of `rect` is left outside `cut`, as up to four rectangles.
fn outside(rect: Rect, cut: Rect, out: &mut Vec<Rect>) {
    let both = rect.intersect(cut);
    if both.width() <= 0.0 || both.height() <= 0.0 {
        out.push(rect);
        return;
    }
    let pieces = [
        Rect::new(rect.x0, rect.y0, rect.x1, both.y0),
        Rect::new(rect.x0, both.y1, rect.x1, rect.y1),
        Rect::new(rect.x0, both.y0, both.x0, both.y1),
        Rect::new(both.x1, both.y0, rect.x1, both.y1),
    ];
    out.extend(
        pieces
            .into_iter()
            .filter(|r| r.width() > 0.0 && r.height() > 0.0),
    );
}

/// The path for `clip-path: path(evenodd, ..)`, relative to `bounds`. Every part
/// of it covers something once or twice, never more, which is what `evenodd`
/// needs: overlapping holes are cut into pieces that do not overlap.
pub(crate) fn clip_path(bounds: Rect, clip: Rect, holes: &[NativeHole]) -> String {
    let local = |r: Rect| {
        Rect::new(
            r.x0 - bounds.x0,
            r.y0 - bounds.y0,
            r.x1 - bounds.x0,
            r.y1 - bounds.y0,
        )
    };
    let mut path = String::new();
    rectangle(&mut path, local(clip), 0.0);
    let mut done: Vec<Rect> = Vec::new();
    for hole in holes {
        let whole = hole.rect.intersect(clip);
        if whole.width() <= 0.0 || whole.height() <= 0.0 {
            continue;
        }
        let mut pieces = vec![whole];
        for &earlier in &done {
            let mut left = Vec::new();
            for piece in pieces {
                outside(piece, earlier, &mut left);
            }
            pieces = left;
        }
        // Round corners only where the hole is all there.
        let radius = if pieces == [hole.rect] {
            hole.corner_radius
        } else {
            0.0
        };
        for &piece in &pieces {
            rectangle(&mut path, local(piece), radius);
        }
        done.extend(pieces);
    }
    path
}

fn rectangle(path: &mut String, r: Rect, radius: f64) {
    let Rect { x0, y0, x1, y1 } = r;
    let c = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let _ = if c > 0.0 {
        let (l, t, rt, b) = (x0 + c, y0 + c, x1 - c, y1 - c);
        write!(
            path,
            "M{l} {y0}H{rt}A{c} {c} 0 0 1 {x1} {t}V{b}A{c} {c} 0 0 1 {rt} {y1}\
             H{l}A{c} {c} 0 0 1 {x0} {b}V{t}A{c} {c} 0 0 1 {l} {y0}Z"
        )
    } else {
        write!(path, "M{x0} {y0}H{x1}V{y1}H{x0}Z")
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hole(x0: f64, y0: f64, x1: f64, y1: f64, corner_radius: f64) -> NativeHole {
        NativeHole {
            rect: Rect::new(x0, y0, x1, y1),
            corner_radius,
        }
    }

    #[test]
    fn the_path_is_relative_to_the_view() {
        let view = Rect::new(10.0, 20.0, 110.0, 120.0);
        assert_eq!(clip_path(view, view, &[]), "M0 0H100V100H0Z");
        assert_eq!(
            clip_path(view, view, &[hole(20.0, 30.0, 40.0, 50.0, 0.0)]),
            "M0 0H100V100H0ZM10 10H30V30H10Z"
        );
    }

    /// Overlapping holes must not show the page again where they overlap.
    #[test]
    fn overlapping_holes_become_pieces_that_do_not_overlap() {
        let view = Rect::new(0.0, 0.0, 100.0, 100.0);
        let path = clip_path(
            view,
            view,
            &[
                hole(0.0, 0.0, 50.0, 50.0, 0.0),
                hole(25.0, 25.0, 75.0, 75.0, 4.0),
            ],
        );
        assert_eq!(
            path,
            "M0 0H100V100H0ZM0 0H50V50H0ZM25 50H75V75H25ZM50 25H75V50H50Z"
        );
    }
}
