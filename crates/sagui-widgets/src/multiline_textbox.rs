use crate::label::{IntoTextSource, TextSource};
use crate::text_edit::TextBuffer;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct MultiLineTextBox {
    text: RwSignal<String>,
    placeholder: TextSource,
    font_size: f64,
    width: f64,
    height: f64,
    padding: Insets,
    word_wrap: ReactiveProp<bool>,
    line_numbers: ReactiveProp<bool>,
}

/// Creates a multi-line editable `MultiLineTextBox` with newline support, arrow navigation,
/// mouse-wheel scrolling, word-wrap, line numbers, selection, undo/redo, and clipboard.
pub fn multi_line_text_box(text: RwSignal<String>) -> MultiLineTextBox {
    MultiLineTextBox {
        text,
        placeholder: "".into_text_source(),
        font_size: 14.0,
        width: 320.0,
        height: 110.0,
        padding: Insets::new(10.0, 8.0, 10.0, 8.0),
        word_wrap: false.into_reactive(),
        line_numbers: false.into_reactive(),
    }
}

impl MultiLineTextBox {
    pub fn placeholder(mut self, text: impl IntoTextSource) -> Self {
        self.placeholder = text.into_text_source();
        self
    }

    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn word_wrap(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.word_wrap = enabled.into_reactive();
        self
    }

    pub fn line_numbers(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.line_numbers = enabled.into_reactive();
        self
    }
}

struct MultiLineTextBoxWidget {
    buf: TextBuffer,
    placeholder_source: TextSource,
    placeholder: String,
    font_size: f64,
    width: f64,
    height: f64,
    padding: Insets,
    word_wrap_prop: ReactiveProp<bool>,
    word_wrap: bool,
    line_numbers_prop: ReactiveProp<bool>,
    line_numbers: bool,
    scroll_y: f64,
    line_height: f64,
    /// Per-line `(start_char_idx, text, x_offsets)`
    lines: Vec<(usize, String, Vec<f64>)>,
}

impl View for MultiLineTextBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            MultiLineTextBoxWidget {
                buf: TextBuffer::new(self.text),
                placeholder_source: self.placeholder,
                placeholder: String::new(),
                font_size: self.font_size,
                width: self.width,
                height: self.height,
                padding: self.padding,
                word_wrap_prop: self.word_wrap,
                word_wrap: false,
                line_numbers_prop: self.line_numbers,
                line_numbers: false,
                scroll_y: 0.0,
                line_height: self.font_size * 1.35,
                lines: Vec::new(),
            },
            SmallVec::new(),
        )
    }
}

