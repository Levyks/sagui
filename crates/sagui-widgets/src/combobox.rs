use crate::menu::{MenuItem, popup_menu};
use crate::metrics::{CONTROL_FONT_SIZE, CONTROL_PADDING_Y};
use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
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
    modifiers: sagui_core::tree::Modifiers,
    selected: RwSignal<usize>,
    items: ReactiveProp<Vec<String>>,
    width: ReactiveProp<f64>,
    editable: ReactiveProp<bool>,
    item_formatter: Option<ItemFormatFn>,
}

/// Creates a dropdown `ComboBox` bound to a reactive `selected` index.
pub fn combo_box(selected: RwSignal<usize>, items: impl IntoReactive<Vec<String>>) -> ComboBox {
    ComboBox {
        modifiers: Default::default(),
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
        self.hug_width()
    }

    /// Makes the box a text field that filters the dropdown while typing. Leaving it selects
    /// the item whose name was typed in full, or else shows the selected item again.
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
    /// The text field of an editable box: the selected item, or what the user typed.
    editor: SingleLineEditor,
    typed: bool,
    /// What the dropdown is filtered by: the typed text, or empty.
    filter_query: RwSignal<String>,
    /// Counts dropdown choices, to notice choosing the item that is selected already.
    picked: RwSignal<u64>,
    seen_picked: u64,
    item_formatter: Option<ItemFormatFn>,
}

impl ComboBox {
    common_modifiers!();
    common_height!();
    common_size!();
}
impl View for ComboBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let mut editor = SingleLineEditor::new(
                RwSignal::new(String::new()),
                CONTROL_FONT_SIZE,
                Insets::new(10.0, CONTROL_PADDING_Y, 10.0, CONTROL_PADDING_Y),
            );
            editor.right_reserve = ComboBoxWidget::CHEVRON_WIDTH;
            tree.insert_widget(
                ComboBoxWidget {
                    editor,
                    typed: false,
                    picked: RwSignal::new(0),
                    seen_picked: 0,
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
        };
        modifiers.apply(tree, id)
    }
}

impl ComboBoxWidget {
    const CHEVRON_WIDTH: f64 = 24.0;

    fn selected_text(&self) -> String {
        self.items
            .get(self.cached_selected)
            .map(|s| self.format_item(self.cached_selected, s))
            .unwrap_or_default()
    }

    /// Puts the selected item into the text field, dropping what was typed.
    fn show_selected(&mut self, text: String) {
        self.typed = false;
        self.set_query(String::new());
        if text != self.editor.cached_text() {
            self.editor.buf.load(text);
            // Typing replaces the old selection instead of appending to it.
            self.editor.buf.select_all();
        }
    }

    fn set_query(&self, query: String) {
        if self.filter_query.get_untracked() != query {
            self.filter_query.set(query);
        }
    }

    fn text_edited(&mut self) {
        self.typed = true;
        self.set_query(self.editor.cached_text().to_owned());
    }

    fn commit(&mut self, cx: &mut Cx<'_>) {
        if !self.typed {
            return;
        }
        let text = self.editor.cached_text().to_lowercase();
        let found = self.items.iter().enumerate().position(|(i, item)| {
            item.to_lowercase() == text || self.format_item(i, item).to_lowercase() == text
        });
        if let Some(index) = found {
            self.selected.set(index);
            self.cached_selected = index;
            self.cached_selected_key = self.items.get(index).cloned();
        }
        self.show_selected(self.selected_text());
        let font_size = self.editor.font_size;
        self.editor.measure(|s| cx.measure_text(s, font_size));
        cx.request_layout();
    }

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

    fn paint_chevron(&self, cx: &mut PaintCx<'_>, bounds: Rect) {
        let color = cx.theme().colors.muted;
        crate::icons::draw_chevron_down(
            cx,
            Point::new(bounds.x1 - 14.0, bounds.y0 + bounds.height() * 0.5),
            color,
        );
    }

