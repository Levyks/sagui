//! [`line_chart`]: one or several series over time, with axes and a tooltip.

use crate::{
    glide::Glide,
    legend::{FNS, Legend, LegendFns},
    palette::series_color,
    scale::{Axis, Clock, Runs, extent, reduce, time_label, time_ticks},
    strings::{Strings, strings},
};
use sagui::core::animation::Transition;
use sagui::core::id::SignalId;
use sagui::core::reactive::{self, FxHashSet, ReactiveProp};
use sagui::core::tree::ReactiveInvalidation;
use sagui::localization::{LocaleFormats, Localization};
use sagui::widget_prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

type Format = Rc<dyn Fn(f64) -> String>;

/// A line chart of the series added with [`series`](LineChart::series) over
/// `times`, in seconds since the Unix epoch, ascending. A value that is not
/// finite is a gap.
///
/// Resting the pointer on it shows the values of the nearest time beside the
/// pointer, and a line glides there from the time before. With the
/// focus, Left and Right move along the times, Page Up and Page Down jump by a
/// tenth, Home and End go to the ends and Escape hides the line.
///
/// ```
/// use sagui::prelude::*;
/// let view = sagui_charts::line_chart(vec![0.0, 60.0])
///     .series("Inbound", vec![2.0, 3.0])
///     .accessible_label("Messages");
/// ```
pub fn line_chart(times: impl IntoReactive<Vec<f64>>) -> LineChart {
    LineChart {
        times: times.into_reactive(),
        series: Vec::new(),
        area: false,
        clock: Rc::new(|_| 0),
        format: None,
        legend: None,
        legend_values: false,
    }
}

/// See [`line_chart`].
pub struct LineChart {
    times: ReactiveProp<Vec<f64>>,
    series: Vec<SeriesSource>,
    area: bool,
    clock: Rc<Clock>,
    format: Option<Format>,
    legend: Option<LegendFns>,
    legend_values: bool,
}

struct SeriesSource {
    name: ReactiveProp<String>,
    values: ReactiveProp<Vec<f64>>,
    color: Option<Color>,
}

impl LineChart {
    /// Adds a line. `values` has one value for each time.
    pub fn series(
        mut self,
        name: impl IntoReactive<String>,
        values: impl IntoReactive<Vec<f64>>,
    ) -> Self {
        self.series.push(SeriesSource {
            name: name.into_reactive(),
            values: values.into_reactive(),
            color: None,
        });
        self
    }

    /// The colour of the series added last, instead of
    /// [`series_color`](crate::series_color).
    pub fn color(mut self, color: Color) -> Self {
        if let Some(series) = self.series.last_mut() {
            series.color = Some(color);
        }
        self
    }

    /// Fills below each line. The value axis then starts at zero unless some
    /// value is negative.
    pub fn area(mut self) -> Self {
        self.area = true;
        self
    }

    /// Writes the times as the user's clock shows them, daylight saving time included.
    /// Default: UTC.
    pub fn local_time(self) -> Self {
        self.clock(sagui::utc_offset)
    }

    /// Writes the times of another clock. `offset` tells how many seconds it is ahead of
    /// UTC at a moment, which is given in seconds since 1970, so that the clock may be
    /// put forward or back within the chart.
    pub fn clock(mut self, offset: impl Fn(i64) -> i32 + 'static) -> Self {
        self.clock = Rc::new(offset);
        self
    }

    /// Writes the times of a clock that is always as many minutes ahead of UTC. See
    /// [`local_time`](Self::local_time) for that of the user.
    pub fn utc_offset(self, minutes: i32) -> Self {
        self.clock(move |_| minutes * 60)
    }

    /// Names the series, each with its colour, above the plot at the end side.
    /// The names wrap in a narrow chart and take their room from the plot.
    ///
    /// ```
    /// use sagui::prelude::*;
    /// let view = sagui_charts::line_chart(vec![0.0, 60.0])
    ///     .series("Inbound", vec![2.0, 3.0])
    ///     .legend();
    /// ```
    pub fn legend(mut self) -> Self {
        self.legend = Some(FNS);
        self
    }

