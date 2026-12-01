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

pub struct MultiLineTextBox {
    text: RwSignal<String>,
    placeholder: String,
    font_size: f64,
    width: f64,
    height: f64,
    padding: Insets,
    out_id: Option<*mut NodeId>,
}

/// Creates a multi-line editable `MultiLineTextBox` with newline support, arrow navigation,
/// mouse-wheel scrolling, selection, and clipboard (`Ctrl+A/C/X/V`).
pub fn multi_line_text_box(text: RwSignal<String>) -> MultiLineTextBox {
    MultiLineTextBox {
        text,
        placeholder: String::new(),
        font_size: 14.0,
        width: 320.0,
        height: 110.0,
        padding: Insets::new(10.0, 8.0, 10.0, 8.0),
        out_id: None,
    }
}

impl MultiLineTextBox {
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct MultiLineTextBoxWidget {
    text: RwSignal<String>,
    cached_text: String,
    placeholder: String,
    font_size: f64,
    width: f64,
    height: f64,
    padding: Insets,
    caret: usize,
    anchor: usize,
    scroll_y: f64,
    line_height: f64,
    /// Per-line `(start_char_idx, text, x_offsets)`
    lines: Vec<(usize, String, Vec<f64>)>,
    undo_stack: Vec<(String, usize)>,
    redo_stack: Vec<(String, usize)>,
}

impl View for MultiLineTextBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let initial_len = self.text.with(|s| s.chars().count());
        let id = tree.insert_widget(
            MultiLineTextBoxWidget {
                text: self.text,
                cached_text: String::new(),
                placeholder: self.placeholder,
                font_size: self.font_size,
                width: self.width,
                height: self.height,
                padding: self.padding,
                caret: initial_len,
                anchor: initial_len,
                scroll_y: 0.0,
                line_height: self.font_size * 1.35,
                lines: Vec::new(),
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

impl MultiLineTextBoxWidget {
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

    fn rebuild_lines(&mut self, measure: impl Fn(&str) -> Size) {
        self.lines.clear();
        self.line_height = (measure("Ag").height * 1.1).max(self.font_size * 1.3);
        let mut char_pos = 0usize;
        for part in self.cached_text.split('\n') {
            let mut xs = vec![0.0];
            let mut prefix = String::with_capacity(part.len());
            for ch in part.chars() {
                prefix.push(ch);
                xs.push(measure(&prefix).width);
            }
            let len = part.chars().count();
            self.lines.push((char_pos, part.to_owned(), xs));
            char_pos += len + 1;
        }
        if self.lines.is_empty() {
            self.lines.push((0, String::new(), vec![0.0]));
        }
    }

    /// Returns `(line_idx, col_in_line)` for a global char index.
    fn line_and_col(&self, char_idx: usize) -> (usize, usize) {
        for (i, (start, line, _)) in self.lines.iter().enumerate() {
            let end = start + line.chars().count();
            if char_idx <= end {
                return (i, char_idx.saturating_sub(*start));
            }
        }
        let last = self.lines.len().saturating_sub(1);
        let col = self.lines.get(last).map(|(_, l, _)| l.chars().count()).unwrap_or(0);
        (last, col)
    }

    fn hit_char_index(&self, local_x: f64, local_y: f64) -> usize {
        if self.lines.is_empty() {
            return 0;
        }
        let row = (((local_y + self.scroll_y) / self.line_height).floor() as isize)
            .clamp(0, (self.lines.len() - 1) as isize) as usize;
        let (start, _, xs) = &self.lines[row];
        if xs.len() <= 1 || local_x <= 0.0 {
            return *start;
        }
        for i in 0..xs.len() - 1 {
            let mid = (xs[i] + xs[i + 1]) * 0.5;
            if local_x < mid {
                return start + i;
            }
        }
        start + xs.len() - 1
    }
}

impl Widget for MultiLineTextBoxWidget {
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
        self.rebuild_lines(|s| cx.measure_text(s, font_size));
        Size::new(
            self.width.min(constraints.max.width),
            self.height.min(constraints.max.height),
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.surface_bg);
        let (border_color, border_w) = if state.contains(NodeFlags::FOCUSED) {
            (theme.accent, 2.0)
        } else if state.contains(NodeFlags::HOVERED) {
            (theme.muted_text, 1.25)
        } else {
            (theme.border, 1.0)
        };
        cx.stroke_rounded_rect(rr, border_color, border_w);

        let inner_clip = Rect::new(
            bounds.x0 + 2.0,
            bounds.y0 + 2.0,
            (bounds.x1 - 2.0).max(bounds.x0 + 2.0),
            (bounds.y1 - 2.0).max(bounds.y0 + 2.0),
        );
        let text_x = bounds.x0 + self.padding.x0;
        let base_y = bounds.y0 + self.padding.y0 - self.scroll_y;

        cx.with_clip(inner_clip, |cx| {
            if self.cached_text.is_empty() && !self.placeholder.is_empty() {
                cx.draw_text(
                    self.placeholder.clone(),
                    Point::new(text_x, base_y),
                    self.font_size,
                    theme.muted_text,
                );
            } else {
                let sel = self.selection_chars();
                for (i, (start, line, xs)) in self.lines.iter().enumerate() {
                    let y = base_y + i as f64 * self.line_height;
                    let line_len = line.chars().count();
                    if let Some((s0, s1)) = sel {
                        if state.contains(NodeFlags::FOCUSED) {
                            let end = start + line_len;
                            let hi0 = s0.max(*start);
                            let hi1 = s1.min(end);
                            if hi0 < hi1 {
                                let x0 = text_x + xs.get(hi0 - start).copied().unwrap_or(0.0);
                                let x1 = text_x + xs.get(hi1 - start).copied().unwrap_or(0.0);
                                cx.fill_rect(
                                    Rect::new(x0, y, x1, y + self.line_height),
                                    Color::rgba(59, 130, 246, 90),
                                );
                            }
                        }
                    }
                    cx.draw_text(line.clone(), Point::new(text_x, y), self.font_size, theme.text);
                }
            }

            if state.contains(NodeFlags::FOCUSED) {
                let (row, col) = self.line_and_col(self.caret);
                let cx_pos = text_x
                    + self
                        .lines
                        .get(row)
                        .and_then(|(_, _, xs)| xs.get(col).copied())
                        .unwrap_or(0.0);
                let cy_pos = base_y + row as f64 * self.line_height;
                cx.fill_rect(
                    Rect::new(cx_pos, cy_pos + 1.0, cx_pos + 1.5, cy_pos + self.line_height - 2.0),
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
                        let clean: String = clip
                            .replace("\r\n", "\n")
                            .chars()
                            .filter(|&c| !c.is_control() || c == '\n')
                            .collect();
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
                self.rebuild_lines(|s| cx.measure_text(s, font_size));
                let idx = self.hit_char_index(
                    pos.x - (bounds.x0 + self.padding.x0),
                    pos.y - (bounds.y0 + self.padding.y0),
                );
                self.caret = idx;
                self.anchor = idx;
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                let idx = self.hit_char_index(
                    pos.x - (bounds.x0 + self.padding.x0),
                    pos.y - (bounds.y0 + self.padding.y0),
                );
                if idx != self.caret {
                    self.caret = idx;
                    cx.request_paint();
                }
                Propagation::Stop
            }
            Event::PointerWheel { delta_y, .. } => {
                let content_h = self.lines.len() as f64 * self.line_height + self.padding.y_value();
                let max_scroll = (content_h - bounds.height()).max(0.0);
                if max_scroll > 0.0 {
                    self.scroll_y = (self.scroll_y - delta_y * self.line_height * 2.0).clamp(0.0, max_scroll);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::TextInput(s) if state.contains(NodeFlags::FOCUSED) => {
                let filtered: String = s
                    .chars()
                    .filter(|&c| !c.is_control() || c == '\n')
                    .collect();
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
                                let clean = clip.replace("\r\n", "\n");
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
                    Key::Enter => {
                        self.replace_selection("\n");
                        cx.request_layout();
                        Propagation::Stop
                    }
                    Key::Left => {
                        if self.caret > 0 {
                            self.caret -= 1;
                            if !shift {
                                self.anchor = self.caret;
                            }
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Right => {
                        if self.caret < self.char_len() {
                            self.caret += 1;
                            if !shift {
                                self.anchor = self.caret;
                            }
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Up => {
                        let (row, col) = self.line_and_col(self.caret);
                        if row > 0 {
                            let (start, prev_line, _) = &self.lines[row - 1];
                            self.caret = start + col.min(prev_line.chars().count());
                            if !shift {
                                self.anchor = self.caret;
                            }
                            cx.request_paint();
                        }
                        Propagation::Stop
                    }
                    Key::Down => {
                        let (row, col) = self.line_and_col(self.caret);
                        if row + 1 < self.lines.len() {
                            let (start, next_line, _) = &self.lines[row + 1];
                            self.caret = start + col.min(next_line.chars().count());
                            if !shift {
                                self.anchor = self.caret;
                            }
                            cx.request_paint();
                        }
                        Propagation::Stop
                    }
                    Key::Home => {
                        let (row, _) = self.line_and_col(self.caret);
                        if let Some((start, _, _)) = self.lines.get(row) {
                            self.caret = *start;
                            if !shift {
                                self.anchor = self.caret;
                            }
                            cx.request_paint();
                        }
                        Propagation::Stop
                    }
                    Key::End => {
                        let (row, _) = self.line_and_col(self.caret);
                        if let Some((start, line, _)) = self.lines.get(row) {
                            self.caret = start + line.chars().count();
                            if !shift {
                                self.anchor = self.caret;
                            }
                            cx.request_paint();
                        }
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
        let mut node =
            sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::MultilineTextInput);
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
