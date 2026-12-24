use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, ViewExt, Widget,
};
use smallvec::SmallVec;

pub struct CheckBox {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    checked: RwSignal<bool>,
    indeterminate: Option<RwSignal<bool>>,
    font_size: ReactiveProp<f64>,
    disabled: Option<ReactiveProp<bool>>,
}

/// Creates a two-way reactive `CheckBox` bound to `checked`.
pub fn checkbox(text: impl IntoTextSource, checked: RwSignal<bool>) -> CheckBox {
    CheckBox {
        modifiers: Default::default(),
        text: text.into_text_source(),
        checked,
        indeterminate: None,
        font_size: 14.0.into_reactive(),
        disabled: None,
    }
}

impl CheckBox {
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = size.into_reactive();
        self
    }

    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = Some(disabled.into_reactive());
        self
    }

    /// Enables tri-state indeterminate mode (displays a horizontal dash while `indeterminate` is `true`).
    pub fn indeterminate(mut self, indeterminate: RwSignal<bool>) -> Self {
        self.indeterminate = Some(indeterminate);
        self
    }
}

struct CheckBoxWidget {
    text_source: TextSource,
    text: String,
    checked: RwSignal<bool>,
    indeterminate: Option<RwSignal<bool>>,
    cached_checked: bool,
    cached_indeterminate: bool,
    font_size_prop: ReactiveProp<f64>,
    font_size: f64,
    layout_changed: bool,
    text_size: Size,
}

impl CheckBox {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for CheckBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let disabled = self.disabled.take();
            let view = CheckBoxWidget {
                text_source: self.text,
                text: String::new(),
                checked: self.checked,
                indeterminate: self.indeterminate,
                cached_checked: false,
                cached_indeterminate: false,
                font_size_prop: self.font_size,
                font_size: 14.0,
                layout_changed: false,
                text_size: Size::ZERO,
            };
            match disabled {
                Some(disabled) => view.disabled_when(disabled).build(tree),
                None => view.build(tree),
            }
        };
        modifiers.apply(tree, id)
    }
}

impl View for CheckBoxWidget {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

impl Widget for CheckBoxWidget {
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

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_text = self.text_source.eval();
            let text_changed = next_text != self.text;
            self.text = next_text;
            let font_changed = self.font_size_prop.update(&mut self.font_size);
            self.layout_changed = text_changed || font_changed;
            let next = self.checked.get();
            let ind = self.indeterminate.map(|s| s.get()).unwrap_or(false);
            let state_changed = next != self.cached_checked || ind != self.cached_indeterminate;
            self.cached_checked = next;
            self.cached_indeterminate = ind;
            self.layout_changed || state_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let box_size = 18.0;
        let gap = 8.0;
        self.text_size = cx.measure_text(&self.text, self.font_size);
        let h = self.text_size.height.max(box_size);
        // Leaf-control contract: never report desired size beyond the offered
        // constraints; paint clips text overflow to the arranged bounds.
        constraints.constrain(Size::new(box_size + gap + self.text_size.width, h))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let box_size = 18.0;
        let box_y = bounds.y0 + (bounds.height() - box_size) * 0.5;
        let box_rect =
            Rect::from_origin_size(Point::new(bounds.x0, box_y), Size::new(box_size, box_size));
        let rr = RoundedRect::from_rect(box_rect, 4.0);

        if self.cached_indeterminate {
            let fill = if state.contains(NodeFlags::HOVERED) {
                theme.accent_hover
            } else {
                theme.accent
            };
            cx.fill_rounded_rect(rr, fill);
            let dash = Rect::from_origin_size(
                Point::new(box_rect.x0 + 4.0, box_rect.y0 + box_size * 0.5 - 1.25),
                Size::new(box_size - 8.0, 2.5),
            );
            cx.fill_rounded_rect(RoundedRect::from_rect(dash, 1.0), Color::WHITE);
        } else if self.cached_checked {
            let fill = if state.contains(NodeFlags::HOVERED) {
                theme.accent_hover
            } else {
                theme.accent
            };
            cx.fill_rounded_rect(rr, fill);
            let inner = Rect::from_origin_size(
                Point::new(box_rect.x0 + 4.5, box_rect.y0 + 4.5),
                Size::new(box_size - 9.0, box_size - 9.0),
            );
            cx.fill_rounded_rect(RoundedRect::from_rect(inner, 2.0), Color::WHITE);
        } else {
            cx.fill_rounded_rect(rr, theme.surface_bg);
            let border = if state.contains(NodeFlags::HOVERED) {
                theme.accent
            } else {
                theme.border
            };
            cx.stroke_rounded_rect(rr, border, 1.5);
        }

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(box_rect.inflate(2.0, 2.0), 6.0),
                theme.focus_ring,
                1.75,
            );
        }

        let text_y = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        let text_color = if state.contains(NodeFlags::DISABLED) {
            theme.muted_text
        } else {
            theme.text
        };
        let text_x = bounds.x0 + box_size + 8.0;
        let paint_text = |cx: &mut PaintCx<'_>| {
            cx.draw_text(
                self.text.clone(),
                Point::new(text_x, text_y),
                self.font_size,
                text_color,
            );
        };
        // Clip only when the text actually overflows the arranged bounds — the box
        // glyph itself always fits inside them.
        let avail_text_w = (bounds.x1 - text_x).max(0.0);
        if self.text_size.width > avail_text_w + 0.5 {
            cx.with_clip(bounds, paint_text);
        } else {
            paint_text(cx);
        }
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
        match *event {
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.checked.update(|v| *v = !*v);
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.checked.update(|v| *v = !*v);
                cx.request_paint();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::CheckBox);
        node.set_label(self.text.clone());
        node.set_toggled(if self.cached_indeterminate {
            sagui_core::accesskit::Toggled::Mixed
        } else if self.cached_checked {
            sagui_core::accesskit::Toggled::True
        } else {
            sagui_core::accesskit::Toggled::False
        });
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        state: NodeFlags,
    ) {
        if !state.contains(NodeFlags::DISABLED)
            && req.action == sagui_core::accesskit::Action::Click
        {
            self.checked.update(|v| *v = !*v);
            cx.request_paint();
        }
    }
}
