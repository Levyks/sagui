//! The movement of the line and the dots under the pointer from one time to the next.

use sagui::widget_prelude::PaintCx;
use std::cell::Cell;
use std::time::Duration;

/// How long a move takes, about.
const RESPONSE: Duration = Duration::from_millis(120);

/// A place that follows its target on a spring without swinging past it. It keeps its
/// speed when the target changes on the way, so a pointer that crosses many points
/// pulls it along evenly.
#[derive(Default)]
pub(crate) struct Glide {
    /// `None` while nothing is shown: the next place is taken at once.
    at: Cell<Option<Place>>,
}

#[derive(Clone, Copy)]
struct Place {
    /// In parts of the plot, and those a second.
    x: f64,
    speed: f64,
    /// When it was painted last. `None` at rest.
    since: Option<Duration>,
}

impl Glide {
    pub fn hide(&self) {
        self.at.set(None);
    }

    /// Where to paint now on the way to `target`, both from 0 to 1 along a side of the plot that is
    /// `length` long.
    pub fn toward(&self, cx: &mut PaintCx<'_>, target: f64, length: f64) -> f64 {
        let now = cx.now();
        let rest = Place {
            x: target,
            speed: 0.,
            since: None,
        };
        let next = match self.at.get() {
            Some(place) => step(place, target, now),
            None => rest,
        };
        let near = (next.x - target).abs() * length < 0.1 && next.speed.abs() * length < 2.;
        // Asks for the next frame, unless movement is turned off.
        let next = if near || cx.progress(now, RESPONSE) >= 1. {
            rest
        } else {
            next
        };
        self.at.set(Some(next));
        next.x
    }
}

/// The place at `now`, exact for any time that passed.
fn step(place: Place, target: f64, now: Duration) -> Place {
    let passed = now.saturating_sub(place.since.unwrap_or(now)).as_secs_f64();
    let pull = std::f64::consts::TAU / RESPONSE.as_secs_f64();
    let off = place.x - target;
    let push = (place.speed + pull * off) * passed;
    let left = (-pull * passed).exp();
    Place {
        x: target + (off + push) * left,
        speed: (place.speed - pull * push) * left,
        since: Some(now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_arrives_without_passing_and_keeps_its_speed() {
        let start = Place {
            x: 0.,
            speed: 0.,
            since: Some(Duration::ZERO),
        };
        let ms = Duration::from_millis;
        let mut place = start;
        for frame in 1..40 {
            let next = step(place, 1., ms(frame * 8));
            assert!(next.x > place.x && next.x <= 1., "{} {}", place.x, next.x);
            place = next;
        }
        assert!(place.x > 0.99);
        // One long frame ends where many short ones do.
        assert!((step(start, 1., ms(39 * 8)).x - place.x).abs() < 1e-9);
        // A new target does not stop it.
        let halfway = step(start, 1., ms(30));
        assert!(step(halfway, 2., ms(30)).speed >= halfway.speed);
    }
}