    /// Like [`legend`](Self::legend), with the latest value after each name,
    /// written as [`format_value`](Self::format_value) says.
    ///
    /// ```
    /// use sagui::prelude::*;
    /// let view = sagui_charts::line_chart(vec![0.0, 60.0])
    ///     .series("Inbound", vec![2.0, 3.0])
    ///     .legend_values();
    /// ```
    pub fn legend_values(mut self) -> Self {
        self.legend_values = true;
        self.legend()
    }

    /// Writes a value in the tooltip and for screen readers, such as with its
    /// unit. Default: at most two decimals, in the locale's form.
    pub fn format_value(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Some(Rc::new(format));
        self
    }
}

impl View for LineChart {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let formats = LocaleFormats::default();
        tree.insert_widget(
            Chart {
                source: self.times,
                series: self
                    .series
                    .into_iter()
                    .map(|source| Series {
                        source,
                        name: String::new(),
                        values: Vec::new(),
                        glide: Glide::default(),
                    })
                    .collect(),
                times: Vec::new(),
                area: self.area,
                clock: self.clock,
                format: self.format,
                legend: self.legend.map(|fns| (fns, Legend::default())),
                legend_values: self.legend_values,
                strings: strings("en"),
                formats,
                axis: Axis::new(None, false, 4.),
                gutter: 0.,
                line: 16.,
                summary: String::new(),
                cache: RefCell::default(),
                version: 0,
                hover: None,
                cursor: None,
                glide: Glide::default(),
                strength: Transition::default(),
                last: Cell::default(),
            },
            Default::default(),
        )
    }
}

struct Series {
    source: SeriesSource,
    name: String,
    values: Vec<f64>,
    /// Moves the dot of the time under the pointer up and down.
    glide: Glide,
}

/// What the reduced points were made for.
type CacheKey = (u64, u64);

struct Chart {
    source: ReactiveProp<Vec<f64>>,
    series: Vec<Series>,
    times: Vec<f64>,
    area: bool,
    clock: Rc<Clock>,
    format: Option<Format>,
    legend: Option<(LegendFns, Legend)>,
    legend_values: bool,
    strings: &'static Strings,
    formats: LocaleFormats,
    axis: Axis,
    /// The room of the value labels and the height of a line of them, measured
    /// in `arrange` since events need the plot too.
    gutter: f64,
    line: f64,
    summary: String,
    cache: RefCell<Option<(CacheKey, Vec<Runs>)>>,
    version: u64,
    /// Where the pointer is, across the window.
    hover: Option<f64>,
    /// The time the keys chose.
    cursor: Option<usize>,
    /// Moves the line under the pointer from one time to the next.
    glide: Glide,
    /// How strongly the line, the dots and the values show.
    strength: Transition,
    last: Cell<Last>,
}

/// What was under the pointer last, which fades out after it left.
#[derive(Clone, Copy, Default)]
struct Last {
    index: usize,
    /// Where the values are, across the window.
    x: f64,
    /// The widest they were. They do not shrink while the pointer moves.
    width: f64,
}

/// How long the values take to come and go.
const FADE: Duration = Duration::from_millis(120);

/// Space above the plot, so that the top label is not cut.
const TOP: f64 = 8.;

impl Chart {
    /// The number of times that have a place.
    fn len(&self) -> usize {
        self.times.len()
    }

    fn span(&self) -> (f64, f64) {
        match (self.times.first(), self.times.last()) {
            (Some(&from), Some(&to)) if to > from => (from, to),
            (Some(&at), _) => (at - 1., at + 1.),
            _ => (0., 1.),
        }
    }

    /// How far below the top the plot and the tooltip begin.
    fn top(&self) -> f64 {
        TOP + self.legend.as_ref().map_or(0., |(_, l)| l.height)
    }

    fn plot(&self, bounds: Rect) -> Rect {
        let x0 = bounds.x0 + self.gutter;
        let y0 = bounds.y0 + self.top();
        Rect::new(
            x0,
            y0,
            (bounds.x1 - 8.).max(x0 + 1.),
            (bounds.y1 - self.line - 6.).max(y0 + 1.),
        )
    }

    fn x_of(&self, plot: Rect, time: f64) -> f64 {
        let (from, to) = self.span();
        plot.x0 + (time - from) / (to - from) * plot.width()
    }

    fn y_of(&self, plot: Rect, value: f64) -> f64 {
        let Axis { low, high, .. } = self.axis;
        plot.y1 - (value - low) / (high - low) * plot.height()
    }

