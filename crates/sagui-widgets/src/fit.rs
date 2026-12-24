//! Sharing a width among texts that do not all fit in it.

/// Widths for parts that would like `natural` and can do with `floor`, filling
/// `available`: the widest give way first, so that short texts stay whole. The
/// second value is how much `available` falls short of the floors.
pub(crate) fn share(natural: &[f64], floor: &[f64], available: f64) -> (Vec<f64>, f64) {
    let floor: Vec<f64> = floor.iter().zip(natural).map(|(f, n)| f.min(*n)).collect();
    let least: f64 = floor.iter().sum();
    if least >= available {
        return (floor, least - available);
    }
    // The widest a part may be: found by halving, between none and the widest.
    let capped = |cap: f64| {
        natural
            .iter()
            .zip(&floor)
            .map(move |(n, f)| cap.clamp(*f, *n))
    };
    let (mut low, mut high) = (0.0, natural.iter().copied().fold(0.0, f64::max));
    for _ in 0..40 {
        let cap = (low + high) * 0.5;
        if capped(cap).sum::<f64>() > available {
            high = cap;
        } else {
            low = cap;
        }
    }
    (capped(low).collect(), 0.0)
}

/// [`share`] in two steps: parts give up what they have to spare, `natural -
/// tight`, all in the same measure, before any of them goes below `tight`.
pub(crate) fn squeeze(
    natural: &[f64],
    tight: &[f64],
    floor: &[f64],
    available: f64,
) -> (Vec<f64>, f64) {
    let total: f64 = natural.iter().sum();
    let least: f64 = tight.iter().sum();
    if total <= available {
        (natural.to_vec(), 0.0)
    } else if least < available {
        let kept = (available - least) / (total - least);
        let widths = tight.iter().zip(natural).map(|(t, n)| t + (n - t) * kept);
        (widths.collect(), 0.0)
    } else {
        share(tight, floor, available)
    }
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn the_widest_give_way_first() {
        let (widths, short) = share(&[30., 100., 200.], &[10.; 3], 180.);
        assert_eq!(short, 0.);
        for (width, expected) in widths.iter().zip([30., 75., 75.]) {
            assert!((width - expected).abs() < 1e-6, "{widths:?}");
        }
        assert_eq!(share(&[30., 100.], &[20., 20.], 25.), (vec![20., 20.], 15.));
    }
}
