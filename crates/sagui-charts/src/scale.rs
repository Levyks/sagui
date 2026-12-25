//! Ticks, time labels and the reduction of many points to what pixels show.

use sagui::localization::LocaleFormats;

/// The lowest and highest finite value.
pub(crate) fn extent<'a>(values: impl IntoIterator<Item = &'a f64>) -> Option<(f64, f64)> {
    values
        .into_iter()
        .filter(|v| v.is_finite())
        .fold(None, |range, &v| match range {
            None => Some((v, v)),
            Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
        })
}

/// An axis from `low` to `high` with a line every `step`, both ends on a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Axis {
    pub low: f64,
    pub high: f64,
    pub step: f64,
}

impl Axis {
    /// Round steps of 1, 2 or 5 times a power of ten, about `lines` of them.
    /// Values that are all positive and not far from zero start at zero.
    pub fn new(range: Option<(f64, f64)>, from_zero: bool, lines: f64) -> Self {
        let (mut low, mut high) = range.unwrap_or((0., 1.));
        if low >= 0. && (from_zero || low <= high * 0.5) {
            low = 0.;
        }
        if high <= low {
            // A flat line sits in the middle.
            let room = if high == 0. { 1. } else { high.abs() * 0.5 };
            (low, high) = (if low == 0. { 0. } else { low - room }, high + room);
        }
        let rough = (high - low) / lines.max(1.);
        let power = 10f64.powf(rough.log10().floor());
        let step = power
            * [1., 2., 5., 10.]
                .into_iter()
                .find(|m| m * power >= rough)
                .unwrap_or(10.);
        Self {
            low: (low / step + 1e-9).floor() * step,
            high: (high / step - 1e-9).ceil() * step,
            step,
        }
    }

    pub fn ticks(&self) -> impl Iterator<Item = f64> {
        let Self { low, step, .. } = *self;
        let count = ((self.high - low) / step).round().clamp(0., 100.) as u32;
        (0..=count).map(move |i| low + f64::from(i) * step)
    }

    /// The text of a tick: thousands as `k` and millions as `M`.
    pub fn label(&self, value: f64, formats: &LocaleFormats) -> String {
        let top = self.low.abs().max(self.high.abs());
        let (unit, suffix) = match top {
            t if t >= 1e9 => (1e9, "G"),
            t if t >= 1e6 => (1e6, "M"),
            t if t >= 1e4 => (1e3, "k"),
            _ => (1., ""),
        };
        let decimals = decimals(self.step / unit);
        let zero = value.abs() < self.step * 1e-6;
        if zero {
            return "0".into();
        }
        formats.format_decimal(value / unit, decimals) + suffix
    }
}

fn decimals(step: f64) -> usize {
    (-(step.log10() + 1e-9).floor()).clamp(0., 9.) as usize
}

const DAY: f64 = 86_400.;

/// Seconds between time ticks.
const TIME_STEPS: [f64; 22] = [
    1.,
    2.,
    5.,
    10.,
    15.,
    30.,
    60.,
    120.,
    300.,
    600.,
    900.,
    1800.,
    3600.,
    7200.,
    10800.,
    21600.,
    43200.,
    DAY,
    2. * DAY,
    7. * DAY,
    14. * DAY,
    30. * DAY,
];

/// The step and the times of at most `most` ticks between `from` and `to`, on
/// round times of a clock `offset` seconds ahead of UTC.
pub(crate) fn time_ticks(from: f64, to: f64, offset: f64, most: usize) -> (f64, Vec<f64>) {
    let most = most.max(1) as f64;
    let rough = (to - from) / most;
    let step = TIME_STEPS
        .into_iter()
        .find(|&s| s >= rough)
        .unwrap_or_else(|| (rough / (30. * DAY)).ceil() * 30. * DAY);
    let first = ((from + offset) / step).ceil() * step - offset;
    let ticks = (0..=most as usize)
        .map(|i| first + i as f64 * step)
        .take_while(|&t| t <= to)
        .collect();
    (step, ticks)
}

/// The date of a day counted from 1970-01-01.
fn civil(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year as i32, month, day)
}

