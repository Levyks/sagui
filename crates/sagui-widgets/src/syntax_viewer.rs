//! Virtualized [`SyntaxViewer`] code control with Rust/JSON/C#/XML/Plain token highlighting
//! (see [`crate::syntax`]), `{{placeholder}}` highlighting, line numbers, and scrolling
//! (equivalent to MewUI's `Controls/SyntaxViewer`).

use crate::multiline_textbox::paint_gutter;
use crate::scroll::{Scrollbar, ScrollbarOutcome};
pub use crate::syntax::SyntaxLanguage;
use crate::syntax::{self, TokenKind, token_color};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Modifiers, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct SyntaxViewer {
    modifiers: sagui_core::tree::Modifiers,
    code: ReactiveProp<String>,
    language: ReactiveProp<SyntaxLanguage>,
    line_numbers: ReactiveProp<bool>,
    width: ReactiveProp<f64>,
    height: ReactiveProp<f64>,
    font_size: ReactiveProp<Option<f64>>,
}

pub fn syntax_viewer(code: impl IntoReactive<String>) -> SyntaxViewer {
    SyntaxViewer {
        modifiers: Default::default(),
        code: code.into_reactive(),
        language: ReactiveProp::Static(SyntaxLanguage::Rust),
        line_numbers: ReactiveProp::Static(true),
        width: ReactiveProp::Static(480.0),
        height: ReactiveProp::Static(220.0),
        font_size: ReactiveProp::Static(None),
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
        self.font_size = size.into_reactive().map(|size| Some(size.max(1.0)));
        self
    }
}

struct SyntaxViewerWidget {
    source: SyntaxViewer,
    code: String,
    language: SyntaxLanguage,
    lines: Vec<Vec<(String, TokenKind, usize)>>,
    char_w: f64,
    /// Longest line, in chars.
    max_cols: usize,
    line_numbers: bool,
    width: f64,
    height: f64,
    source_font_size: Option<f64>,
    font_size: f64,
    /// From the theme, at the last layout: padding above and below, and at the sides.
    pad_y: f64,
    pad_x: f64,
    layout_changed: bool,
    line_height: f64,
    scroll_x: f64,
    scroll_y: f64,
    viewport: Size,
    scrollbar: Scrollbar,
    hbar: Scrollbar,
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

impl SyntaxViewer {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for SyntaxViewer {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                SyntaxViewerWidget {
                    source: self,
                    code: String::new(),
                    language: SyntaxLanguage::Rust,
                    lines: Vec::new(),
                    char_w: 0.0,
                    max_cols: 0,
                    line_numbers: true,
                    width: 480.0,
                    height: 220.0,
                    source_font_size: None,
                    font_size: 0.0,
                    pad_y: 0.0,
                    pad_x: 0.0,
                    layout_changed: false,
                    line_height: 0.0,
                    scroll_x: 0.0,
                    scroll_y: 0.0,
                    viewport: Size::new(480.0, 220.0),
                    scrollbar: Scrollbar::default(),
                    hbar: Scrollbar::horizontal(),
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl SyntaxViewerWidget {
    fn gutter_w(&self) -> f64 {
        if !self.line_numbers {
            return self.pad_y;
        }
        let digits = self.lines.len().max(1).to_string().len().max(3);
        digits as f64 * self.char_w + self.pad_x * 2.0
    }

    /// Width available to code (right of the gutter, minus side padding).
    fn text_view_w(&self) -> f64 {
        (self.viewport.width - self.gutter_w() - self.pad_x * 2.0).max(1.0)
    }

    fn compute_max_cols(&self) -> usize {
        self.lines
            .iter()
            .map(|toks| toks.last().map_or(0, |(t, _, c)| c + t.chars().count()))
            .max()
            .unwrap_or(0)
    }

    fn max_scroll_x(&self) -> f64 {
        (self.max_cols as f64 * self.char_w - self.text_view_w()).max(0.0)
    }

    fn hbar_visible(&self) -> bool {
        self.max_scroll_x() > 0.5
    }

    fn content_height(&self) -> f64 {
        let reserve = if self.hbar_visible() {
            Scrollbar::HIT_WIDTH
        } else {
            0.0
        };
        self.lines.len() as f64 * self.line_height + self.pad_y * 2.0 + reserve
    }

    fn max_scroll_y(&self) -> f64 {
        (self.content_height() - self.viewport.height).max(0.0)
    }

    fn vbar_track(&self, bounds: Rect) -> Rect {
        let bottom = if self.hbar_visible() {
            Scrollbar::HIT_WIDTH
        } else {
            0.0
        };
        Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1 - bottom)
    }

    fn vbar_content(&self, bounds: Rect) -> f64 {
        self.vbar_track(bounds).height() + self.max_scroll_y()
    }

    fn hbar_track(&self, bounds: Rect) -> Rect {
        let right = if self.max_scroll_y() > 0.5 {
            Scrollbar::HIT_WIDTH
        } else {
            0.0
        };
        Rect::new(
            bounds.x0 + self.gutter_w(),
            bounds.y0,
            (bounds.x1 - right).max(bounds.x0 + self.gutter_w() + 1.0),
            bounds.y1,
        )
    }

