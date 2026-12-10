//! Virtualized [`SyntaxViewer`] code control with Rust/JSON/C#/XML/Plain token highlighting
//! (see [`crate::syntax`]), `{{placeholder}}` highlighting, line numbers, and scrolling
//! (equivalent to MewUI's `Controls/SyntaxViewer`).

use crate::scroll::{ScrollbarOutcome, VScrollbar};
pub use crate::syntax::SyntaxLanguage;
use crate::syntax::{self, TokenKind, token_color};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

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
    lines: Vec<Vec<(String, TokenKind, usize)>>,
    char_w: f64,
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

/// Tokenizes `code` into per-line `(text, kind, start_col)` runs for painting.
fn build_lines(lang: SyntaxLanguage, code: &str) -> Vec<Vec<(String, TokenKind, usize)>> {
    let code = code.replace("\r\n", "\n");
    let mut lines: Vec<Vec<(String, TokenKind, usize)>> = syntax::tokenize(lang, &code)
        .into_iter()
        .zip(code.split('\n'))
        .map(|(tokens, line)| {
            let chars: Vec<char> = line.chars().collect();
            tokens
                .into_iter()
                .map(|t| (chars[t.start..t.end()].iter().collect(), t.kind, t.start))
                .collect()
        })
        .collect();
    // Match `str::lines()`: a trailing newline does not start an extra line.
    if code.ends_with('\n') {
        lines.pop();
    }
    lines
}

impl View for SyntaxViewer {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            SyntaxViewerWidget {
                source: self,
                code: String::new(),
                language: SyntaxLanguage::Rust,
                lines: Vec::new(),
                char_w: 7.8,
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
                self.lines = build_lines(self.language, &self.code);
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
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let mono = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
        self.char_w = cx
            .measure_text_styled("0000000000", self.font_size, &mono)
            .width
            / 10.0;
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
        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.surface_bg);
        cx.stroke_rounded_rect(rr, theme.border, 1.0);

        let gutter_w = if self.line_numbers { 42.0 } else { 8.0 };
        let inner = bounds.inset(-1.0);
        let first = (self.scroll_y / self.line_height).floor().max(0.0) as usize;
        let visible = (bounds.height() / self.line_height).ceil() as usize + 2;
        let last = (first + visible).min(self.lines.len());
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
                let text_x = bounds.x0 + gutter_w + 10.0;
                for (tok, kind, col) in tokens {
                    cx.draw_text_styled(
                        tok.clone(),
                        Point::new(text_x + *col as f64 * self.char_w, y),
                        self.font_size,
                        mono.clone(),
                        token_color(*kind, &theme),
                    );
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
