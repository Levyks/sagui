//! Horizontal multi-option pill selector (`SegmentedControl`).

use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct SegmentedControl {
    modifiers: sagui_core::tree::Modifiers,
    selected: RwSignal<usize>,
    option_sources: Vec<TextSource>,
    options_list: Option<ReactiveProp<Vec<String>>>,
}

/// Horizontal multi-option pill selector (e.g. `["Day", "Week", "Month"]`).
/// Accepts static strings, signals, or closures for each option label.
///
/// The control measures to its content (each segment = label + padding). When the
/// parent arranges it wider (stretching slot: dock fill, grid star cell, stretch
/// alignment), the extra width is split evenly between the segments and labels are
/// centered, so the pill background always ends at the last segment. Constrain it with
/// `.width(..)` / a non-stretch alignment to keep the natural size.
pub fn segmented_control(
    selected: RwSignal<usize>,
    options: impl IntoIterator<Item = impl IntoTextSource>,
) -> SegmentedControl {
    SegmentedControl {
        modifiers: Default::default(),
        selected,
        option_sources: options
            .into_iter()
            .map(IntoTextSource::into_text_source)
            .collect(),
        options_list: None,
    }
}

impl SegmentedControl {
    /// Replaces the segment list with a reactive `Vec<String>` source (e.g. `RwSignal<Vec<String>>`).
    pub fn options_source(mut self, options: impl IntoReactive<Vec<String>>) -> Self {
        self.options_list = Some(options.into_reactive());
        self
    }
}

struct SegmentedControlWidget {
    selected: RwSignal<usize>,
    cached_selected: usize,
    cached_selected_key: Option<String>,
    options_initialized: bool,
    option_sources: Vec<TextSource>,
    options_list: Option<ReactiveProp<Vec<String>>>,
    options: Vec<String>,
    layout_changed: bool,
    seg_widths: Vec<f64>,
    line_height: f64,
    hovered_idx: Option<usize>,
}

impl SegmentedControl {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for SegmentedControl {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                SegmentedControlWidget {
                    selected: self.selected,
                    cached_selected: self.selected.get_untracked(),
                    cached_selected_key: None,
                    options_initialized: false,
                    option_sources: self.option_sources,
                    options_list: self.options_list,
                    options: Vec::new(),
                    layout_changed: false,
                    seg_widths: Vec::new(),
                    line_height: 18.0,
                    hovered_idx: None,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl SegmentedControlWidget {
    fn hit_segment(&self, bounds: Rect, x: f64) -> Option<usize> {
        self.segment_rects(bounds)
            .iter()
            .position(|seg| x >= seg.x0 && x < seg.x1)
    }

    /// Segment rects, stretched evenly to fill `bounds` when it is wider than the content.
    fn segment_rects(&self, bounds: Rect) -> Vec<Rect> {
        let natural: f64 = self.seg_widths.iter().sum::<f64>() + 6.0;
        let n = self.seg_widths.len().max(1) as f64;
        let extra = ((bounds.width() - natural) / n).max(0.0);
        let mut x = bounds.x0 + 3.0;
        self.seg_widths
            .iter()
            .map(|&w| {
                let seg = Rect::new(x, bounds.y0 + 3.0, x + w + extra, bounds.y1 - 3.0);
                x = seg.x1;
                seg
            })
            .collect()
    }
}

impl Widget for SegmentedControlWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::RadioGroup);
        if let Some(opt) = self.options.get(self.cached_selected) {
            node.set_value(opt.clone());
        }
        Some(node)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let old_selected_key = self.cached_selected_key.clone();
            let next_options: Vec<String> = if let Some(ref list) = self.options_list {
                list.eval()
            } else {
                self.option_sources.iter().map(TextSource::eval).collect()
            };
            let opts_changed = next_options != self.options;
            self.options = next_options;
            self.layout_changed = opts_changed;
            let max_idx = self.options.len().saturating_sub(1);
            let mut next = self.selected.get().min(max_idx);
            if opts_changed
                && self.options_initialized
                && let Some(key) = old_selected_key
            {
                let mut matches = self
                    .options
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.as_str() == key);
                if let Some((first, _)) = matches.next()
                    && matches.next().is_none()
                {
                    next = first;
                }
            }
            if next != self.selected.get() {
                self.selected.set(next);
            }
            let sel_changed = next != self.cached_selected;
            self.cached_selected = next;
            self.cached_selected_key = self.options.get(next).cloned();
            self.options_initialized = true;
            opts_changed || sel_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.seg_widths.clear();
        self.line_height = cx.measure_text("Ag", 13.5).height;
        let mut total_w = 6.0;
        for opt in &self.options {
            let w = cx.measure_text(opt, 13.5).width + 22.0;
            self.seg_widths.push(w);
            total_w += w;
        }
        constraints.constrain(Size::new(total_w, self.line_height + 16.0))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        cx.fill_rounded_rect(RoundedRect::from_rect(bounds, 7.0), theme.colors.surface);
        cx.stroke_rounded_rect(RoundedRect::from_rect(bounds, 7.0), theme.colors.field, 1.0);

        let segs = self.segment_rects(bounds);
        for (i, ((opt, &w), seg)) in self
            .options
            .iter()
            .zip(self.seg_widths.iter())
            .zip(segs)
            .enumerate()
        {
            let is_sel = i == self.cached_selected;
            if is_sel {
                cx.fill_rounded_rect(RoundedRect::from_rect(seg, 5.0), theme.colors.accent);
            } else if self.hovered_idx == Some(i) {
                cx.fill_rounded_rect(RoundedRect::from_rect(seg, 5.0), theme.colors.hover);
            }
            let fg = if is_sel {
                theme.colors.on_accent
            } else {
                theme.colors.text
            };
            let ty = seg.y0 + (seg.height() - self.line_height) * 0.5;
            // `w` is the label width + 22px padding; center it in the (stretched) segment.
            let tx = seg.x0 + (seg.width() - (w - 22.0)) * 0.5;
            cx.draw_text(opt.clone(), Point::new(tx, ty), 13.5, fg);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerMove { pos, .. } => {
                let next = self.hit_segment(bounds, pos.x);
                if next != self.hovered_idx {
                    self.hovered_idx = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hovered_idx.is_some() {
                    self.hovered_idx = None;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.hit_segment(bounds, pos.x)
                    && i != self.cached_selected
                {
                    self.selected.set(i);
                    cx.request_paint();
                }
                Propagation::Stop
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => match key {
                Key::Left if self.cached_selected > 0 => {
                    self.selected.set(self.cached_selected - 1);
                    cx.request_paint();
                    Propagation::Stop
                }
                Key::Right if self.cached_selected + 1 < self.options.len() => {
                    self.selected.set(self.cached_selected + 1);
                    cx.request_paint();
                    Propagation::Stop
                }
                _ => Propagation::Continue,
            },
            _ => Propagation::Continue,
        }
    }
}