/// A time of day, with seconds if asked, or the date for a step of days and for
/// midnight.
pub(crate) fn time_label(time: f64, offset: f64, step: f64, formats: &LocaleFormats) -> String {
    let local = (time + offset).floor() as i64;
    let (days, second) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    if step >= DAY || (second == 0 && step >= 3600.) {
        let (year, month, day) = civil(days);
        return formats.format_date(year, month, day);
    }
    formats.format_time(
        (second / 3600) as u8,
        (second / 60 % 60) as u8,
        (step < 60.).then_some((second % 60) as u8),
    )
}

/// Runs of points without a gap, in plot coordinates.
pub(crate) type Runs = Vec<Vec<(f64, f64)>>;

/// Places `values` at `x(index)`, in `0..=columns`, keeping of each column only
/// its first, lowest, highest and last point, so that peaks survive and the
/// result is no longer than the pixels can show.
pub(crate) fn reduce(values: &[f64], x: impl Fn(usize) -> f64) -> Runs {
    let mut runs = Runs::new();
    let mut run: Vec<(f64, f64)> = Vec::new();
    // Indices of the first, lowest, highest and last value of the column.
    let mut column: Option<(i64, [usize; 4])> = None;
    let flush = |column: &mut Option<(i64, [usize; 4])>, run: &mut Vec<(f64, f64)>| {
        let Some((_, mut picks)) = column.take() else {
            return;
        };
        picks.sort_unstable();
        let mut last = None;
        for i in picks {
            if last.replace(i) != Some(i) {
                run.push((x(i), values[i]));
            }
        }
    };
    for (i, &v) in values.iter().enumerate() {
        if !v.is_finite() {
            flush(&mut column, &mut run);
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
            continue;
        }
        let at = x(i).floor() as i64;
        match &mut column {
            Some((current, picks)) if *current == at => {
                if v < values[picks[1]] {
                    picks[1] = i;
                }
                if v > values[picks[2]] {
                    picks[2] = i;
                }
                picks[3] = i;
            }
            _ => {
                flush(&mut column, &mut run);
                column = Some((at, [i; 4]));
            }
        }
    }
    flush(&mut column, &mut run);
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_round_and_cover_the_values() {
        let axis = Axis::new(Some((3., 47.)), false, 4.);
        assert_eq!((axis.low, axis.high, axis.step), (0., 60., 20.));
        let axis = Axis::new(Some((201., 203.)), false, 4.);
        assert_eq!((axis.low, axis.high, axis.step), (201., 203., 0.5));
        let axis = Axis::new(Some((0., 0.)), false, 4.);
        assert!(axis.low == 0. && axis.high >= 1.);
        let flat = Axis::new(Some((7., 7.)), false, 4.);
        assert!(flat.low <= 7. && flat.high > 7.);
        assert!(Axis::new(None, false, 4.).high >= 1.);
    }

    #[test]
    fn labels_use_the_locale() {
        let mut formats = LocaleFormats::default();
        formats.decimal_separator = ',';
        assert_eq!(
            Axis::new(Some((0., 2.)), true, 4.).label(1.5, &formats),
            "1,5"
        );
        assert_eq!(
            Axis::new(Some((0., 20000.)), true, 4.).label(5000., &formats),
            "5k"
        );
        assert_eq!(
            time_label(3600. * 14. + 120., 0., 60., &formats),
            "02:02 PM"
        );
        assert_eq!(time_label(0., 0., DAY, &formats), "01/01/1970");
        assert_eq!(civil(19_782), (2024, 2, 29));
    }

    #[test]
    fn time_ticks_fall_on_the_local_clock() {
        let (step, ticks) = time_ticks(1000., 1000. + 3600., 1800., 4);
        assert_eq!(step, 900.);
        assert!(ticks.iter().all(|t| (t + 1800.) % 900. == 0.));
        assert!(ticks.len() >= 3);
    }

    #[test]
    fn reduction_keeps_peaks_and_gaps() {
        let mut values = vec![1.; 10_000];
        values[1234] = 99.;
        values[4321] = -5.;
        values[7000] = f64::NAN;
        let runs = reduce(&values, |i| i as f64 / 100.);
        assert_eq!(runs.len(), 2);
        let points: Vec<_> = runs.concat();
        assert!(points.len() <= 101 * 4, "{}", points.len());
        assert!(points.iter().any(|p| p.1 == 99.));
        assert!(points.iter().any(|p| p.1 == -5.));
        assert!(points.windows(2).all(|p| p[0].0 <= p[1].0));
    }
}
