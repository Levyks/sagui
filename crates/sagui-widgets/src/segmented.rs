//! Horizontal multi-option pill selector (`SegmentedControl`).

use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct SegmentedControl {
    selected: RwSignal<usize>,
    options: Vec<String>,
    out_id: Option<*mut NodeId>,
}

/// Horizontal multi-option pill selector (e.g. `["Day", "Week", "Month"]`).
pub fn segmented_control(
    selected: RwSignal<usize>,
    options: impl IntoIterator<Item = impl Into<String>>,
) -> SegmentedControl {
    SegmentedControl {
        selected,
        options: options.into_iter().map(Into::into).collect(),
        out_id: None,
    }
}

impl SegmentedControl {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct SegmentedControlWidget {
    selected: RwSignal<usize>,
    cached_selected: usize,
    options: Vec<String>,
    seg_widths: Vec<f64>,
    line_height: f64,
    hovered_idx: Option<usize>,
}

impl View for SegmentedControl {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            SegmentedControlWidget {
                selected: self.selected,
                cached_selected: self.selected.get(),
                options: self.options,
                seg_widths: Vec::new(),
                line_height: 18.0,
                hovered_idx: None,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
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

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.selected.get());
        let changed = next != self.cached_selected;
        self.cached_selected = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.seg_widths.clear();
        self.line_height = cx.measure_text("Ag", 13.5).height;
        let mut total_w = 6.0;
        for opt in &self.options {
            let w = cx.measure_text(opt, 13.5).width + 22.0;
            self.seg_widths.push(w);
            total_w += w;
        }
        Size::new(total_w, self.line_height + 16.0)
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