    /// The time whose line is under `x`.
    fn nearest(&self, plot: Rect, x: f64) -> Option<usize> {
        if self.times.is_empty() {
            return None;
        }
        let (from, to) = self.span();
        let time = from + (x - plot.x0) / plot.width() * (to - from);
        let after = self.times.partition_point(|&t| t < time);
        Some(match after {
            0 => 0,
            n if n == self.len() => n - 1,
            n if time - self.times[n - 1] <= self.times[n] - time => n - 1,
            n => n,
        })
    }

    fn shown(&self, plot: Rect) -> Option<usize> {
        self.hover
            .and_then(|x| self.nearest(plot, x))
            .or(self.cursor.map(|i| i.min(self.len().saturating_sub(1))))
            .filter(|&i| i < self.len())
    }

    fn value_text(&self, value: f64) -> String {
        if !value.is_finite() {
            return "–".into();
        }
        if let Some(format) = &self.format {
            return format(value);
        }
        let decimals = if value == value.round() {
            0
        } else if (value * 10.) == (value * 10.).round() {
            1
        } else {
            2
        };
        self.formats.format_decimal(value, decimals)
    }

    /// A time as the tooltip writes it: with seconds when times are that close.
    fn time_text(&self, index: usize) -> String {
        let (from, to) = self.span();
        let close = (to - from) / (self.len().max(2) - 1) as f64;
        let step = if close < 60. { 1. } else { 60. };
        let clock = time_label(self.times[index], &*self.clock, step, &self.formats);
        if to - from >= 86_400. {
            let date = time_label(self.times[index], &*self.clock, 86_400., &self.formats);
            format!("{date} {clock}")
        } else {
            clock
        }
    }

    /// The time and each series' value there, in one line.
    #[cfg(feature = "a11y")]
    fn point_text(&self, index: usize) -> String {
        let mut text = self.time_text(index);
        for series in &self.series {
            let value = series.values.get(index).copied().unwrap_or(f64::NAN);
            text += &format!(", {} {}", series.name, self.value_text(value));
        }
        text
    }

    fn summarize(&self) -> String {
        let s = self.strings;
        let lines: Vec<String> = self
            .series
            .iter()
            .map(|series| {
                let values = &series.values[..series.values.len().min(self.len())];
                match (values.iter().rfind(|v| v.is_finite()), extent(values)) {
                    (Some(&latest), Some((low, high))) => format!(
                        "{}: {} {}, {} {}, {} {}",
                        series.name,
                        s.latest,
                        self.value_text(latest),
                        s.lowest,
                        self.value_text(low),
                        s.highest,
                        self.value_text(high),
                    ),
                    _ => format!("{}: {}", series.name, s.no_data),
                }
            })
            .collect();
        if lines.is_empty() || self.times.is_empty() {
            return s.no_data.to_owned();
        }
        format!(
            "{} – {}. {}",
            self.time_text(0),
            self.time_text(self.len() - 1),
            lines.join(". ")
        )
    }

    /// The line, a dot for each series and the values at `last`.
    fn paint_values(
        &self,
        cx: &mut PaintCx<'_>,
        bounds: Rect,
        plot: Rect,
        last: &mut Last,
        strength: f64,
    ) {
        let index = last.index;
        // The line and the height of each dot move on their own, which evens out the way
        // over jagged values.
        let place = (self.x_of(plot, self.times[index]) - plot.x0) / plot.width();
        let x = plot.x0 + self.glide.toward(cx, place, plot.width()) * plot.width();
        let theme = cx.theme();
        let (control, surface) = (theme.colors.control, theme.colors.surface);
        cx.draw_line(Point::new(x, plot.y0), Point::new(x, plot.y1), control, 1.);
        for (i, series) in self.series.iter().enumerate() {
            let Some(&value) = series.values.get(index).filter(|v| v.is_finite()) else {
                series.glide.hide();
                continue;
            };
            let place = (self.y_of(plot, value) - plot.y0) / plot.height();
            let y = plot.y0 + series.glide.toward(cx, place, plot.height()) * plot.height();
            let center = Point::new(x, y);
            let color = series
                .source
                .color
                .unwrap_or_else(|| series_color(cx.theme(), i));
            cx.fill_circle(center, 9. * strength, color.with_alpha(48));
            cx.fill_circle(center, 5., surface);
            cx.fill_circle(center, 3.5, color);
        }
        if self.shown(plot).is_some() {
            // Beside the pointer, which it follows without delay, or the line of the keys.
            last.x = self.hover.map_or(x, |at| at.clamp(plot.x0, plot.x1));
        }
        self.tooltip(cx, bounds, last);
    }