    fn editable_event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let focused = state.contains(NodeFlags::FOCUSED);
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.open_dropdown(cx, bounds);
                let on_chevron = pos.x >= bounds.x1 - Self::CHEVRON_WIDTH;
                if std::mem::take(&mut self.editor.fresh_focus) || on_chevron {
                    // The first click keeps everything selected, ready to type a search.
                    cx.request_paint();
                    return Propagation::Stop;
                }
            }
            Event::KeyDown {
                key: Key::Down | Key::Up | Key::Enter,
                modifiers,
            } if focused && (modifiers - Modifiers::ALT).is_empty() => {
                self.open_dropdown(cx, bounds);
                return Propagation::Stop;
            }
            Event::FocusLost => self.commit(cx),
            _ => {}
        }
        let before = self.editor.cached_text().to_owned();
        let propagation = self.editor.handle_event(cx, event, bounds, state);
        if before != self.editor.cached_text() {
            self.text_edited();
        }
        propagation
    }

    fn open_dropdown(&self, cx: &mut Cx<'_>, bounds: Rect) {
        let selected = self.selected;
        let picked = self.picked;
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
                        picked.update(|n| *n = n.wrapping_add(1));
                    })
                })
                .collect::<Vec<MenuItem>>()
        };
        cx.popup(popup_menu(menu_items).min_width(bounds.width()))
            .gap(2.0)
            .open();
    }
}

impl Widget for ComboBoxWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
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
        let (text_changed, text_deps) = self.editor.update_reactive();
        if text_changed {
            // Edited from the context menu.
            self.text_edited();
        }
        let ((changed, shown), mut deps) = reactive::track_reads(|| {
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
            let picked = self.picked.get();
            let was_picked = std::mem::replace(&mut self.seen_picked, picked) != picked;
            let shown = self.editable.then(|| self.selected_text());
            let refresh = !self.typed || selection_changed || was_picked;
            (
                items_changed | self.layout_changed | editable_changed | selection_changed,
                shown.filter(|_| refresh),
            )
        });
        let mut changed = changed | text_changed;
        if let Some(text) = shown
            && (self.typed || text != self.editor.cached_text())
        {
            self.show_selected(text);
            self.layout_changed = true;
            changed = true;
        }
        self.layout_changed |= text_changed;
        deps.extend(text_deps);
        (changed, deps)
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.editor.arrange(bounds);
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        self.editor.tick(now)
    }

    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        self.editable.then(|| self.editor.caret_rect(bounds))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if self.editable {
            let font_size = self.editor.font_size;
            self.editor.measure(|s| cx.measure_text(s, font_size));
        }
        let h = cx.measure_text("Ag", CONTROL_FONT_SIZE).height + 2.0 * CONTROL_PADDING_Y;
        constraints.constrain(Size::new(
            self.width.min(constraints.max.width),
            h.max(f64::from(cx.theme().input.height)),
        ))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        if self.editable {
            self.editor.paint(cx, bounds, state, "");
            self.paint_chevron(cx, bounds);
            return;
        }
        let rr = RoundedRect::from_rect(bounds, 5.0);
        cx.fill_rounded_rect(rr, theme.colors.surface);
        let (border_color, border_w) = if state.contains(NodeFlags::FOCUSED) {
            (theme.colors.accent, 2.0)
        } else if state.contains(NodeFlags::HOVERED) {
            (theme.colors.muted, 1.25)
        } else {
            (theme.colors.field, 1.0)
        };
        cx.stroke_rounded_rect(rr, border_color, border_w);

        let display_text = self.selected_text();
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
                theme.colors.text,
            );
        });
        self.paint_chevron(cx, bounds);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if self.editable {
            return self.editable_event(cx, event, bounds, state);
        }
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(*pos) => {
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
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::ComboBox);
        node.set_has_popup(sagui_core::accesskit::HasPopup::Menu);
        if let Some(current) = self.items.get(self.cached_selected) {
            node.set_value(self.format_item(self.cached_selected, current));
        }
        node.add_action(sagui_core::accesskit::Action::Click);
        node.add_action(sagui_core::accesskit::Action::Expand);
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
        if matches!(
            req.action,
            sagui_core::accesskit::Action::Click | sagui_core::accesskit::Action::Expand
        ) {
            self.open_dropdown(cx, bounds);
        }
    }
}
