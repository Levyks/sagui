//! [`sparkline`]: a small line without axes or input.

use crate::{
    palette::series_color,
    scale::{Runs, extent, reduce},
    strings::{Strings, strings},
};
use sagui::core::id::SignalId;
use sagui::core::reactive::{self, FxHashSet, ReactiveProp};
use sagui::localization::Localization;
use sagui::widget_prelude::*;
use std::cell::RefCell;

/// A small line of `values` without axes, for a card or a table cell. It takes
/// no input. 96 by 24 DIPs unless sized with [`ViewExt`].
///
/// ```
/// use sagui::prelude::*;
/// let load = signal(vec![1.0, 4.0, 2.0]);
/// let view = sagui_charts::sparkline(load).area().accessible_label("Load");
/// ```
pub fn sparkline(values: impl IntoReactive<Vec<f64>>) -> Sparkline {
    Sparkline {
        values: values.into_reactive(),
        area: false,
        color: None,
    }
}

/// See [`sparkline`].
pub struct Sparkline {
    values: ReactiveProp<Vec<f64>>,
    area: bool,
    color: Option<Color>,
}

impl Sparkline {
    /// Fills below the line.
    pub fn area(mut self) -> Self {
        self.area = true;
        self
    }

    /// The colour of the line. Default: the accent.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

impl View for Sparkline {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            Spark {
                source: self.values,
                values: Vec::new(),
                area: self.area,
                color: self.color,
                strings: strings("en"),
                cache: RefCell::default(),
                version: 0,
            },
            Default::default(),
        )
    }
}

struct Spark {
    source: ReactiveProp<Vec<f64>>,
    values: Vec<f64>,
    area: bool,
    color: Option<Color>,
    strings: &'static Strings,
    /// The reduced points for a version of the values and a number of columns.
    cache: RefCell<Option<(u64, u64, Runs)>>,
    version: u64,
}

impl Widget for Spark {
    fn localization_changed(&mut self, localization: &Localization) {
        self.strings = strings(&localization.formats().language_tag);
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.values = self.source.eval();
            self.version += 1;
            true
        })
    }

    fn reactive_invalidation(&self) -> sagui::core::tree::ReactiveInvalidation {
        sagui::core::tree::ReactiveInvalidation::PaintOnly
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], limits: BoxConstraints) -> Size {
        limits.constrain(Size::new(96., 24.))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let Some((low, high)) = extent(&self.values) else {
            return;
        };
        let color = self.color.unwrap_or_else(|| series_color(cx.theme(), 0));
        // Half the line stays inside.
        let plot = bounds.inset(-1.5);
        let columns = (plot.width() * cx.dpi_scale()).max(1.).round();
        let mut cache = self.cache.borrow_mut();
        let key = (self.version, columns as u64);
        if cache.as_ref().is_none_or(|c| (c.0, c.1) != key) {
            let last = self.values.len().saturating_sub(1).max(1) as f64;
            let runs = reduce(&self.values, |i| i as f64 / last * columns);
            *cache = Some((key.0, key.1, runs));
        }
        let span = if high > low { high - low } else { 1. };
        let flat = if high > low { 0. } else { 0.5 };
        let place = |(x, v): (f64, f64)| {
            Point::new(
                plot.x0 + x / columns * plot.width(),
                plot.y1 - ((v - low) / span + flat) * plot.height(),
            )
        };
        for run in cache.iter().flat_map(|c| &c.2) {
            crate::chart::paint_run(cx, run, &place, plot, color, self.area, 1.5);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui::core::accesskit::Node> {
        use sagui::core::accesskit::{Node, Role};
        let mut node = Node::new(Role::Image);
        node.set_label(self.strings.trend);
        let s = self.strings;
        node.set_description(
            match (
                self.values.iter().rfind(|v| v.is_finite()),
                extent(&self.values),
            ) {
                (Some(latest), Some((low, high))) => format!(
                    "{} {latest}, {} {low}, {} {high}",
                    s.latest, s.lowest, s.highest
                ),
                _ => s.no_data.to_owned(),
            },
        );
        Some(node)
    }
}
