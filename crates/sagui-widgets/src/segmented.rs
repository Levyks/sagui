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
    selected: RwSignal<usize>,
    option_sources: Vec<TextSource>,
    options_list: Option<ReactiveProp<Vec<String>>>,
}

/// Horizontal multi-option pill selector (e.g. `["Day", "Week", "Month"]`).
/// Accepts static strings, signals, or closures for each option label.
pub fn segmented_control(
    selected: RwSignal<usize>,
    options: impl IntoIterator<Item = impl IntoTextSource>,
) -> SegmentedControl {
    SegmentedControl {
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

impl View for SegmentedControl {
    fn build(self, tree: &mut UiTree) -> NodeId {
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
    }
}

impl SegmentedControlWidget {
    fn hit_segment(&self, bounds: Rect, x: f64) -> Option<usize> {
        let mut cur = bounds.x0 + 3.0;
        for (i, &w) in self.seg_widths.iter().enumerate() {
            if x >= cur && x < cur + w {
                return Some(i);
            }
            cur += w;
        }
        None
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
            if opts_changed && self.options_initialized {
                if let Some(key) = old_selected_key {
                    let mut matches = self
                        .options
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| item.as_str() == key);
                    if let Some((first, _)) = matches.next() {
                        if matches.next().is_none() {
                            next = first;
                        }
                    }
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
        cx.fill_rounded_rect(RoundedRect::from_rect(bounds, 7.0), theme.surface_bg);
        cx.stroke_rounded_rect(RoundedRect::from_rect(bounds, 7.0), theme.border, 1.0);

        let mut x = bounds.x0 + 3.0;
        for (i, (opt, &w)) in self.options.iter().zip(self.seg_widths.iter()).enumerate() {
            let seg = Rect::new(x, bounds.y0 + 3.0, x + w, bounds.y1 - 3.0);
            let is_sel = i == self.cached_selected;
            if is_sel {
                cx.fill_rounded_rect(RoundedRect::from_rect(seg, 5.0), theme.accent);
            } else if self.hovered_idx == Some(i) {
                cx.fill_rounded_rect(RoundedRect::from_rect(seg, 5.0), theme.surface_alt_bg);
            }
            let fg = if is_sel {
                theme.accent_text
            } else {
                theme.text
            };
            let ty = seg.y0 + (seg.height() - self.line_height) * 0.5;
            cx.draw_text(opt.clone(), Point::new(seg.x0 + 11.0, ty), 13.5, fg);
            x += w;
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
                if let Some(i) = self.hit_segment(bounds, pos.x) {
                    if i != self.cached_selected {
                        self.selected.set(i);
                        cx.request_paint();
                    }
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
