use crate::menu::{MenuItem, popup_menu};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct TextBox {
    text: RwSignal<String>,
    placeholder: String,
    font_size: f64,
    width: f64,
    padding: Insets,
    out_id: Option<*mut NodeId>,
}

/// Creates a single-line editable `TextBox` with caret, selection, and clipboard support.
pub fn text_box(text: RwSignal<String>) -> TextBox {
    TextBox {
        text,
        placeholder: String::new(),
        font_size: 14.0,
        width: 240.0,
        padding: Insets::new(10.0, 7.0, 10.0, 7.0),
        out_id: None,
    }
}

impl TextBox {
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }

    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct TextBoxWidget {
    text: RwSignal<String>,
    cached_text: String,
    placeholder: String,
    font_size: f64,
    width: f64,
    padding: Insets,
    /// Caret index in `char` units (0..=chars.len()).
    caret: usize,
    /// Selection anchor in `char` units (when `anchor != caret`, text between them is selected).
    anchor: usize,
    /// Cached x-offsets for each char boundary (`len = chars + 1`), updated in `measure`.
    char_x: Vec<f64>,
    line_height: f64,
    undo_stack: Vec<(String, usize)>,
    redo_stack: Vec<(String, usize)>,
}

impl View for TextBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let initial_len = self.text.with(|s| s.chars().count());
        let id = tree.insert_widget(
            TextBoxWidget {
                text: self.text,
                cached_text: String::new(),
                placeholder: self.placeholder,
                font_size: self.font_size,
                width: self.width,
                padding: self.padding,
                caret: initial_len,
                anchor: initial_len,
                char_x: vec![0.0],
                line_height: self.font_size * 1.25,
                undo_stack: Vec::new(),
                redo_stack: Vec::new(),
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl TextBoxWidget {
    fn char_len(&self) -> usize {
        self.cached_text.chars().count()
    }

    fn clamp_indices(&mut self) {
        let len = self.char_len();
        self.caret = self.caret.min(len);
        self.anchor = self.anchor.min(len);
    }

    fn selection_chars(&self) -> Option<(usize, usize)> {
        if self.caret == self.anchor {
            None
        } else {
            Some((self.caret.min(self.anchor), self.caret.max(self.anchor)))
        }
    }

    fn char_to_byte(s: &str, char_idx: usize) -> usize {
        s.char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(s.len())
    }

    fn selected_slice(&self) -> Option<String> {
        let (start, end) = self.selection_chars()?;
        let b0 = Self::char_to_byte(&self.cached_text, start);
        let b1 = Self::char_to_byte(&self.cached_text, end);
        Some(self.cached_text[b0..b1].to_owned())
    }

    fn replace_selection(&mut self, replacement: &str) {
        self.clamp_indices();
        if self.undo_stack.len() >= 100 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push((self.cached_text.clone(), self.caret));
        self.redo_stack.clear();
        let (start, end) = (self.caret.min(self.anchor), self.caret.max(self.anchor));
        let mut next = self.cached_text.clone();
        let b0 = Self::char_to_byte(&next, start);
        let b1 = Self::char_to_byte(&next, end);
        next.replace_range(b0..b1, replacement);
        let new_caret = start + replacement.chars().count();
        self.caret = new_caret;
        self.anchor = new_caret;
        self.cached_text = next.clone();
        self.text.set(next);
    }

    fn undo(&mut self) -> bool {
        if let Some((prev_text, prev_caret)) = self.undo_stack.pop() {
            self.redo_stack.push((self.cached_text.clone(), self.caret));
            self.cached_text = prev_text.clone();
            self.caret = prev_caret.min(self.char_len());
            self.anchor = self.caret;
            self.text.set(prev_text);
            true
        } else {
            false
        }
    }

    fn redo(&mut self) -> bool {
        if let Some((next_text, next_caret)) = self.redo_stack.pop() {
            self.undo_stack.push((self.cached_text.clone(), self.caret));
            self.cached_text = next_text.clone();
            self.caret = next_caret.min(self.char_len());
            self.anchor = self.caret;
            self.text.set(next_text);
            true
        } else {
            false
        }
    }

    fn hit_char_index(&self, local_x: f64) -> usize {
        if self.char_x.len() <= 1 || local_x <= 0.0 {
            return 0;
        }
        for i in 0..self.char_x.len() - 1 {
            let mid = (self.char_x[i] + self.char_x[i + 1]) * 0.5;
            if local_x < mid {
                return i;
            }
        }
        self.char_x.len() - 1
    }

    fn recompute_char_offsets(&mut self, measure: impl Fn(&str) -> Size) {
        self.char_x.clear();
        self.char_x.push(0.0);
        let mut prefix = String::with_capacity(self.cached_text.len());
        for ch in self.cached_text.chars() {
            prefix.push(ch);
            self.char_x.push(measure(&prefix).width);
        }
        self.line_height = measure("Ag").height;
    }
}

impl Widget for TextBoxWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.text.get());
        let changed = next != self.cached_text;
        if changed {
            self.cached_text = next;
            self.clamp_indices();
        }
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let font_size = self.font_size;
        self.recompute_char_offsets(|s| cx.measure_text(s, font_size));
        let w = self.width.min(constraints.max.width);
        let h = self.line_height + self.padding.y_value();
        Size::new(w, h)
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

        let text_x = bounds.x0 + self.padding.x0;
        let text_y = bounds.y0 + (bounds.height() - self.line_height) * 0.5;
        let inner_clip = Rect::new(
            bounds.x0 + 2.0,
            bounds.y0 + 2.0,
            (bounds.x1 - 2.0).max(bounds.x0 + 2.0),
            (bounds.y1 - 2.0).max(bounds.y0 + 2.0),
        );

        cx.with_clip(inner_clip, |cx| {
            if let Some((s, e)) = self.selection_chars() {
                if state.contains(NodeFlags::FOCUSED) {
                    let sx0 = text_x + self.char_x.get(s).copied().unwrap_or(0.0);
                    let sx1 = text_x + self.char_x.get(e).copied().unwrap_or(0.0);
                    cx.fill_rect(
                        Rect::new(sx0, text_y, sx1, text_y + self.line_height),
                        Color::rgba(59, 130, 246, 90),
                    );
                }
            }

            if self.cached_text.is_empty() && !self.placeholder.is_empty() {
                cx.draw_text(
                    self.placeholder.clone(),
                    Point::new(text_x, text_y),
                    self.font_size,
                    theme.muted_text,
                );
            } else {
                cx.draw_text(
                    self.cached_text.clone(),
                    Point::new(text_x, text_y),
                    self.font_size,
                    theme.text,
                );
            }

            if state.contains(NodeFlags::FOCUSED) {
                let cx_pos = text_x + self.char_x.get(self.caret).copied().unwrap_or(0.0);
                cx.fill_rect(
                    Rect::new(cx_pos, text_y + 1.0, cx_pos + 1.5, text_y + self.line_height - 1.0),
                    theme.text,
                );
            }
        });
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
                button: MouseButton::Right,
                ..
            } => {
                let text_sig = self.text;
                let selected = self.selected_slice();
                let sel_range = self.selection_chars();
                let caret = self.caret;
                let mut items = Vec::new();

                if let Some(sel) = selected.clone() {
                    let (a, b) = sel_range.unwrap();
                    let sel_cut = sel.clone();
                    items.push(MenuItem::action("Cut", move |cx| {
                        cx.clipboard_set(&sel_cut);
                        text_sig.update(|s| {
                            let ba = s.char_indices().nth(a).map(|(i, _)| i).unwrap_or(s.len());
                            let bb = s.char_indices().nth(b).map(|(i, _)| i).unwrap_or(s.len());
                            s.replace_range(ba..bb, "");
                        });
                    }));
                    items.push(MenuItem::action("Copy", move |cx| {
                        cx.clipboard_set(&sel);
                    }));
                } else {
                    items.push(MenuItem::disabled("Cut"));
                    items.push(MenuItem::disabled("Copy"));
                }

                items.push(MenuItem::action("Paste", move |cx| {
                    if let Some(clip) = cx.clipboard_get() {
                        let clean: String = clip.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() {
                            let (a, b) = sel_range.unwrap_or((caret, caret));
                            text_sig.update(|s| {
                                let ba = s.char_indices().nth(a).map(|(i, _)| i).unwrap_or(s.len());
                                let bb = s.char_indices().nth(b).map(|(i, _)| i).unwrap_or(s.len());
                                s.replace_range(ba..bb, &clean);
                            });
                        }
                    }
                }));

                cx.open_popup(*pos, popup_menu(items).min_width(130.0));
                Propagation::Stop
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let font_size = self.font_size;
                self.recompute_char_offsets(|s| cx.measure_text(s, font_size));
                let idx = self.hit_char_index(pos.x - (bounds.x0 + self.padding.x0));
                self.caret = idx;
                self.anchor = idx;
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                let idx = self.hit_char_index(pos.x - (bounds.x0 + self.padding.x0));
                if idx != self.caret {
                    self.caret = idx;
                    cx.request_paint();
                }
                Propagation::Stop
            }
            Event::TextInput(s) if state.contains(NodeFlags::FOCUSED) => {
                let filtered: String = s.chars().filter(|c| !c.is_control()).collect();
                if !filtered.is_empty() {
                    self.replace_selection(&filtered);
                    cx.request_layout();
                }
                Propagation::Stop
            }
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                let shift = modifiers.contains(Modifiers::SHIFT);
                let ctrl = modifiers.contains(Modifiers::CTRL) || modifiers.contains(Modifiers::META);

                if ctrl {
                    match key {
                        Key::Char('a') | Key::Char('A') => {
                            self.anchor = 0;
                            self.caret = self.char_len();
                            cx.request_paint();
                            return Propagation::Stop;
                        }
                        Key::Char('c') | Key::Char('C') => {
                            if let Some(sel) = self.selected_slice() {
                                cx.clipboard_set(&sel);
                            }
                            return Propagation::Stop;
                        }
                        Key::Char('x') | Key::Char('X') => {
                            if let Some(sel) = self.selected_slice() {
                                cx.clipboard_set(&sel);
                                self.replace_selection("");
                                cx.request_layout();
                            }
                            return Propagation::Stop;
                        }
                        Key::Char('v') | Key::Char('V') => {
                            if let Some(clip) = cx.clipboard_get() {
                                let clean: String =
                                    clip.chars().filter(|c| !c.is_control()).collect();
                                if !clean.is_empty() {
                                    self.replace_selection(&clean);
                                    cx.request_layout();
                                }
                            }
                            return Propagation::Stop;
                        }
                        Key::Char('z') | Key::Char('Z') => {
                            let changed = if shift { self.redo() } else { self.undo() };
                            if changed {
                                cx.request_layout();
                            }
                            return Propagation::Stop;
                        }
                        Key::Char('y') | Key::Char('Y') => {
                            if self.redo() {
                                cx.request_layout();
                            }
                            return Propagation::Stop;
                        }
                        _ => {}
                    }
                }

                match key {
                    Key::Left => {
                        if !shift && self.selection_chars().is_some() {
                            self.caret = self.caret.min(self.anchor);
                            self.anchor = self.caret;
                        } else if self.caret > 0 {
                            self.caret -= 1;
                            if !shift {
                                self.anchor = self.caret;
                            }
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Right => {
                        let len = self.char_len();
                        if !shift && self.selection_chars().is_some() {
                            self.caret = self.caret.max(self.anchor);
                            self.anchor = self.caret;
                        } else if self.caret < len {
                            self.caret += 1;
                            if !shift {
                                self.anchor = self.caret;
                            }
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Home => {
                        self.caret = 0;
                        if !shift {
                            self.anchor = 0;
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::End => {
                        self.caret = self.char_len();
                        if !shift {
                            self.anchor = self.caret;
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Backspace => {
                        if self.selection_chars().is_some() {
                            self.replace_selection("");
                            cx.request_layout();
                        } else if self.caret > 0 {
                            self.anchor = self.caret - 1;
                            self.replace_selection("");
                            cx.request_layout();
                        }
                        Propagation::Stop
                    }
                    Key::Delete => {
                        if self.selection_chars().is_some() {
                            self.replace_selection("");
                            cx.request_layout();
                        } else if self.caret < self.char_len() {
                            self.anchor = self.caret + 1;
                            self.replace_selection("");
                            cx.request_layout();
                        }
                        Propagation::Stop
                    }
                    _ => Propagation::Continue,
                }
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::TextInput);
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
        node.set_value(self.cached_text.clone());
        node.add_action(sagui_core::accesskit::Action::SetValue);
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
        if state.contains(NodeFlags::DISABLED) {
            return;
        }
        if req.action == sagui_core::accesskit::Action::SetValue {
            if let Some(sagui_core::accesskit::ActionData::Value(val)) = &req.data {
                let s = val.to_string();
                self.caret = s.chars().count();
                self.anchor = self.caret;
                self.text.set(s);
                cx.request_layout();
            }
        }
    }
}
