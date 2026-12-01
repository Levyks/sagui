//! Masked password input control (`PasswordBox`) with clickable Show/Hide toggle.

use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct PasswordBox {
    text: RwSignal<String>,
    placeholder: String,
    font_size: f64,
    width: f64,
    padding: Insets,
    mask_char: char,
    out_id: Option<*mut NodeId>,
}

/// Creates a masked single-line `PasswordBox` with a built-in Show/Hide toggle button.
pub fn password_box(text: RwSignal<String>) -> PasswordBox {
    PasswordBox {
        text,
        placeholder: String::new(),
        font_size: 14.0,
        width: 240.0,
        padding: Insets::new(10.0, 7.0, 10.0, 7.0),
        mask_char: '•',
        out_id: None,
    }
}

impl PasswordBox {
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    pub fn mask_char(mut self, ch: char) -> Self {
        self.mask_char = ch;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct PasswordBoxWidget {
    text: RwSignal<String>,
    cached_text: String,
    placeholder: String,
    font_size: f64,
    width: f64,
    padding: Insets,
    mask_char: char,
    revealed: bool,
    caret: usize,
    anchor: usize,
    char_x: Vec<f64>,
    line_height: f64,
    toggle_width: f64,
}

impl View for PasswordBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let initial_len = self.text.with(|s| s.chars().count());
        let id = tree.insert_widget(
            PasswordBoxWidget {
                text: self.text,
                cached_text: String::new(),
                placeholder: self.placeholder,
                font_size: self.font_size,
                width: self.width,
                padding: self.padding,
                mask_char: self.mask_char,
                revealed: false,
                caret: initial_len,
                anchor: initial_len,
                char_x: vec![0.0],
                line_height: self.font_size * 1.25,
                toggle_width: 44.0,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl PasswordBoxWidget {
    fn display_text(&self) -> String {
        if self.revealed {
            self.cached_text.clone()
        } else {
            self.mask_char
                .to_string()
                .repeat(self.cached_text.chars().count())
        }
    }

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

    fn replace_selection(&mut self, replacement: &str) {
        self.clamp_indices();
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

    fn toggle_rect(&self, bounds: Rect) -> Rect {
        Rect::new(
            (bounds.x1 - self.toggle_width).max(bounds.x0),
            bounds.y0 + 2.0,
            bounds.x1 - 2.0,
            bounds.y1 - 2.0,
        )
    }

    fn recompute_char_offsets(&mut self, measure: impl Fn(&str) -> Size) {
        let disp = self.display_text();
        self.char_x.clear();
        self.char_x.push(0.0);
        let mut prefix = String::with_capacity(disp.len());
        for ch in disp.chars() {
            prefix.push(ch);
            self.char_x.push(measure(&prefix).width);
        }
        self.line_height = measure("Ag").height;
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
}

impl Widget for PasswordBoxWidget {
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

        let toggle = self.toggle_rect(bounds);
        let text_x = bounds.x0 + self.padding.x0;
        let text_y = bounds.y0 + (bounds.height() - self.line_height) * 0.5;
        let inner_clip = Rect::new(
            bounds.x0 + 2.0,
            bounds.y0 + 2.0,
            (toggle.x0 - 2.0).max(bounds.x0 + 2.0),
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
                    self.display_text(),
                    Point::new(text_x, text_y),
                    self.font_size,
                    theme.text,
                );
            }

            if state.contains(NodeFlags::FOCUSED) {
                let cx_pos = text_x + self.char_x.get(self.caret).copied().unwrap_or(0.0);
                cx.fill_rect(
                    Rect::new(
                        cx_pos,
                        text_y + 1.0,
                        cx_pos + 1.5,
                        text_y + self.line_height - 1.0,
                    ),
                    theme.text,
                );
            }
        });

        // Show / Hide toggle label
        let lbl = if self.revealed { "Hide" } else { "Show" };
        let lbl_size = 11.5;
        let ly = bounds.y0 + (bounds.height() - lbl_size * 1.2) * 0.5;
        cx.draw_text(lbl, Point::new(toggle.x0 + 6.0, ly), lbl_size, theme.accent);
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
            } => {
                if self.toggle_rect(bounds).contains(*pos) {
                    self.revealed = !self.revealed;
                    let font_size = self.font_size;
                    self.recompute_char_offsets(|s| cx.measure_text(s, font_size));
                    cx.request_paint();
                    return Propagation::Stop;
                }
                let font_size = self.font_size;
                self.recompute_char_offsets(|s| cx.measure_text(s, font_size));
                let idx = self.hit_char_index(pos.x - (bounds.x0 + self.padding.x0));
                self.caret = idx;
                self.anchor = idx;
                cx.request_paint();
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
                let ctrl =
                    modifiers.contains(Modifiers::CTRL) || modifiers.contains(Modifiers::META);

                if ctrl {
                    match key {
                        Key::Char('a') | Key::Char('A') => {
                            self.anchor = 0;
                            self.caret = self.char_len();
                            cx.request_paint();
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
                        _ => {}
                    }
                }

                match key {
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
            sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::PasswordInput);
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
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