    fn tooltip(&self, cx: &mut PaintCx<'_>, bounds: Rect, last: &mut Last) {
        let Last { index, x, .. } = *last;
        let theme = cx.theme();
        let (text, muted) = (theme.colors.text, theme.colors.muted);
        let size = f64::from(theme.typography.caption.size);
        let line = self.line;
        let font = FontSpec::default();
        let time = self.time_text(index);
        let rows: Vec<String> = self
            .series
            .iter()
            .map(|series| {
                let value = series.values.get(index).copied().unwrap_or(f64::NAN);
                format!("{}  {}", series.name, self.value_text(value))
            })
            .collect();
        let measure = |text: &str| cx.measure_text_styled(text, size, &font).width;
        let width = rows
            .iter()
            .map(|row| measure(row) + 28.)
            .fold(measure(&time) + 16., f64::max)
            .max(last.width)
            .min(bounds.width() - 8.)
            .ceil();
        last.width = width;
        let height = line * (self.series.len() + 1) as f64 + 12.;
        // Beside the line, on the side with more room.
        let left = if x + 12. + width <= bounds.x1 - 2. {
            x + 12.
        } else {
            (x - 12. - width).max(bounds.x0 + 2.)
        };
        // On whole pixels, as its texts are: they would shake in it while it moves.
        let scale = cx.dpi_scale();
        let whole = |at: f64| (at * scale).round() / scale;
        let (left, top) = (whole(left), whole(bounds.y0 + self.top()));
        let rect = Rect::new(left, top, left + width, top + height);
        cx.draw_floating(rect);
        cx.draw_text(time, Point::new(left + 8., top + 6.), size, muted);
        for (i, (series, row)) in self.series.iter().zip(rows).enumerate() {
            let y = top + 6. + line * (i + 1) as f64;
            let color = series
                .source
                .color
                .unwrap_or_else(|| series_color(cx.theme(), i));
            cx.fill_circle(Point::new(left + 12., y + size * 0.65), 3.5, color);
            cx.draw_text(row, Point::new(left + 20., y), size, text);
        }
    }
}

/// A run of points as a line, with the fill under it if asked. A lone point,
/// between two gaps, is a dot.
pub(crate) fn paint_run(
    cx: &mut PaintCx<'_>,
    run: &[(f64, f64)],
    place: &dyn Fn((f64, f64)) -> Point,
    plot: Rect,
    color: Color,
    area: bool,
    width: f64,
) {
    let [first, rest @ ..] = run else {
        return;
    };
    let first = place(*first);
    if rest.is_empty() {
        cx.fill_circle(first, width, color);
        return;
    }
    let path = rest
        .iter()
        .fold(PathGeometry::new().move_to(first), |path, &p| {
            path.line_to(place(p))
        });
    if area {
        let end = place(rest[rest.len() - 1]);
        let fill = path
            .clone()
            .line_to(Point::new(end.x, plot.y1))
            .line_to(Point::new(first.x, plot.y1))
            .close();
        cx.fill_path(
            fill,
            sagui::prelude::Brush::LinearGradient(LinearGradient {
                start: Point::new(plot.x0, plot.y0),
                end: Point::new(plot.x0, plot.y1),
                stops: vec![
                    GradientStop::new(0., color.with_alpha(64)),
                    GradientStop::new(1., color.with_alpha(0)),
                ],
            }),
        );
    }
    let mut style = StrokeStyle::solid(width);
    style.join = StrokeLineJoin::Round;
    cx.stroke_path(path, color, style);
}