    fn hbar_content(&self, bounds: Rect) -> f64 {
        self.hbar_track(bounds).width() + self.max_scroll_x()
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
                self.max_cols = self.compute_max_cols();
                self.layout_changed = self.lines.len() != old_line_count;
            } else {
                self.layout_changed = false;
            }
            let metrics_layout_changed = self.source.line_numbers.update(&mut self.line_numbers)
                | self.source.width.update(&mut self.width)
                | self.source.height.update(&mut self.height)
                | self.source.font_size.update(&mut self.source_font_size);
            self.layout_changed |= metrics_layout_changed;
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
        let theme = cx.theme();
        let code = theme.typography.code;
        self.pad_y = f64::from(theme.metrics.gap_label) * 2.0;
        self.pad_x = theme.input.padding_x.into();
        self.font_size = self.source_font_size.unwrap_or_else(|| code.size.into());
        self.line_height = self.font_size * f64::from(code.line_height / code.size);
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
        self.viewport = bounds.size();
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll_x());
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let radius = f64::from(theme.input.radius);
        let (pad_x, pad_y) = (self.pad_x, self.pad_y);
        let rr = RoundedRect::from_rect(bounds, radius);
        cx.fill_rounded_rect(rr, theme.colors.surface);

        let gutter_w = self.gutter_w();
        if self.line_numbers {
            paint_gutter(
                cx,
                bounds,
                radius,
                bounds.x0 + gutter_w,
                theme.colors.hover,
                theme.colors.surface,
            );
        }
        // Border on top of the gutter so the rounded outline stays intact.
        cx.stroke_rounded_rect(rr, theme.colors.hairline, 1.0);

        let first = (self.scroll_y / self.line_height).floor().max(0.0) as usize;
        let visible = (bounds.height() / self.line_height).ceil() as usize + 2;
        let last = (first + visible).min(self.lines.len());
        let mono = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
        // Content rect (inside the padding). Code scrolls horizontally underneath the
        // fixed gutter and never paints over the border.
        let (top, bottom) = (
            bounds.y0 + pad_y,
            (bounds.y1 - pad_y).max(bounds.y0 + pad_y),
        );
        let code_clip = Rect::new(
            (bounds.x0 + gutter_w + pad_y).min(bounds.x1),
            top,
            (bounds.x1 - pad_x).max(bounds.x0 + gutter_w + pad_y),
            bottom,
        );
        let text_x = bounds.x0 + gutter_w + pad_x - self.scroll_x;

        if self.line_numbers {
            cx.with_clip(
                Rect::new(bounds.x0 + 1.0, top, bounds.x0 + gutter_w, bottom),
                |cx| {
                    for idx in first..last {
                        let y = bounds.y0 + pad_y + idx as f64 * self.line_height - self.scroll_y;
                        cx.draw_text_styled(
                            format!("{:>3}", idx + 1),
                            Point::new(bounds.x0 + pad_x * 0.5, y),
                            self.font_size,
                            mono.clone(),
                            theme.colors.muted,
                        );
                    }
                },
            );
        }
        cx.with_clip(code_clip, |cx| {
            for (idx, tokens) in self.lines.iter().enumerate().take(last).skip(first) {
                let y = bounds.y0 + pad_y + idx as f64 * self.line_height - self.scroll_y;
                for (tok, kind, col) in tokens {
                    let x = text_x + *col as f64 * self.char_w;
                    let w = tok.chars().count() as f64 * self.char_w;
                    if x + w < code_clip.x0 || x > code_clip.x1 {
                        continue;
                    }
                    cx.draw_text_styled(
                        tok.clone(),
                        Point::new(x, y),
                        self.font_size,
                        mono.clone(),
                        token_color(*kind, &theme),
                    );
                }
            }
        });

        self.scrollbar.paint(
            cx,
            self.vbar_track(bounds),
            self.scroll_y,
            self.vbar_content(bounds),
        );
        self.hbar.paint(
            cx,
            self.hbar_track(bounds),
            self.scroll_x,
            self.hbar_content(bounds),
        );
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        self.scrollbar.hit_thumb(
            self.vbar_track(bounds),
            pos,
            self.scroll_y,
            self.vbar_content(bounds),
        ) || self.hbar.hit_thumb(
            self.hbar_track(bounds),
            pos,
            self.scroll_x,
            self.hbar_content(bounds),
        )
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        let (vt, vc) = (self.vbar_track(bounds), self.vbar_content(bounds));
        match self.scrollbar.handle_event(event, vt, self.scroll_y, vc) {
            ScrollbarOutcome::Consumed(next) => {
                if let Some(next) = next {
                    self.scroll_y = next;
                }
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            ScrollbarOutcome::Ignored => {}
        }
        let (ht, hc) = (self.hbar_track(bounds), self.hbar_content(bounds));
        match self.hbar.handle_event(event, ht, self.scroll_x, hc) {
            ScrollbarOutcome::Consumed(next) => {
                if let Some(next) = next {
                    self.scroll_x = next;
                }
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            ScrollbarOutcome::Ignored => {}
        }
        if let Some((mut dx, mut dy)) = event.scroll_delta(self.line_height * 2.0) {
            if let Event::PointerWheel { modifiers, .. } = event
                && modifiers.contains(Modifiers::SHIFT)
                && dx.abs() < 1e-6
            {
                dx = dy;
                dy = 0.0;
            }
            let next_y = (self.scroll_y - dy).clamp(0.0, self.max_scroll_y());
            let next_x = (self.scroll_x - dx).clamp(0.0, self.max_scroll_x());
            if (next_y - self.scroll_y).abs() > 0.01 || (next_x - self.scroll_x).abs() > 0.01 {
                self.scroll_y = next_y;
                self.scroll_x = next_x;
                cx.request_paint();
                return Propagation::Stop;
            }
        }
        Propagation::Continue
    }
}
