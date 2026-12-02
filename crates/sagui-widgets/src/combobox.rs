use crate::menu::{MenuItem, popup_menu};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct ComboBox {
    selected: RwSignal<usize>,
    items: Vec<String>,
    width: f64,
    out_id: Option<*mut NodeId>,
}

/// Creates a dropdown `ComboBox` bound to a reactive `selected` index.
pub fn combo_box(selected: RwSignal<usize>, items: Vec<String>) -> ComboBox {
    ComboBox {
        selected,
        items,
        width: 180.0,
        out_id: None,
    }
}

impl ComboBox {
    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ComboBoxWidget {
    selected: RwSignal<usize>,
    cached_selected: usize,
    items: Vec<String>,
    width: f64,
}

impl View for ComboBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            ComboBoxWidget {
                selected: self.selected,
                cached_selected: 0,
                items: self.items,
                width: self.width,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl ComboBoxWidget {
    fn open_dropdown(&self, cx: &mut Cx<'_>, bounds: Rect) {
        let selected = self.selected;
        let menu_items: Vec<MenuItem> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, label)| {
                MenuItem::action(label.clone(), move |_| {
                    selected.set(i);
                })
            })
            .collect();
        cx.open_popup(
            Point::new(bounds.x0, bounds.y1 + 2.0),
            popup_menu(menu_items).min_width(bounds.width()),
        );
    }
}

impl Widget for ComboBoxWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let max_idx = self.items.len().saturating_sub(1);
        let (next, deps) = reactive::track_reads(|| self.selected.get().min(max_idx));
        let changed = next != self.cached_selected;
        self.cached_selected = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let h = cx.measure_text("Ag", 14.0).height + 14.0;
        Size::new(self.width.min(constraints.max.width), h)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 5.0);
        cx.fill_rounded_rect(rr, theme.surface_bg);
        let (border_color, border_w) = if state.contains(NodeFlags::FOCUSED) {
            (theme.accent, 2.0)
        } else if state.contains(NodeFlags::HOVERED) {
            (theme.muted_text, 1.25)
        } else {
            (theme.border, 1.0)
        };
        cx.stroke_rounded_rect(rr, border_color, border_w);

        let text = self
            .items
            .get(self.cached_selected)
            .map(String::as_str)
            .unwrap_or("");
        cx.draw_text(
            text.to_owned(),
            Point::new(bounds.x0 + 10.0, bounds.y0 + 7.0),
            14.0,
            theme.text,
        );
        crate::icons::draw_chevron_down(
            cx,
            Point::new(bounds.x1 - 14.0, bounds.y0 + bounds.height() * 0.5),
            theme.muted_text,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.open_dropdown(cx, bounds);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter | Key::Down,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.open_dropdown(cx, bounds);
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::ComboBox);
        if let Some(current) = self.items.get(self.cached_selected) {
            node.set_value(current.clone());
        }
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        bounds: Rect,
        _state: NodeFlags,
    ) {
        if req.action == sagui_core::accesskit::Action::Click {
            self.open_dropdown(cx, bounds);
        }
    }
}
