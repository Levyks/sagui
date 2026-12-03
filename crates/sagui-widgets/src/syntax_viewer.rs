//! Virtualized [`SyntaxViewer`] code control with Rust/JSON/C#/Plain token highlighting,
//! line numbers, and scrolling (equivalent to MewUI's `Controls/SyntaxViewer`).

use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyntaxLanguage {
    #[default]
    Rust,
    Json,
    CSharp,
    Plain,
}

impl IntoReactive<SyntaxLanguage> for SyntaxLanguage {
    fn into_reactive(self) -> ReactiveProp<Self> {
        ReactiveProp::Static(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Plain,
    Keyword,
    StringLit,
    Comment,
    Number,
    TypeName,
}

pub struct SyntaxViewer {
    code: ReactiveProp<String>,
    language: ReactiveProp<SyntaxLanguage>,
    line_numbers: ReactiveProp<bool>,
    width: ReactiveProp<f64>,
    height: ReactiveProp<f64>,
    font_size: ReactiveProp<f64>,
}

pub fn syntax_viewer(code: impl IntoReactive<String>) -> SyntaxViewer {
    SyntaxViewer {
        code: code.into_reactive(),
        language: ReactiveProp::Static(SyntaxLanguage::Rust),
        line_numbers: ReactiveProp::Static(true),
        width: ReactiveProp::Static(480.0),
        height: ReactiveProp::Static(220.0),
        font_size: ReactiveProp::Static(13.0),
    }
}

impl SyntaxViewer {
    pub fn language(mut self, lang: impl IntoReactive<SyntaxLanguage>) -> Self {
        self.language = lang.into_reactive();
        self
    }

    pub fn line_numbers(mut self, show: impl IntoReactive<bool>) -> Self {
        self.line_numbers = show.into_reactive();
        self
    }

    pub fn size(mut self, width: impl IntoReactive<f64>, height: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive();
        self.height = height.into_reactive();
        self
    }

    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = size.into_reactive().map(|size| size.max(1.0));
        self
    }
}

struct SyntaxViewerWidget {
    source: SyntaxViewer,
    code: String,
    language: SyntaxLanguage,
    lines: Vec<Vec<(String, TokenKind)>>,
    line_numbers: bool,
    width: f64,
    height: f64,
    font_size: f64,
    layout_changed: bool,
    line_height: f64,
    scroll_y: f64,
    viewport_h: f64,
    scrollbar: VScrollbar,
}

fn is_keyword(lang: SyntaxLanguage, word: &str) -> bool {
    match lang {
        SyntaxLanguage::Rust => matches!(
            word,
            "fn" | "let"
                | "mut"
                | "pub"
                | "struct"
                | "enum"
                | "impl"
                | "trait"
                | "for"
                | "in"
                | "if"
                | "else"
                | "match"
                | "return"
                | "use"
                | "mod"
                | "move"
                | "true"
                | "false"
                | "const"
                | "static"
                | "where"
                | "as"
                | "while"
                | "loop"
                | "break"
                | "continue"
                | "async"
                | "await"
                | "self"
                | "Self"
        ),
        SyntaxLanguage::CSharp => matches!(
            word,
            "public"
                | "private"
                | "protected"
                | "internal"
                | "class"
                | "struct"
                | "record"
                | "interface"
                | "void"
                | "var"
                | "return"
                | "new"
                | "static"
                | "readonly"
                | "if"
                | "else"
                | "for"
                | "foreach"
                | "while"
                | "switch"
                | "case"
                | "using"
                | "namespace"
                | "true"
                | "false"
                | "null"
                | "async"
                | "await"
        ),
        SyntaxLanguage::Json => matches!(word, "true" | "false" | "null"),
        SyntaxLanguage::Plain => false,
    }
}

fn tokenize_line(lang: SyntaxLanguage, line: &str) -> Vec<(String, TokenKind)> {
    if lang == SyntaxLanguage::Plain {
        return vec![(line.to_string(), TokenKind::Plain)];
    }
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Line comment
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            out.push((line[i..].to_string(), TokenKind::Comment));
            break;
        }
        // String literal
        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push((line[start..i].to_string(), TokenKind::StringLit));
            continue;
        }
        // Number
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            out.push((line[start..i].to_string(), TokenKind::Number));
            continue;
        }
        // Identifier / keyword / type
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if is_keyword(lang, word) {
                TokenKind::Keyword
            } else if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                TokenKind::TypeName
            } else {
                TokenKind::Plain
            };
            out.push((word.to_string(), kind));
            continue;
        }
        // Other single UTF-8 char
        let ch = line[i..].chars().next().unwrap();
        let next = i + ch.len_utf8();
        out.push((line[i..next].to_string(), TokenKind::Plain));
        i = next;
    }
    out
}

impl View for SyntaxViewer {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            SyntaxViewerWidget {
                source: self,
                code: String::new(),
                language: SyntaxLanguage::Rust,
                lines: Vec::new(),
                line_numbers: true,
                width: 480.0,
                height: 220.0,
                font_size: 13.0,
                layout_changed: false,
                line_height: 19.5,
                scroll_y: 0.0,
                viewport_h: 220.0,
                scrollbar: VScrollbar::default(),
            },
            SmallVec::new(),
        )
    }
}