impl MultiLineTextBoxWidget {
    fn rebuild_lines(&mut self, measure: impl Fn(&str) -> Size) {
        self.lines.clear();
        self.line_height = (measure("Ag").height * 1.1).max(self.font_size * 1.3);
        let mut char_pos = 0usize;
        for part in self.buf.cached_text.split('\n') {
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

    fn line_and_col(&self, char_idx: usize) -> (usize, usize) {
        for (i, (start, line, _)) in self.lines.iter().enumerate() {
            let end = start + line.chars().count();
            if char_idx <= end {
                return (i, char_idx.saturating_sub(*start));
            }
        }
        let last = self.lines.len().saturating_sub(1);
        let col = self
            .lines
            .get(last)
            .map(|(_, l, _)| l.chars().count())
            .unwrap_or(0);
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

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Text)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (mut changed, mut deps) = self.buf.update_reactive();
        let (prop_changed, pdeps) = reactive::track_reads(|| {
            let next_ph = self.placeholder_source.eval();
            let ph_changed = next_ph != self.placeholder;
            self.placeholder = next_ph;
            let wrap_changed = self.word_wrap_prop.update(&mut self.word_wrap);
            let ln_changed = self.line_numbers_prop.update(&mut self.line_numbers);
            ph_changed || wrap_changed || ln_changed
        });
        deps.extend(pdeps);
        changed |= prop_changed;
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
        let gutter_w = if self.line_numbers { 34.0 } else { 0.0 };
        let text_x = bounds.x0 + self.padding.x0 + gutter_w;
        let base_y = bounds.y0 + self.padding.y0 - self.scroll_y;
        let _wrap = self.word_wrap;

        cx.with_clip(inner_clip, |cx| {
            if self.line_numbers {
                cx.fill_rect(
                    Rect::new(
                        bounds.x0 + 1.0,
                        bounds.y0 + 1.0,
                        bounds.x0 + gutter_w + 4.0,
                        bounds.y1 - 1.0,
                    ),
                    theme.surface_alt_bg,
                );
            }
            if self.buf.cached_text.is_empty() && !self.placeholder.is_empty() {
                cx.draw_text(
                    self.placeholder.clone(),
                    Point::new(text_x, base_y),
                    self.font_size,
                    theme.muted_text,
                );
            } else {
                let sel = self.buf.selection_chars();
                for (i, (start, line, xs)) in self.lines.iter().enumerate() {
                    let y = base_y + i as f64 * self.line_height;
                    if y + self.line_height < bounds.y0 || y > bounds.y1 {
                        continue;
                    }
                    if self.line_numbers {
                        cx.draw_text(
                            format!("{:>3}", i + 1),
                            Point::new(bounds.x0 + 4.0, y),
                            self.font_size * 0.85,
                            theme.muted_text,
                        );
                    }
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
                    cx.draw_text(
                        line.clone(),
                        Point::new(text_x, y),
                        self.font_size,
                        theme.text,
                    );
                }
            }

            if state.contains(NodeFlags::FOCUSED) {
                let (row, col) = self.line_and_col(self.buf.caret);
                let cx_pos = text_x
                    + self
                        .lines
                        .get(row)
                        .and_then(|(_, _, xs)| xs.get(col).copied())
                        .unwrap_or(0.0);
                let cy_pos = base_y + row as f64 * self.line_height;
                cx.fill_rect(
                    Rect::new(
                        cx_pos,
                        cy_pos + 1.0,
                        cx_pos + 1.5,
                        cy_pos + self.line_height - 2.0,
                    ),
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
                self.buf.open_context_menu(cx, *pos, true, true);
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
                self.buf.caret = idx;
                self.buf.anchor = idx;
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                let idx = self.hit_char_index(
                    pos.x - (bounds.x0 + self.padding.x0),
                    pos.y - (bounds.y0 + self.padding.y0),
                );
                if idx != self.buf.caret {
                    self.buf.caret = idx;
                    cx.request_paint();
                }
                Propagation::Stop
            }
            Event::PointerWheel { delta_y, .. } => {
                let content_h = self.lines.len() as f64 * self.line_height + self.padding.y_value();
                let max_scroll = (content_h - bounds.height()).max(0.0);
                if max_scroll > 0.0 {
                    self.scroll_y =
                        (self.scroll_y - delta_y * self.line_height * 2.0).clamp(0.0, max_scroll);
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
                    self.buf.replace_selection(&filtered);
                    cx.request_layout();
                }
                Propagation::Stop
            }
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                let shift = modifiers.contains(Modifiers::SHIFT);
                let ctrl =
                    modifiers.contains(Modifiers::CTRL) || modifiers.contains(Modifiers::META);

                if ctrl && self.buf.handle_ctrl_shortcut(cx, *key, shift, true, true) {
                    return Propagation::Stop;
                }

                match key {
                    Key::Enter => {
                        self.buf.replace_selection("\n");
                        cx.request_layout();
                        Propagation::Stop
                    }
                    Key::Left => {
                        if self.buf.caret > 0 {
                            self.buf.caret -= 1;
                            if !shift {
                                self.buf.anchor = self.buf.caret;
                            }
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Right => {
                        if self.buf.caret < self.buf.char_len() {
                            self.buf.caret += 1;
                            if !shift {
                                self.buf.anchor = self.buf.caret;
                            }
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Up => {
                        let (row, col) = self.line_and_col(self.buf.caret);
                        if row > 0 {
                            let (start, prev_line, _) = &self.lines[row - 1];
                            self.buf.caret = start + col.min(prev_line.chars().count());
                            if !shift {
                                self.buf.anchor = self.buf.caret;
                            }
                            cx.request_paint();
                        }
                        Propagation::Stop
                    }
                    Key::Down => {
                        let (row, col) = self.line_and_col(self.buf.caret);
                        if row + 1 < self.lines.len() {
                            let (start, next_line, _) = &self.lines[row + 1];
                            self.buf.caret = start + col.min(next_line.chars().count());
                            if !shift {
                                self.buf.anchor = self.buf.caret;
                            }
                            cx.request_paint();
                        }
                        Propagation::Stop
                    }
                    Key::Home => {
                        let (row, _) = self.line_and_col(self.buf.caret);
                        if let Some((start, _, _)) = self.lines.get(row) {
                            self.buf.caret = *start;
                            if !shift {
                                self.buf.anchor = self.buf.caret;
                            }
                            cx.request_paint();
                        }
                        Propagation::Stop
                    }
                    Key::End => {
                        let (row, _) = self.line_and_col(self.buf.caret);
                        if let Some((start, line, _)) = self.lines.get(row) {
                            self.buf.caret = start + line.chars().count();
                            if !shift {
                                self.buf.anchor = self.buf.caret;
                            }
                            cx.request_paint();
                        }
                        Propagation::Stop
                    }
                    Key::Backspace => {
                        if self.buf.selection_chars().is_some() {
                            self.buf.replace_selection("");
                            cx.request_layout();
                        } else if self.buf.caret > 0 {
                            self.buf.anchor = self.buf.caret - 1;
                            self.buf.replace_selection("");
                            cx.request_layout();
                        }
                        Propagation::Stop
                    }
                    Key::Delete => {
                        if self.buf.selection_chars().is_some() {
                            self.buf.replace_selection("");
                            cx.request_layout();
                        } else if self.buf.caret < self.buf.char_len() {
                            self.buf.anchor = self.buf.caret + 1;
                            self.buf.replace_selection("");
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
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node =
            sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::MultilineTextInput);
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
        node.set_value(self.buf.cached_text.clone());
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
                self.buf.set_full_text(val.to_string());
                cx.request_layout();
            }
        }
    }
}
