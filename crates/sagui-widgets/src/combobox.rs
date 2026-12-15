use crate::menu::{MenuItem, popup_menu};
use crate::metrics::{CONTROL_FONT_SIZE, CONTROL_PADDING_Y};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;
use std::rc::Rc;

type ItemFormatFn = Rc<dyn Fn(usize, &str) -> String>;

pub struct ComboBox {
    selected: RwSignal<usize>,
    items: ReactiveProp<Vec<String>>,
    width: ReactiveProp<f64>,
    editable: ReactiveProp<bool>,
    item_formatter: Option<ItemFormatFn>,
}

/// Creates a dropdown `ComboBox` bound to a reactive `selected` index.
pub fn combo_box(selected: RwSignal<usize>, items: impl IntoReactive<Vec<String>>) -> ComboBox {
    ComboBox {
        selected,
        items: items.into_reactive(),
        width: ReactiveProp::Static(180.0),
        editable: ReactiveProp::Static(false),
        item_formatter: None,
    }
}

impl ComboBox {
    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive();
        self
    }

    /// Enables inline search/filter typing when focused.
    pub fn editable(mut self, editable: impl IntoReactive<bool>) -> Self {
        self.editable = editable.into_reactive();
        self
    }

    /// Custom display template formatter for each item.
    pub fn item_formatter(mut self, f: impl Fn(usize, &str) -> String + 'static) -> Self {
        self.item_formatter = Some(Rc::new(f));
        self
    }
}

struct ComboBoxWidget {
    selected: RwSignal<usize>,
    cached_selected: usize,
    cached_selected_key: Option<String>,
    items_initialized: bool,
    source_items: ReactiveProp<Vec<String>>,
    source_width: ReactiveProp<f64>,
    source_editable: ReactiveProp<bool>,
    items: Vec<String>,
    width: f64,
    editable: bool,
    layout_changed: bool,
    filter_query: RwSignal<String>,
    item_formatter: Option<ItemFormatFn>,
}

impl View for ComboBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            ComboBoxWidget {
                selected: self.selected,
                cached_selected: 0,
                cached_selected_key: None,
                items_initialized: false,
                source_items: self.items,
                source_width: self.width,
                source_editable: self.editable,
                items: Vec::new(),
                width: 180.0,
                editable: false,
                layout_changed: false,
                filter_query: RwSignal::new(String::new()),
                item_formatter: self.item_formatter,
            },
            SmallVec::new(),
        )
    }
}

impl ComboBoxWidget {
    fn unique_item_index(&self, key: &str) -> Option<usize> {
        let mut matches = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.as_str() == key);
        let (first, _) = matches.next()?;
        if matches.next().is_none() {
            Some(first)
        } else {
            None
        }
    }

    fn format_item(&self, idx: usize, raw: &str) -> String {
        if let Some(ref fmt) = self.item_formatter {
            fmt(idx, raw)
        } else {
            raw.to_string()
        }
    }

    fn open_dropdown(&self, cx: &mut Cx<'_>, bounds: Rect) {
        let selected = self.selected;
        let items_source = self.source_items.clone();
        let query_source = self.filter_query;
        let formatter = self.item_formatter.clone();
        let menu_items = move || {
            let query = query_source.get().to_lowercase();
            items_source
                .eval()
                .iter()
                .enumerate()
                .filter(|(_, label)| query.is_empty() || label.to_lowercase().contains(&query))
                .map(|(i, label)| {
                    let display = formatter
                        .as_ref()
                        .map_or_else(|| label.clone(), |fmt| fmt(i, label));
                    MenuItem::action(display, move |_| {
                        selected.set(i);
                    })
                })
                .collect::<Vec<MenuItem>>()
        };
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

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(if self.editable {
            CursorType::Text
        } else {
            CursorType::Pointer
        })
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let old_selected_key = self.cached_selected_key.clone();
            let items_changed = self.source_items.update(&mut self.items);
            self.layout_changed = self.source_width.update(&mut self.width);
            let editable_changed = self.source_editable.update(&mut self.editable);
            let max_idx = self.items.len().saturating_sub(1);
            let positional = self.selected.get().min(max_idx);
            let mut next = positional;
            if items_changed
                && self.items_initialized
                && let Some(key) = old_selected_key
                && let Some(index) = self.unique_item_index(&key)
            {
                next = index;
            }
            if next != self.selected.get() {
                self.selected.set(next);
            }
            let selection_changed = next != self.cached_selected;
            if selection_changed {
                self.cached_selected = next;
            }
            self.cached_selected_key = self.items.get(self.cached_selected).cloned();
            self.items_initialized = true;
            items_changed | self.layout_changed | editable_changed | selection_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let h = cx.measure_text("Ag", CONTROL_FONT_SIZE).height + 2.0 * CONTROL_PADDING_Y;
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

        let display_text = if self.editable && !self.filter_query.get().is_empty() {
            self.filter_query.get()
        } else {
            self.items
                .get(self.cached_selected)
                .map(|s| self.format_item(self.cached_selected, s))
                .unwrap_or_default()
        };
        // The display text must never paint over the chevron or outside the
        // control — combo box text is always interior-clipped like MewUI's.
        let text_clip = Rect::new(
            bounds.x0 + 2.0,
            bounds.y0,
            (bounds.x1 - 22.0).max(bounds.x0 + 2.0),
            bounds.y1,
        );
        cx.with_clip(text_clip, |cx| {
            cx.draw_text(
                display_text,
                Point::new(bounds.x0 + 10.0, bounds.y0 + 7.0),
                14.0,
                theme.text,
            );
        });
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
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(*pos) => {
                self.open_dropdown(cx, bounds);
                Propagation::Stop
            }
            Event::TextInput(ch) if self.editable && state.contains(NodeFlags::FOCUSED) => {
                self.filter_query.update(|query| query.push_str(ch));
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Backspace,
                ..
            } if self.editable && state.contains(NodeFlags::FOCUSED) => {
                self.filter_query.update(|query| {
                    query.pop();
                });
                cx.request_paint();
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
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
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