impl Widget for Chart {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.formats = localization.formats().clone();
        self.strings = strings(&self.formats.language_tag);
        self.summary = self.summarize();
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.times = self.source.eval();
            for series in &mut self.series {
                series.name = series.source.name.eval();
                series.values = series.source.values.eval();
            }
            let n = self.times.len();
            let range = extent(
                self.series
                    .iter()
                    .flat_map(|s| &s.values[..s.values.len().min(n)]),
            );
            self.axis = Axis::new(range, self.area, 4.);
            self.summary = self.summarize();
            self.version += 1;
            true
        })
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        // The labels may be wider now.
        ReactiveInvalidation::Layout
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], limits: BoxConstraints) -> Size {
        let width = if limits.max.width.is_finite() {
            limits.max.width
        } else {
            400.
        };
        limits.constrain(Size::new(width, 200.))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let size = f64::from(cx.theme().typography.caption.size);
        let width = |text: &str| cx.measure_text(text, size);
        self.line = width("0").height.ceil();
        self.gutter = self
            .axis
            .ticks()
            .map(|t| width(&self.axis.label(t, &self.formats)).width)
            .fold(0., f64::max)
            .ceil()
            + 8.;
        if let Some((fns, mut legend)) = self.legend.take() {
            let texts = self
                .series
                .iter()
                .map(|series| {
                    let latest = series.values[..series.values.len().min(self.len())]
                        .iter()
                        .rfind(|v| v.is_finite());
                    match latest {
                        Some(&value) if self.legend_values => {
                            format!("{}  {}", series.name, self.value_text(value))
                        }
                        _ => series.name.clone(),
                    }
                })
                .collect();
            (fns.arrange)(&mut legend, cx, texts, bounds.width(), self.line);
            self.legend = Some((fns, legend));
        }
        cx.request_paint();
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let colors = theme.colors;
        let size = f64::from(theme.typography.caption.size);
        let plot = self.plot(bounds);
        let dashed = StrokeStyle::dashed(1., [3., 3.]);
        let font = FontSpec::default();
        if let Some((fns, legend)) = &self.legend {
            let colors: Vec<_> = self.series.iter().map(|s| s.source.color).collect();
            let origin = Point::new(bounds.x0, bounds.y0 + 2.);
            (fns.paint)(legend, cx, origin, &colors);
        }
        for tick in self.axis.ticks() {
            let y = self.y_of(plot, tick);
            let line = PathGeometry::new()
                .move_to(Point::new(plot.x0, y))
                .line_to(Point::new(plot.x1, y));
            cx.stroke_path(line, colors.hairline, dashed.clone());
            // Ending at the plot, whatever their length.
            let label = self.axis.label(tick, &self.formats);
            let width = cx.measure_text_styled(&label, size, &font).width;
            let at = Point::new(plot.x0 - 6. - width, y - self.line * 0.5);
            cx.draw_text(label, at, size, colors.muted);
        }
        if self.times.is_empty() || self.series.is_empty() {
            cx.draw_text(
                self.strings.no_data,
                Point::new(plot.x0 + 8., plot.center().y - self.line),
                size,
                colors.muted,
            );
        } else {
            let (from, to) = self.span();
            // The widest of the clock's forms.
            let widest = [
                time_label(86_399., &|_| 0, 60., &self.formats),
                time_label(0., &|_| 0, 86_400., &self.formats),
            ]
            .map(|t| cx.measure_text_styled(&t, size, &font).width);
            let most = (plot.width() / (widest[0].max(widest[1]) + 24.)) as usize;
            let (step, ticks) = time_ticks(from, to, &*self.clock, most);
            for tick in ticks {
                let label = time_label(tick, &*self.clock, step, &self.formats);
                let width = cx.measure_text_styled(&label, size, &font).width;
                let x = (self.x_of(plot, tick) - width * 0.5)
                    .min(bounds.x1 - width)
                    .max(bounds.x0);
                cx.draw_text(label, Point::new(x, plot.y1 + 4.), size, colors.muted);
            }
        }

        let columns = (plot.width() * cx.dpi_scale()).max(1.).round();
        let mut cache = self.cache.borrow_mut();
        let key = (self.version, columns as u64);
        if cache.as_ref().is_none_or(|c| c.0 != key) {
            let (from, to) = self.span();
            let runs = self
                .series
                .iter()
                .map(|series| {
                    let values = &series.values[..series.values.len().min(self.len())];
                    reduce(values, |i| (self.times[i] - from) / (to - from) * columns)
                })
                .collect();
            *cache = Some((key, runs));
        }
        let place = |(x, v): (f64, f64)| {
            Point::new(plot.x0 + x / columns * plot.width(), self.y_of(plot, v))
        };
        for (i, runs) in cache.iter().flat_map(|c| c.1.iter().enumerate()) {
            let color = self.series[i]
                .source
                .color
                .unwrap_or_else(|| series_color(cx.theme(), i));
            for run in runs {
                paint_run(cx, run, &place, plot, color, self.area, 1.75);
            }
        }

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let theme = cx.theme();
            let ring = RoundedRect::from_rect(bounds, f64::from(theme.row.radius));
            cx.stroke_rounded_rect(
                ring,
                theme.colors.focus_ring,
                f64::from(theme.button.focus_width),
            );
        }
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let plot = self.plot(bounds);
        let shown = self.shown(plot);
        let on = shown.is_some();
        let strength = self
            .strength
            .toward(cx, u32::from(on), f64::from(u8::from(on)), FADE);
        let mut last = self.last.get();
        let index = shown.unwrap_or(last.index);
        if strength <= 0. && !on || index >= self.len() {
            self.glide.hide();
            self.series.iter().for_each(|s| s.glide.hide());
            self.last.set(Last::default());
            return;
        }
        last.index = index;
        cx.faded(strength, |cx| {
            self.paint_values(cx, bounds, plot, &mut last, strength)
        });
        self.last.set(last);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        let plot = self.plot(bounds);
        match *event {
            Event::PointerMove { pos, .. } | Event::PointerDown { pos, .. } => {
                let before = self.hover;
                self.hover = bounds.contains(pos).then_some(pos.x);
                // The pointer takes over from the keys.
                self.cursor = None;
                if before != self.hover {
                    cx.request_paint();
                }
            }
            Event::PointerLeave | Event::PointerCancel => {
                if self.hover.take().is_some() {
                    cx.request_paint();
                }
            }
            Event::FocusLost => {
                if self.cursor.take().is_some() {
                    cx.request_paint();
                }
            }
            Event::KeyDown { key, modifiers } if modifiers.is_empty() && self.len() > 0 => {
                let last = self.len() - 1;
                let at = self.shown(plot);
                let jump = (self.len() / 10).max(1);
                let next = match key {
                    Key::Left => Some(at.map_or(last, |i| i.saturating_sub(1))),
                    Key::Right => Some(at.map_or(0, |i| (i + 1).min(last))),
                    Key::PageDown => Some(at.map_or(last, |i| i.saturating_sub(jump))),
                    Key::PageUp => Some(at.map_or(0, |i| (i + jump).min(last))),
                    Key::Home => Some(0),
                    Key::End => Some(last),
                    Key::Escape if at.is_some() => None,
                    _ => return Propagation::Continue,
                };
                self.cursor = next;
                self.hover = None;
                cx.request_paint();
                return Propagation::Stop;
            }
            _ => {}
        }
        Propagation::Continue
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, bounds: Rect, _: NodeFlags) -> Option<sagui::core::accesskit::Node> {
        use sagui::core::accesskit::{Action, Node, Role};
        // A slider along the times: screen readers read its value as it moves.
        let mut node = Node::new(Role::Slider);
        node.set_label(self.strings.chart);
        node.set_description(self.summary.as_str());
        let last = self.len().saturating_sub(1);
        let at = self.shown(self.plot(bounds)).unwrap_or(last);
        node.set_numeric_value(at as f64);
        node.set_min_numeric_value(0.);
        node.set_max_numeric_value(last as f64);
        node.set_numeric_value_step(1.);
        if at < self.len() {
            node.set_value(self.point_text(at));
        }
        node.add_action(Action::Focus);
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
        node.add_action(Action::SetValue);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        request: &sagui::core::accesskit::ActionRequest,
        bounds: Rect,
        state: NodeFlags,
    ) {
        use sagui::core::accesskit::{Action, ActionData};
        if state.contains(NodeFlags::DISABLED) || self.times.is_empty() {
            return;
        }
        let last = self.len() - 1;
        let at = self.shown(self.plot(bounds)).unwrap_or(last);
        let next = match (request.action, &request.data) {
            (Action::Increment, _) => (at + 1).min(last),
            (Action::Decrement, _) => at.saturating_sub(1),
            (Action::SetValue, Some(ActionData::NumericValue(v))) => {
                v.clamp(0., last as f64) as usize
            }
            _ => return,
        };
        self.cursor = Some(next);
        self.hover = None;
        cx.request_paint();
    }
}
