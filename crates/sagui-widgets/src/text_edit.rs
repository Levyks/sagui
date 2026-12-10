//! Shared text editing core (`TextBuffer` + `SingleLineEditor`) used by `TextBox`,
//! `PasswordBox`, and `MultiLineTextBox`.

use crate::menu::{MenuItem, localized_popup_menu};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, ImeEvent, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::SignalId;
use sagui_core::localization::Message;
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags};

/// Shared reactive text buffer with caret, selection, bounded undo/redo, and context menu.
pub(crate) struct TextBuffer {
    pub text: RwSignal<String>,
    pub cached_text: String,
    pub caret: usize,
    pub anchor: usize,
    undo_stack: Vec<(String, usize)>,
    redo_stack: Vec<(String, usize)>,
}

impl TextBuffer {
    pub fn new(text: RwSignal<String>) -> Self {
        let initial_len = text.with(|s| s.chars().count());
        Self {
            text,
            cached_text: String::new(),
            caret: initial_len,
            anchor: initial_len,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn char_len(&self) -> usize {
        self.cached_text.chars().count()
    }

    pub fn clamp_indices(&mut self) {
        let len = self.char_len();
        self.caret = self.caret.min(len);
        self.anchor = self.anchor.min(len);
    }

    pub fn selection_chars(&self) -> Option<(usize, usize)> {
        if self.caret == self.anchor {
            None
        } else {
            Some((self.caret.min(self.anchor), self.caret.max(self.anchor)))
        }
    }

    pub fn char_to_byte(s: &str, char_idx: usize) -> usize {
        s.char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(s.len())
    }

    pub fn selected_slice(&self) -> Option<String> {
        let (start, end) = self.selection_chars()?;
        let b0 = Self::char_to_byte(&self.cached_text, start);
        let b1 = Self::char_to_byte(&self.cached_text, end);
        Some(self.cached_text[b0..b1].to_owned())
    }

    pub fn replace_selection(&mut self, replacement: &str) {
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

    pub fn set_full_text(&mut self, next: String) {
        self.caret = next.chars().count();
        self.anchor = self.caret;
        self.text.set(next);
    }

    pub fn undo(&mut self) -> bool {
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

    pub fn redo(&mut self) -> bool {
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

    pub fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.text.get());
        let changed = next != self.cached_text;
        if changed {
            self.cached_text = next;
            self.clamp_indices();
        }
        (changed, deps)
    }

    /// Opens the standard right-click Cut / Copy / Paste `PopupMenu`.
    pub fn open_context_menu(
        &self,
        cx: &mut Cx<'_>,
        pos: Point,
        allow_copy_cut: bool,
        allow_newlines: bool,
    ) {
        self.open_context_menu_with(cx, pos, allow_copy_cut, allow_newlines, true);
    }

    /// Like [`open_context_menu`](Self::open_context_menu); when `editable` is false, Cut
    /// and Paste are shown disabled and only Copy is actionable.
    pub fn open_context_menu_with(
        &self,
        cx: &mut Cx<'_>,
        pos: Point,
        allow_copy_cut: bool,
        allow_newlines: bool,
        editable: bool,
    ) {
        let text_sig = self.text;
        let selected = if allow_copy_cut {
            self.selected_slice()
        } else {
            None
        };
        let sel_range = self.selection_chars();
        let caret = self.caret;
        let mut items = Vec::new();

        if let Some(sel) = selected {
            let (a, b) = sel_range.unwrap();
            let sel_cut = sel.clone();
            if !editable {
                items.push((Message::Cut, MenuItem::disabled("")));
                items.push((
                    Message::Copy,
                    MenuItem::action("", move |cx| {
                        cx.clipboard_set(&sel);
                    }),
                ));
                items.push((Message::Paste, MenuItem::disabled("")));
                cx.open_popup(pos, localized_popup_menu(items).min_width(130.0));
                return;
            }
            items.push((
                Message::Cut,
                MenuItem::action("", move |cx| {
                    cx.clipboard_set(&sel_cut);
                    text_sig.update(|s| {
                        let ba = Self::char_to_byte(s, a);
                        let bb = Self::char_to_byte(s, b);
                        s.replace_range(ba..bb, "");
                    });
                }),
            ));
            items.push((
                Message::Copy,
                MenuItem::action("", move |cx| {
                    cx.clipboard_set(&sel);
                }),
            ));
        } else {
            items.push((Message::Cut, MenuItem::disabled("")));
            items.push((Message::Copy, MenuItem::disabled("")));
        }

        if !editable {
            items.push((Message::Paste, MenuItem::disabled("")));
            cx.open_popup(pos, localized_popup_menu(items).min_width(130.0));
            return;
        }

        items.push((
            Message::Paste,
            MenuItem::action("", move |cx| {
                if let Some(clip) = cx.clipboard_get() {
                    let clean: String = if allow_newlines {
                        clip.replace("\r\n", "\n")
                    } else {
                        clip.chars().filter(|c| !c.is_control()).collect()
                    };
                    if !clean.is_empty() {
                        let (a, b) = sel_range.unwrap_or((caret, caret));
                        text_sig.update(|s| {
                            let ba = Self::char_to_byte(s, a);
                            let bb = Self::char_to_byte(s, b);
                            s.replace_range(ba..bb, &clean);
                        });
                    }
                }
            }),
        ));

        cx.open_popup(pos, localized_popup_menu(items).min_width(130.0));
    }

    /// Handles shared Ctrl/Meta shortcuts (`A`, `C`, `X`, `V`, `Z`, `Y`).
    /// Returns `true` if handled.
    pub fn handle_ctrl_shortcut(
        &mut self,
        cx: &mut Cx<'_>,
        key: Key,
        shift: bool,
        allow_copy_cut: bool,
        allow_newlines: bool,
    ) -> bool {
        match key {
            Key::Char('a') | Key::Char('A') => {
                self.anchor = 0;
                self.caret = self.char_len();
                cx.request_paint();
                true
            }
            Key::Char('c') | Key::Char('C') if allow_copy_cut => {
                if let Some(sel) = self.selected_slice() {
                    cx.clipboard_set(&sel);
                }
                true
            }
            Key::Char('x') | Key::Char('X') if allow_copy_cut => {
                if let Some(sel) = self.selected_slice() {
                    cx.clipboard_set(&sel);
                    self.replace_selection("");
                    cx.request_layout();
                }
                true
            }
            Key::Char('v') | Key::Char('V') => {
                if let Some(clip) = cx.clipboard_get() {
                    let clean: String = if allow_newlines {
                        clip.replace("\r\n", "\n")
                    } else {
                        clip.chars().filter(|c| !c.is_control()).collect()
                    };
                    if !clean.is_empty() {
                        self.replace_selection(&clean);
                        cx.request_layout();
                    }
                }
                true
            }
            Key::Char('z') | Key::Char('Z') => {
                let changed = if shift { self.redo() } else { self.undo() };
                if changed {
                    cx.request_layout();
                }
                true
            }
            Key::Char('y') | Key::Char('Y') => {
                if self.redo() {
                    cx.request_layout();
                }
                true
            }
            _ => false,
        }
    }
}

pub(crate) struct SingleLineEditor {
    pub buf: TextBuffer,
    pub font_size: f64,
    pub padding: Insets,
    pub char_x: Vec<f64>,
    pub line_height: f64,
}

impl SingleLineEditor {
    pub fn new(text: RwSignal<String>, font_size: f64, padding: Insets) -> Self {
        Self {
            buf: TextBuffer::new(text),
            font_size,
            padding,
            char_x: vec![0.0],
            line_height: font_size * 1.25,
        }
    }

    pub fn cached_text(&self) -> &str {
        &self.buf.cached_text
    }

    pub fn set_full_text(&mut self, next: String) {
        self.buf.set_full_text(next);
    }

    pub fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.buf.update_reactive()
    }

    pub fn recompute_char_offsets(&mut self, display_text: &str, measure: impl Fn(&str) -> Size) {
        self.char_x.clear();
        self.char_x.push(0.0);
        let mut prefix = String::with_capacity(display_text.len());
        for ch in display_text.chars() {
            prefix.push(ch);
            self.char_x.push(measure(&prefix).width);
        }
        self.line_height = measure("Ag").height;
    }

    pub fn hit_char_index(&self, local_x: f64) -> usize {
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

    pub fn paint(
        &self,
        cx: &mut PaintCx<'_>,
        bounds: Rect,
        state: NodeFlags,
        display_text: &str,
        placeholder: &str,
        right_reserve: f64,
    ) {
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
        let clip_right = (bounds.x1 - 2.0 - right_reserve).max(bounds.x0 + 2.0);
        let inner_clip = Rect::new(
            bounds.x0 + 2.0,
            bounds.y0 + 2.0,
            clip_right,
            (bounds.y1 - 2.0).max(bounds.y0 + 2.0),
        );

        cx.with_clip(inner_clip, |cx| {
            if let Some((s, e)) = self.buf.selection_chars() {
                if state.contains(NodeFlags::FOCUSED) {
                    let sx0 = text_x + self.char_x.get(s).copied().unwrap_or(0.0);
                    let sx1 = text_x + self.char_x.get(e).copied().unwrap_or(0.0);
                    cx.fill_rect(
                        Rect::new(sx0, text_y, sx1, text_y + self.line_height),
                        Color::rgba(59, 130, 246, 90),
                    );
                }
            }

            if self.buf.cached_text.is_empty() && !placeholder.is_empty() {
                cx.draw_text(
                    placeholder.to_owned(),
                    Point::new(text_x, text_y),
                    self.font_size,
                    theme.muted_text,
                );
            } else {
                cx.draw_text(
                    display_text.to_owned(),
                    Point::new(text_x, text_y),
                    self.font_size,
                    theme.text,
                );
            }

            if state.contains(NodeFlags::FOCUSED) {
                let cx_pos = text_x + self.char_x.get(self.buf.caret).copied().unwrap_or(0.0);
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
    }

    pub fn handle_event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
        display_text: &str,
        allow_copy_cut: bool,
    ) -> Propagation {
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                self.buf.open_context_menu(cx, *pos, allow_copy_cut, false);
                Propagation::Stop
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let font_size = self.font_size;
                self.recompute_char_offsets(display_text, |s| cx.measure_text(s, font_size));
                let idx = self.hit_char_index(pos.x - (bounds.x0 + self.padding.x0));
                self.buf.caret = idx;
                self.buf.anchor = idx;
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                let idx = self.hit_char_index(pos.x - (bounds.x0 + self.padding.x0));
                if idx != self.buf.caret {
                    self.buf.caret = idx;
                    cx.request_paint();
                }
                Propagation::Stop
            }
            Event::TextInput(s) if state.contains(NodeFlags::FOCUSED) => {
                let filtered: String = s.chars().filter(|c| !c.is_control()).collect();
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

                if ctrl
                    && self
                        .buf
                        .handle_ctrl_shortcut(cx, *key, shift, allow_copy_cut, false)
                {
                    return Propagation::Stop;
                }

                match key {
                    Key::Left => {
                        if !shift && self.buf.selection_chars().is_some() {
                            self.buf.caret = self.buf.caret.min(self.buf.anchor);
                            self.buf.anchor = self.buf.caret;
                        } else if self.buf.caret > 0 {
                            self.buf.caret -= 1;
                            if !shift {
                                self.buf.anchor = self.buf.caret;
                            }
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Right => {
                        let len = self.buf.char_len();
                        if !shift && self.buf.selection_chars().is_some() {
                            self.buf.caret = self.buf.caret.max(self.buf.anchor);
                            self.buf.anchor = self.buf.caret;
                        } else if self.buf.caret < len {
                            self.buf.caret += 1;
                            if !shift {
                                self.buf.anchor = self.buf.caret;
                            }
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Home => {
                        self.buf.caret = 0;
                        if !shift {
                            self.buf.anchor = 0;
                        }
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::End => {
                        self.buf.caret = self.buf.char_len();
                        if !shift {
                            self.buf.anchor = self.buf.caret;
                        }
                        cx.request_paint();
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
            Event::Ime(ImeEvent::Commit(s)) if state.contains(NodeFlags::FOCUSED) => {
                if !s.is_empty() {
                    self.buf.replace_selection(s);
                    cx.request_layout();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            _ => Propagation::Continue,
        }
    }
}