impl SyntaxViewerWidget {
    fn content_height(&self) -> f64 {
        self.lines.len() as f64 * self.line_height + 16.0
    }

    fn max_scroll_y(&self) -> f64 {
        (self.content_height() - self.viewport_h).max(0.0)
    }
}

impl Widget for SyntaxViewerWidget {
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_code = self.source.code.eval();
            let next_language = self.source.language.eval();
            let code_changed = next_code != self.code;
            let language_changed = next_language != self.language;
            if code_changed || language_changed {
                let old_line_count = self.lines.len();
                self.code = next_code;
                self.language = next_language;
                self.lines = self
                    .code
                    .lines()
                    .map(|line| tokenize_line(self.language, line))
                    .collect();
                self.layout_changed = self.lines.len() != old_line_count;
            } else {
                self.layout_changed = false;
            }
            let metrics_layout_changed = self.source.line_numbers.update(&mut self.line_numbers)
                | self.source.width.update(&mut self.width)
                | self.source.height.update(&mut self.height)
                | self.source.font_size.update(&mut self.font_size);
            self.layout_changed |= metrics_layout_changed;
            self.line_height = self.font_size * 1.5;
            code_changed || language_changed || metrics_layout_changed
        })
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Code,
        ))
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        Size::new(
            self.width.min(constraints.max.width),
            self.height.min(constraints.max.height),
        )
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.viewport_h = bounds.height();
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let is_dark = theme.window_bg.r < 128;
        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.surface_bg);
        cx.stroke_rounded_rect(rr, theme.border, 1.0);

        let gutter_w = if self.line_numbers { 42.0 } else { 8.0 };
        let inner = bounds.inset(-1.0);
        let first = (self.scroll_y / self.line_height).floor().max(0.0) as usize;
        let visible = (bounds.height() / self.line_height).ceil() as usize + 2;
        let last = (first + visible).min(self.lines.len());
        let char_w = self.font_size * 0.6;
        let mono = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);

        cx.with_clip(inner, |cx| {
            if self.line_numbers {
                cx.fill_rect(
                    Rect::new(
                        bounds.x0 + 1.0,
                        bounds.y0 + 1.0,
                        bounds.x0 + gutter_w,
                        bounds.y1 - 1.0,
                    ),
                    theme.surface_alt_bg,
                );
            }
            for (idx, tokens) in self.lines.iter().enumerate().take(last).skip(first) {
                let y = bounds.y0 + 8.0 + idx as f64 * self.line_height - self.scroll_y;
                if self.line_numbers {
                    cx.draw_text_styled(
                        format!("{:>3}", idx + 1),
                        Point::new(bounds.x0 + 6.0, y),
                        self.font_size,
                        mono.clone(),
                        theme.muted_text,
                    );
                }
                let mut x = bounds.x0 + gutter_w + 10.0;
                for (tok, kind) in tokens {
                    let col = match kind {
                        TokenKind::Plain => theme.text,
                        TokenKind::Keyword => {
                            if is_dark {
                                Color::from_hex(0xC084FC)
                            } else {
                                Color::from_hex(0x7C3AED)
                            }
                        }
                        TokenKind::StringLit => {
                            if is_dark {
                                Color::from_hex(0x86EFAC)
                            } else {
                                Color::from_hex(0x15803D)
                            }
                        }
                        TokenKind::Comment => theme.muted_text,
                        TokenKind::Number => {
                            if is_dark {
                                Color::from_hex(0xFCA5A5)
                            } else {
                                Color::from_hex(0xDC2626)
                            }
                        }
                        TokenKind::TypeName => {
                            if is_dark {
                                Color::from_hex(0x60A5FA)
                            } else {
                                Color::from_hex(0x2563EB)
                            }
                        }
                    };
                    cx.draw_text_styled(
                        tok.clone(),
                        Point::new(x, y),
                        self.font_size,
                        mono.clone(),
                        col,
                    );
                    x += tok.chars().count() as f64 * char_w;
                }
            }
        });

        self.scrollbar
            .paint(cx, bounds, self.scroll_y, self.content_height());
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match self
            .scrollbar
            .handle_event(event, bounds, self.scroll_y, self.content_height())
        {
            ScrollbarOutcome::Consumed(Some(next)) => {
                self.scroll_y = next;
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::Consumed(None) => {
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            ScrollbarOutcome::Ignored => {}
        }
        if let Event::PointerWheel { delta_y, .. } = *event {
            let max_scroll = self.max_scroll_y();
            if max_scroll > 0.0 {
                let next =
                    (self.scroll_y - delta_y * self.line_height * 2.0).clamp(0.0, max_scroll);
                if (next - self.scroll_y).abs() > 0.01 {
                    self.scroll_y = next;
                    cx.request_paint();
                    return Propagation::Stop;
                }
            }
        }
        Propagation::Continue
    }
}
