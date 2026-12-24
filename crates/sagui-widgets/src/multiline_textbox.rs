//! Multi-line editable [`MultiLineTextBox`] with optional syntax highlighting
//! ([`MultiLineTextBox::language`]), read-only mode, word wrap, line numbers, and
//! horizontal + vertical scrolling.

use crate::edit_command::{EditCommand, Motion, command_for};
use crate::label::{IntoTextSource, TextSource};
use crate::scroll::{Scrollbar, ScrollbarOutcome};
use crate::syntax::{self, SyntaxLanguage, Token, token_color};
use crate::text_boundary::snap_to_grapheme;
use crate::text_edit::{DragScroll, EditPolicy, Outcome, TextBuffer};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::color::Color;
use sagui_core::event::{Event, ImeEvent, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};

use std::cell::Cell;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

pub struct MultiLineTextBox {
    modifiers: sagui_core::tree::Modifiers,
    text: Binding<String>,
    placeholder: TextSource,
    font_size: Option<f64>,
    width: f64,
    height: f64,
    rows: Option<(usize, usize)>,
    max_length: Option<usize>,
    show_count: bool,
    word_wrap: Option<ReactiveProp<bool>>,
    line_numbers: ReactiveProp<bool>,
    language: ReactiveProp<Option<SyntaxLanguage>>,
    read_only: ReactiveProp<bool>,
    options: crate::form::InputOptions<String>,
}

/// Creates a multi-line editable `MultiLineTextBox` with newline support, arrow navigation,
/// mouse-wheel scrolling, word-wrap, line numbers, selection, undo/redo, and clipboard.
pub fn multi_line_text_box(text: impl Bind<String>) -> MultiLineTextBox {
    MultiLineTextBox {
        modifiers: Default::default(),
        text: text.bind(),
        placeholder: "".into_text_source(),
        font_size: None,
        width: 320.0,
        height: 110.0,
        rows: None,
        max_length: None,
        show_count: false,
        word_wrap: None,
        line_numbers: false.into_reactive(),
        language: ReactiveProp::Static(None),
        read_only: false.into_reactive(),
        options: Default::default(),
    }
}

impl MultiLineTextBox {
    crate::form::field_methods!(String);
    crate::form::string_methods!();

    /// Called for user edits, including accessibility writes. Application writes
    /// and transient input method composition are excluded.
    pub fn on_change(self, mut handler: impl FnMut(String) + 'static) -> Self {
        self.on_change_with(move |value, _| handler(value))
    }

    /// Like [`on_change`](Self::on_change), with the context.
    pub fn on_change_with(mut self, handler: impl FnMut(String, &mut Cx<'_>) + 'static) -> Self {
        self.options.change = Some(Box::new(handler));
        self
    }

    pub fn placeholder(mut self, text: impl IntoTextSource) -> Self {
        self.placeholder = text.into_text_source();
        self
    }

    pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> Self {
        let (width, height) = (width.into(), height.into());
        self.width = width;
        self.height = height;
        self
    }

    /// The text size in DIP. The default is the body size of the theme.
    pub fn font_size(mut self, size: impl Into<f64>) -> Self {
        let size = size.into();
        self.font_size = Some(size.max(1.0));
        self
    }

    /// Makes the height follow the text, between `min` and `max` visual rows
    /// (wrapped rows count). Longer text scrolls inside. This replaces the fixed
    /// height of [`size`](Self::size); an explicit `.height(..)` still wins.
    pub fn rows(mut self, min: usize, max: usize) -> Self {
        let min = min.max(1);
        self.rows = Some((min, max.max(min)));
        self
    }

    /// The longest text that can be typed or pasted, in grapheme clusters; a line
    /// break counts as one. Longer text written by the application is shown whole.
    pub fn max_length(mut self, max: usize) -> Self {
        self.max_length = Some(max);
        self
    }

    /// Shows the number of characters under the box, with the limit of
    /// [`max_length`](Self::max_length) if there is one.
    pub fn show_count(mut self) -> Self {
        self.show_count = true;
        self
    }

    /// Wraps long logical lines into visual rows at the available width (breaking at
    /// whitespace, falling back to a char break). Disables horizontal scrolling.
    pub fn word_wrap(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.word_wrap = Some(enabled.into_reactive());
        self
    }

    pub fn line_numbers(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.line_numbers = enabled.into_reactive();
        self
    }

    /// Enables syntax highlighting (see [`crate::syntax`]) and switches the box to the
    /// monospace font. `{{placeholder}}` spans are highlighted in every language.
    pub fn language(mut self, language: impl IntoReactive<SyntaxLanguage>) -> Self {
        self.language = language.into_reactive().map(Some);
        self
    }

    /// Read-only mode: no caret, typing, paste, cut, or undo — selection, Ctrl+A, Ctrl+C,
    /// and the context menu's Copy keep working.
    pub fn read_only(mut self, read_only: impl IntoReactive<bool>) -> Self {
        self.read_only = read_only.into_reactive();
        self
    }
}

/// One logical (`'\n'`-separated) line.
struct LineInfo {
    /// Char index of the line's first char in the whole text.
    start: usize,
    chars: Vec<char>,
    /// `xs[i]` = x offset of the caret before char `i` (`len + 1` entries).
    xs: Vec<f64>,
    /// Empty for ASCII. Otherwise maps each char offset to whether a line can break here.
    boundaries: Vec<bool>,
    tokens: Vec<Token>,
}

impl LineInfo {
    fn len(&self) -> usize {
        self.chars.len()
    }

    fn can_break(&self, i: usize) -> bool {
        self.boundaries.is_empty() || self.boundaries[i]
    }
    fn width(&self) -> f64 {
        self.xs.last().copied().unwrap_or(0.0)
    }
}

/// One visual row: chars `start..end` (columns within `line`).
#[derive(Debug, Clone, Copy)]
struct Row {
    line: usize,
    start: usize,
    end: usize,
}

struct MultiLineTextBoxWidget {
    buf: TextBuffer,
    placeholder_source: TextSource,
    placeholder: String,
    source_font_size: Option<f64>,
    font_size: f64,
    width: f64,
    height: f64,
    grow: Option<(usize, usize)>,
    /// From the theme, at the last layout.
    padding: Insets,
    /// Width of a digit of the line numbers, and the space beside them.
    digit_width: f64,
    gutter_space: f64,
    invalid: Rc<Cell<bool>>,
    word_wrap_prop: Option<ReactiveProp<bool>>,
    word_wrap: bool,
    line_numbers_prop: ReactiveProp<bool>,
    line_numbers: bool,
    language_prop: ReactiveProp<Option<SyntaxLanguage>>,
    language: Option<SyntaxLanguage>,
    /// A language or line numbers: the text is code, set in the code style.
    code: bool,
    /// Line height over text size of the code style.
    code_leading: f64,
    read_only_prop: ReactiveProp<bool>,
    read_only: bool,
    scroll_x: f64,
    scroll_y: f64,
    line_height: f64,
    lines: Vec<LineInfo>,
    rows: Vec<Row>,
    /// `line_first_row[l]..line_first_row[l + 1]` are the rows of line `l`.
    line_first_row: Vec<usize>,
    /// `(text, language)` the current `lines` were built from (`None` = stale).
    lines_key: Option<(String, Option<SyntaxLanguage>)>,
    /// `(wrap width or -1, line count)` the current `rows` were built for.
    rows_key: Option<(f64, usize)>,
    char_widths: FxHashMap<char, f64>,
    char_widths_mono: bool,
    measured_scale: f64,
    bounds: Rect,
    /// Caret sits at the end of a wrapped row rather than the start of the next one.
    upstream: bool,
    /// Sticky x for consecutive Up/Down moves.
    goal_x: Option<f64>,
    reveal_caret: bool,
    drag_scroll: DragScroll,
    vbar: Scrollbar,
    hbar: Scrollbar,
}

impl MultiLineTextBox {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for MultiLineTextBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let invalid = Rc::new(Cell::new(false));
        let mut options = std::mem::take(&mut self.options);
        options.invalid = Some(invalid.clone());
        if self.show_count {
            let (text, max) = (self.text.clone(), self.max_length);
            let count = move || {
                let length = text.with(|t| t.graphemes(true).count());
                match max {
                    Some(max) => format!("{length}/{max}"),
                    None => length.to_string(),
                }
            };
            options.counter = Some(count.into_text_source());
        }
        let mut buf = TextBuffer::new(self.text.clone());
        buf.rules.max_length = self.max_length;
        let id = {
            options.insert(
                tree,
                self.text,
                MultiLineTextBoxWidget {
                    buf,
                    placeholder_source: self.placeholder,
                    placeholder: String::new(),
                    source_font_size: self.font_size,
                    font_size: 0.0,
                    width: self.width,
                    height: self.height,
                    grow: self.rows,
                    padding: Insets::ZERO,
                    digit_width: 0.0,
                    gutter_space: 0.0,
                    invalid,
                    word_wrap_prop: self.word_wrap,
                    word_wrap: false,
                    line_numbers_prop: self.line_numbers,
                    line_numbers: false,
                    language_prop: self.language,
                    language: None,
                    code: false,
                    code_leading: 1.0,
                    read_only_prop: self.read_only,
                    read_only: false,
                    scroll_x: 0.0,
                    scroll_y: 0.0,
                    line_height: 0.0,
                    lines: Vec::new(),
                    rows: Vec::new(),
                    line_first_row: Vec::new(),
                    lines_key: None,
                    rows_key: None,
                    char_widths: FxHashMap::default(),
                    char_widths_mono: false,
                    measured_scale: 0.,
                    bounds: Rect::ZERO,
                    upstream: false,
                    goal_x: None,
                    reveal_caret: false,
                    drag_scroll: DragScroll::default(),
                    vbar: Scrollbar::default(),
                    hbar: Scrollbar::horizontal(),
                },
            )
        };
        modifiers.apply(tree, id)
    }
}

impl MultiLineTextBoxWidget {
    fn font(&self) -> FontSpec {
        if self.code {
            FontSpec::new(FontFamily::Monospace, FontWeight::Normal)
        } else {
            FontSpec::default()
        }
    }

    fn gutter_w(&self) -> f64 {
        if !self.line_numbers {
            return 0.0;
        }
        let digits = self.lines.len().max(1).to_string().len().max(3);
        digits as f64 * self.digit_width + self.gutter_space
    }

    /// Left edge of column 0 (before horizontal scrolling).
    fn text_left(&self, bounds: Rect) -> f64 {
        bounds.x0 + self.padding.x0 + self.gutter_w()
    }

    /// Width available to text (wrap width / horizontal viewport).
    fn view_w(&self, bounds: Rect) -> f64 {
        (bounds.width() - self.padding.x0 - self.padding.x1 - self.gutter_w()).max(1.0)
    }

    fn max_line_w(&self) -> f64 {
        self.lines.iter().map(LineInfo::width).fold(0.0, f64::max)
    }

    fn max_scroll_x(&self, bounds: Rect) -> f64 {
        if self.word_wrap {
            0.0
        } else {
            (self.max_line_w() + 2.0 - self.view_w(bounds)).max(0.0)
        }
    }

    fn hbar_visible(&self, bounds: Rect) -> bool {
        self.max_scroll_x(bounds) > 0.5
    }

    fn bottom_reserve(&self, bounds: Rect) -> f64 {
        if self.hbar_visible(bounds) {
            Scrollbar::HIT_WIDTH - 2.0
        } else {
            0.0
        }
    }

    fn max_scroll_y(&self, bounds: Rect) -> f64 {
        let content_h = self.rows.len() as f64 * self.line_height
            + self.padding.y_value()
            + self.bottom_reserve(bounds);
        (content_h - bounds.height()).max(0.0)
    }

    fn vbar_track(&self, bounds: Rect) -> Rect {
        let bottom = if self.hbar_visible(bounds) {
            Scrollbar::HIT_WIDTH
        } else {
            0.0
        };
        Rect::new(bounds.x0, bounds.y0, bounds.x1 - 1.0, bounds.y1 - bottom)
    }

    fn hbar_track(&self, bounds: Rect) -> Rect {
        let right = if self.max_scroll_y(bounds) > 0.5 {
            Scrollbar::HIT_WIDTH
        } else {
            0.0
        };
        Rect::new(
            bounds.x0 + self.gutter_w(),
            bounds.y0,
            (bounds.x1 - right).max(bounds.x0 + self.gutter_w() + 1.0),
            bounds.y1 - 1.0,
        )
    }

    /// Scrollbar "content" length: track length along the axis + max scroll.
    fn vbar_content(&self, bounds: Rect) -> f64 {
        self.vbar_track(bounds).height() + self.max_scroll_y(bounds)
    }

    fn hbar_content(&self, bounds: Rect) -> f64 {
        self.hbar_track(bounds).width() + self.max_scroll_x(bounds)
    }

    fn clamp_scroll(&mut self, bounds: Rect) {
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll_x(bounds));
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y(bounds));
    }

    /// Rebuilds per-line char offsets and tokens when text or language changed.
    ///
    /// Offsets are `O(len)` per line: `i * advance` for the monospace (highlighted) font,
    /// otherwise a running sum of cached per-char widths.
    fn rebuild_lines(&mut self, measure: &dyn Fn(&str, &FontSpec) -> Size) {
        if let Some((text, lang)) = &self.lines_key
            && *lang == self.language
            && *text == self.buf.cached_text
        {
            return;
        }
        let font = self.font();
        let mono = self.code;
        if mono != self.char_widths_mono {
            self.char_widths.clear();
            self.char_widths_mono = mono;
        }
        self.line_height = if mono {
            self.font_size * self.code_leading
        } else {
            (measure("Ag", &font).height * 1.1).max(self.font_size * 1.3)
        };
        let advance = if mono {
            measure("0000000000", &font).width / 10.0
        } else {
            0.0
        };
        let text = self.buf.cached_text.clone();
        let mut tokens = match self.language {
            Some(lang) => syntax::tokenize(lang, &text),
            None => Vec::new(),
        }
        .into_iter();
        self.lines.clear();
        let mut char_pos = 0usize;
        for part in text.split('\n') {
            let chars: Vec<char> = part.chars().collect();
            let mut xs = Vec::with_capacity(chars.len() + 1);
            xs.push(0.0);
            if mono {
                xs.extend((1..=chars.len()).map(|i| i as f64 * advance));
            } else {
                let mut x = 0.0;
                for cluster in part.graphemes(true) {
                    let mut cs = cluster.chars();
                    let n = match (cs.next(), cs.next()) {
                        (Some(c), None) => {
                            x += *self
                                .char_widths
                                .entry(c)
                                .or_insert_with(|| measure(cluster, &font).width);
                            1
                        }
                        // Emoji sequences and combined accents are drawn as one character.
                        _ => {
                            x += measure(cluster, &font).width;
                            cluster.chars().count()
                        }
                    };
                    xs.extend(std::iter::repeat_n(x, n));
                }
            }
            let len = chars.len();
            let boundaries = if part.is_ascii() {
                Vec::new()
            } else {
                let mut result = vec![false; len + 1];
                let mut end = 0;
                result[0] = true;
                for g in part.graphemes(true) {
                    end += g.chars().count();
                    result[end] = true;
                }
                result
            };
            self.lines.push(LineInfo {
                boundaries,
                start: char_pos,
                chars,
                xs,
                tokens: tokens.next().unwrap_or_default(),
            });
            char_pos += len + 1;
        }
        self.lines_key = Some((text, self.language));
        self.rows_key = None;
    }

    /// Splits logical lines into visual rows (one row per line unless word-wrapping).
    fn rebuild_rows(&mut self, wrap_w: f64) {
        let key = (if self.word_wrap { wrap_w } else { -1.0 }, self.lines.len());
        if self.rows_key == Some(key) {
            return;
        }
        self.rows.clear();
        self.line_first_row.clear();
        for (li, line) in self.lines.iter().enumerate() {
            self.line_first_row.push(self.rows.len());
            let n = line.len();
            if !self.word_wrap || line.width() <= wrap_w {
                self.rows.push(Row {
                    line: li,
                    start: 0,
                    end: n,
                });
                continue;
            }
            let mut s = 0;
            while s < n {
                let limit = line.xs[s] + wrap_w;
                let fit = line.xs.partition_point(|&x| x <= limit).saturating_sub(1);
                if fit >= n {
                    self.rows.push(Row {
                        line: li,
                        start: s,
                        end: n,
                    });
                    break;
                }
                // A cluster wider than the viewport still gets a whole line.
                let mut e = fit;
                while e > s && !line.can_break(e) {
                    e -= 1;
                }
                let b = if e <= s {
                    (s + 1..=n).find(|&k| line.can_break(k)).unwrap_or(n)
                } else if line.chars[e].is_whitespace() && line.can_break(e + 1) {
                    e + 1
                } else {
                    (s + 1..=e)
                        .rev()
                        .find(|&k| line.chars[k - 1].is_whitespace() && line.can_break(k))
                        .unwrap_or(e)
                };
                self.rows.push(Row {
                    line: li,
                    start: s,
                    end: b,
                });
                s = b;
            }
        }
        self.line_first_row.push(self.rows.len());
        self.rows_key = Some(key);
    }

    fn ensure_layout(&mut self, measure: &dyn Fn(&str, &FontSpec) -> Size, bounds: Rect) {
        self.rebuild_lines(measure);
        self.rebuild_rows(self.view_w(bounds));
    }

    fn line_of(&self, idx: usize) -> usize {
        self.lines
            .partition_point(|l| l.start <= idx)
            .saturating_sub(1)
    }

    fn is_last_row_of_line(&self, r: usize) -> bool {
        let row = self.rows[r];
        r + 1 == self.line_first_row[row.line + 1]
    }

    /// Visual row containing char `idx` (`upstream` prefers the end of a wrapped row).
    fn row_of(&self, idx: usize, upstream: bool) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let li = self.line_of(idx);
        let line = &self.lines[li];
        let col = idx.saturating_sub(line.start).min(line.len());
        let (r0, r1) = (self.line_first_row[li], self.line_first_row[li + 1]);
        for r in r0..r1 {
            let row = self.rows[r];
            if col < row.end || (col == row.end && (upstream || r + 1 == r1)) {
                return r;
            }
        }
        r0
    }

    fn caret_row(&self) -> usize {
        self.row_of(self.buf.caret, self.upstream)
    }

    /// Caret x relative to the start of its visual row.
    fn caret_x_in_row(&self) -> f64 {
        let r = self.caret_row();
        let Some(row) = self.rows.get(r) else {
            return 0.0;
        };
        let line = &self.lines[row.line];
        let col = self.buf.caret.saturating_sub(line.start).min(line.len());
        line.xs[col] - line.xs[row.start]
    }

    /// Char index (and upstream affinity) nearest to `x` (relative to the row start) in row `r`.
    fn col_in_row(&self, r: usize, x: f64) -> (usize, bool) {
        let row = self.rows[r];
        let line = &self.lines[row.line];
        let x = x + line.xs[row.start];
        let mut col = row.end;
        for i in row.start..row.end {
            if x < (line.xs[i] + line.xs[i + 1]) * 0.5 {
                col = i;
                break;
            }
        }
        let upstream = col == row.end && row.end > row.start && !self.is_last_row_of_line(r);
        (line.start + col, upstream)
    }

    /// The caret position nearest to `pos`, its affinity, and the char under `pos`.
    fn hit(&self, pos: Point, bounds: Rect) -> (usize, bool, usize) {
        if self.rows.is_empty() {
            return (0, false, 0);
        }
        let y = pos.y - (bounds.y0 + self.padding.y0) + self.scroll_y;
        let r = ((y / self.line_height).floor().max(0.0) as usize).min(self.rows.len() - 1);
        let x = pos.x - self.text_left(bounds) + self.scroll_x;
        let (idx, upstream) = self.col_in_row(r, x);
        let row = self.rows[r];
        let line = &self.lines[row.line];
        let ends = &line.xs[row.start + 1..=row.end.max(row.start)];
        let under = ends.partition_point(|&end| end - line.xs[row.start] <= x);
        (idx, upstream, line.start + row.start + under)
    }

    fn policy(&self) -> EditPolicy {
        EditPolicy {
            editable: !self.read_only,
            concealed: false,
            multiline: true,
        }
    }

    /// Where `motion` leads: char index, affinity, and the x to keep for vertical motions.
    fn resolve(&self, motion: Motion, bounds: Rect) -> Option<(usize, bool, Option<f64>)> {
        let vertical = |rows: isize| {
            let r = self.caret_row();
            let last = self.rows.len().saturating_sub(1);
            let target = r.saturating_add_signed(rows).min(last);
            if target == r {
                // Already on the first or last row: go to its edge.
                let idx = if rows < 0 { 0 } else { self.buf.char_len() };
                return (idx, false, None);
            }
            let x = self.goal_x.unwrap_or_else(|| self.caret_x_in_row());
            let (idx, upstream) = self.col_in_row(target, x);
            let idx = snap_to_grapheme(&self.buf.cached_text, idx);
            (idx, upstream, Some(x))
        };
        let view_h = bounds.height() - self.padding.y_value() - self.bottom_reserve(bounds);
        let page = ((view_h / self.line_height).floor() as isize - 1).max(1);
        Some(match motion {
            Motion::Up => vertical(-1),
            Motion::Down => vertical(1),
            Motion::PageUp => vertical(-page),
            Motion::PageDown => vertical(page),
            Motion::LineStart | Motion::LineEnd => {
                let r = self.caret_row();
                let row = *self.rows.get(r)?;
                let start = self.lines[row.line].start;
                if motion == Motion::LineStart {
                    (start + row.start, false, None)
                } else {
                    let upstream = !self.is_last_row_of_line(r) && row.end > row.start;
                    (start + row.end, upstream, None)
                }
            }
            _ => (self.buf.text_motion(motion, self.policy())?, false, None),
        })
    }

    /// Scrolls so the caret is inside the viewport on both axes.
    fn scroll_caret_into_view(&mut self, bounds: Rect) {
        if self.rows.is_empty() {
            return;
        }
        let r = self.caret_row();
        let top = r as f64 * self.line_height;
        let view_h = (bounds.height() - self.padding.y_value() - self.bottom_reserve(bounds))
            .max(self.line_height);
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if top + self.line_height > self.scroll_y + view_h {
            self.scroll_y = top + self.line_height - view_h;
        }
        if !self.word_wrap {
            let x = self.caret_x_in_row();
            let view_w = self.view_w(bounds);
            if x < self.scroll_x {
                self.scroll_x = x;
            } else if x + 2.0 > self.scroll_x + view_w {
                self.scroll_x = x + 2.0 - view_w;
            }
        }
        self.clamp_scroll(bounds);
    }

    /// Caret moved without editing: reveal it and repaint.
    fn after_move(&mut self, cx: &mut Cx<'_>, bounds: Rect) {
        self.scroll_caret_into_view(bounds);
        cx.request_paint();
    }

    /// Text changed: rebuild lines/rows right away (so paint never sees stale lines,
    /// even if the host skips re-measuring), reveal the caret, and request layout.
    fn after_edit(&mut self, cx: &mut Cx<'_>, bounds: Rect) {
        self.upstream = false;
        self.goal_x = None;
        let font_size = self.font_size;
        self.ensure_layout(&|s, f| cx.measure_text_styled(s, font_size, f), bounds);
        self.scroll_caret_into_view(bounds);
        self.reveal_caret = true;
        cx.request_layout();
    }

    /// Shows the result of a command and says whether it consumed the event.
    fn finish(&mut self, cx: &mut Cx<'_>, bounds: Rect, outcome: Outcome) -> Propagation {
        match outcome {
            Outcome::Ignored => return Propagation::Continue,
            Outcome::Handled => {}
            Outcome::Moved => self.after_move(cx, bounds),
            Outcome::Edited => self.after_edit(cx, bounds),
        }
        Propagation::Stop
    }

    fn execute(&mut self, cx: &mut Cx<'_>, bounds: Rect, command: EditCommand) -> Propagation {
        let policy = self.policy();
        if command == EditCommand::ContextMenu {
            let caret = self.caret_rect(bounds);
            self.buf
                .open_context_menu(cx, Point::new(caret.x0, caret.y1), policy);
            return Propagation::Stop;
        }
        let resolved = match command {
            EditCommand::Move(m) | EditCommand::Select(m) | EditCommand::Delete(m) => {
                self.resolve(m, bounds)
            }
            _ => None,
        };
        let target = resolved.map(|(idx, ..)| idx);
        let outcome = self.buf.execute(cx, command, target, policy);
        if outcome == Outcome::Moved {
            let resolved = resolved.filter(|(idx, ..)| *idx == self.buf.caret);
            self.upstream = resolved.is_some_and(|(_, upstream, _)| upstream);
            self.goal_x = resolved.and_then(|(.., x)| x);
        }
        self.finish(cx, bounds, outcome)
    }

    fn drag_to(&mut self, pos: Point, bounds: Rect) {
        let (idx, upstream, under) = self.hit(pos, bounds);
        self.buf.pointer_drag(idx, under, false);
        self.upstream = upstream && self.buf.caret == idx;
        self.scroll_caret_into_view(bounds);
        let left = self.text_left(bounds);
        let view = Rect::new(
            left,
            bounds.y0 + self.padding.y0,
            left + self.view_w(bounds),
            bounds.y1 - self.padding.y1 - self.bottom_reserve(bounds),
        );
        let outside = pos.y < view.y0
            || pos.y > view.y1
            || !self.word_wrap && (pos.x < view.x0 || pos.x > view.x1);
        self.drag_scroll.set(outside.then_some(pos));
    }

    fn caret_rect(&self, bounds: Rect) -> Rect {
        let x = self.text_left(bounds) - self.scroll_x + self.caret_x_in_row();
        let y = bounds.y0 + self.padding.y0 - self.scroll_y
            + self.caret_row() as f64 * self.line_height;
        Rect::new(x, y + 1.0, x + 1.5, y + self.line_height - 2.0)
    }

    fn handle_scrollbars(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect) -> bool {
        let (vt, vc) = (self.vbar_track(bounds), self.vbar_content(bounds));
        match self.vbar.handle_event(event, vt, self.scroll_y, vc) {
            ScrollbarOutcome::Consumed(next) => {
                if let Some(next) = next {
                    self.scroll_y = next;
                }
                cx.request_paint();
                return true;
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            ScrollbarOutcome::Ignored => {}
        }
        if self.word_wrap {
            return false;
        }
        let (ht, hc) = (self.hbar_track(bounds), self.hbar_content(bounds));
        match self.hbar.handle_event(event, ht, self.scroll_x, hc) {
            ScrollbarOutcome::Consumed(next) => {
                if let Some(next) = next {
                    self.scroll_x = next;
                }
                cx.request_paint();
                true
            }
            ScrollbarOutcome::VisualChanged => {
                cx.request_paint();
                false
            }
            ScrollbarOutcome::Ignored => false,
        }
    }

    fn paint_rows(
        &self,
        cx: &mut PaintCx<'_>,
        bounds: Rect,
        text_clip: Rect,
        focused: bool,
        font: &FontSpec,
        ink: Color,
    ) {
        let theme = *cx.theme();
        let base_y = bounds.y0 + self.padding.y0 - self.scroll_y;
        let first = ((self.scroll_y - self.padding.y0) / self.line_height)
            .floor()
            .max(0.0) as usize;
        let visible = (bounds.height() / self.line_height).ceil() as usize + 2;
        let last = (first + visible).min(self.rows.len());
        let sel = self.buf.selection_chars().filter(|_| focused);
        for r in first..last {
            let row = self.rows[r];
            let line = &self.lines[row.line];
            let y = base_y + r as f64 * self.line_height;
            // x of column `c` of this row.
            let ox = self.text_left(bounds) - self.scroll_x - line.xs[row.start];

            if let Some((s0, s1)) = sel {
                let hi0 = s0.max(line.start + row.start);
                let hi1 = s1.min(line.start + row.end);
                let newline_selected = self.is_last_row_of_line(r)
                    && s0 <= line.start + line.len()
                    && s1 > line.start + line.len();
                if hi0 < hi1 || newline_selected {
                    let x0 = ox + line.xs[hi0.max(line.start + row.start) - line.start];
                    let mut x1 = ox + line.xs[hi1.max(hi0) - line.start];
                    if newline_selected {
                        x1 += self.font_size * 0.35;
                    }
                    let color = theme.colors.focus_soft;
                    cx.fill_rect(Rect::new(x0, y, x1, y + self.line_height), color);
                }
            }

            if let Some((p0, p1)) = self.buf.preedit_chars() {
                let a = p0.max(line.start + row.start);
                let b = p1.min(line.start + row.end);
                if a < b {
                    let y = y + self.line_height - 2.0;
                    cx.fill_rect(
                        Rect::new(
                            ox + line.xs[a - line.start],
                            y,
                            ox + line.xs[b - line.start],
                            y + 1.0,
                        ),
                        theme.colors.text,
                    );
                }
            }

            let x_min = text_clip.x0 - ox;
            let x_max = text_clip.x1 - ox;
            if self.language.is_some() {
                for tok in &line.tokens {
                    let a = tok.start.max(row.start);
                    let b = tok.end().min(row.end);
                    if a >= b || line.xs[b] < x_min || line.xs[a] > x_max {
                        continue;
                    }
                    let run = &line.chars[a..b];
                    if run.iter().all(|c| c.is_whitespace()) {
                        continue;
                    }
                    cx.draw_text_styled(
                        run.iter().collect::<String>(),
                        Point::new(ox + line.xs[a], y),
                        self.font_size,
                        font.clone(),
                        token_color(tok.kind, &theme),
                    );
                }
            } else {
                let a = line.xs[row.start..=row.end]
                    .partition_point(|&x| x < x_min)
                    .saturating_sub(1)
                    + row.start;
                let b = (line.xs[row.start..=row.end].partition_point(|&x| x <= x_max) + row.start)
                    .min(row.end);
                if a < b {
                    cx.draw_text_styled(
                        line.chars[a..b].iter().collect::<String>(),
                        Point::new(ox + line.xs[a], y),
                        self.font_size,
                        font.clone(),
                        ink,
                    );
                }
            }
        }

        if focused && !self.read_only && !self.rows.is_empty() {
            cx.fill_rect(self.caret_rect(bounds), theme.colors.text);
        }
    }
}

/// Fills a line-number gutter from the left edge of a rounded box (radius `radius`) to
/// `right_x`, keeping the box's left corners rounded and its right edge square.
///
/// Only uses rounded-rect/rect fills (supported exactly by every backend): the gutter is
/// a fully rounded rect that overshoots `right_x` by the radius, and the overshoot is
/// painted back with `bg`. Paint the border stroke afterwards.
pub(crate) fn paint_gutter(
    cx: &mut PaintCx<'_>,
    bounds: Rect,
    radius: f64,
    right_x: f64,
    gutter: Color,
    bg: Color,
) {
    let inner = bounds.inset(-1.0);
    let r = (radius - 1.0).max(0.0);
    let right_x = right_x.min(inner.x1);
    if right_x <= inner.x0 {
        return;
    }
    let over = (right_x + r).min(inner.x1);
    cx.fill_rounded_rect(
        RoundedRect::from_rect(Rect::new(inner.x0, inner.y0, over, inner.y1), r),
        gutter,
    );
    if over > right_x {
        cx.fill_rect(Rect::new(right_x, inner.y0, over, inner.y1), bg);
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
        let caret = self.buf.caret;
        let (mut changed, mut deps) = self.buf.update_reactive();
        if changed {
            self.upstream = false;
            self.goal_x = None;
            // An edit from the context menu moved the caret; an outside write need not scroll.
            self.reveal_caret |= self.buf.caret != caret;
        }
        let (prop_changed, pdeps) = reactive::track_reads(|| {
            let next_ph = self.placeholder_source.eval();
            let ph_changed = next_ph != self.placeholder;
            self.placeholder = next_ph;
            let ln_changed = self.line_numbers_prop.update(&mut self.line_numbers);
            let lang_changed = self.language_prop.update(&mut self.language);
            let ro_changed = self.read_only_prop.update(&mut self.read_only);
            // Prose wraps unless told otherwise; code keeps its lines.
            let code = self.language.is_some() || self.line_numbers;
            let code_changed = std::mem::replace(&mut self.code, code) != code;
            if code_changed {
                self.lines_key = None;
                self.char_widths.clear();
            }
            let wrap = self
                .word_wrap_prop
                .as_ref()
                .map_or(!code, ReactiveProp::eval);
            let wrap_changed = std::mem::replace(&mut self.word_wrap, wrap) != wrap;
            ph_changed || wrap_changed || ln_changed || lang_changed || ro_changed
        });
        if self.word_wrap {
            self.scroll_x = 0.0;
        }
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
        let theme = cx.theme();
        let input = theme.input;
        let gap = f64::from(theme.metrics.gap_label);
        let code = theme.typography.code;
        let style = if self.code {
            code
        } else {
            theme.typography.body
        };
        let font_size = self.source_font_size.unwrap_or_else(|| style.size.into());
        self.code_leading = f64::from(code.line_height / code.size);
        let (x, y) = (f64::from(input.padding_x), gap * 2.0);
        self.padding = Insets::new(x, y, x, y);
        self.gutter_space = x * 2.0;
        let mono = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
        self.digit_width = cx.measure_text_styled("0000000000", font_size, &mono).width / 10.0;
        if self.measured_scale != cx.dpi_scale() || self.font_size != font_size {
            self.measured_scale = cx.dpi_scale();
            self.font_size = font_size;
            self.char_widths.clear();
            self.lines_key = None;
        }
        self.rebuild_lines(&|s, f| cx.measure_text_styled(s, font_size, f));
        let width = self.width.min(constraints.max.width);
        let height = match self.grow {
            Some((min, max)) => {
                let wrap = self.view_w(Rect::new(0.0, 0.0, width, 0.0));
                self.rebuild_rows(wrap);
                let rows = self.rows.len().clamp(min, max) as f64;
                let bar = self.bottom_reserve(Rect::new(0.0, 0.0, width, 0.0));
                (rows * self.line_height + self.padding.y_value() + bar)
                    .max(f64::from(input.height))
            }
            None => self.height,
        };
        Size::new(width, height.min(constraints.max.height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        let font_size = self.font_size;
        self.bounds = bounds;
        self.ensure_layout(&|s, f| cx.measure_text_styled(s, font_size, f), bounds);
        if std::mem::take(&mut self.reveal_caret) {
            self.scroll_caret_into_view(bounds);
        }
        self.clamp_scroll(bounds);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let focused = state.contains(NodeFlags::FOCUSED);
        let radius = f64::from(theme.input.radius);
        let ink = if state.contains(NodeFlags::DISABLED) {
            theme.colors.disabled_text
        } else {
            theme.colors.text
        };
        let gutter_w = self.gutter_w();
        let font = self.font();
        let invalid = self.invalid.get();
        crate::chrome::field_with(cx, bounds, state, invalid, self.read_only, |cx| {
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
        });

        // Content rect: bounds minus padding (rows never paint over the border/padding).
        let content = Rect::new(
            bounds.x0 + self.padding.x0,
            bounds.y0 + self.padding.y0,
            (bounds.x1 - self.padding.x1).max(bounds.x0 + self.padding.x0),
            (bounds.y1 - self.padding.y1).max(bounds.y0 + self.padding.y0),
        );
        // Text scrolls horizontally underneath the fixed gutter; 2px of slack on the
        // left keeps a caret at column 0 fully visible.
        let text_clip = Rect::new(
            (self.text_left(bounds) - 2.0).min(content.x1),
            content.y0,
            content.x1,
            content.y1,
        );

        if self.line_numbers {
            let numbers_clip = Rect::new(bounds.x0 + 1.0, content.y0, text_clip.x0, content.y1);
            cx.with_clip(numbers_clip, |cx| {
                let base_y = bounds.y0 + self.padding.y0 - self.scroll_y;
                for (r, row) in self.rows.iter().enumerate() {
                    let y = base_y + r as f64 * self.line_height;
                    if row.start != 0 || y + self.line_height < bounds.y0 || y > bounds.y1 {
                        continue;
                    }
                    cx.draw_text_styled(
                        format!("{:>3}", row.line + 1),
                        Point::new(bounds.x0 + self.padding.x0 * 0.5, y),
                        self.font_size,
                        font.clone(),
                        theme.colors.muted,
                    );
                }
            });
        }

        cx.with_clip(text_clip, |cx| {
            if self.buf.cached_text.is_empty() && !self.placeholder.is_empty() {
                cx.draw_text_styled(
                    self.placeholder.clone(),
                    Point::new(self.text_left(bounds), bounds.y0 + self.padding.y0),
                    self.font_size,
                    font.clone(),
                    theme.colors.muted,
                );
                if focused && !self.read_only {
                    cx.fill_rect(self.caret_rect(bounds), theme.colors.text);
                }
            } else {
                self.paint_rows(cx, bounds, text_clip, focused, &font, ink);
            }
        });

        self.vbar.paint(
            cx,
            self.vbar_track(bounds),
            self.scroll_y,
            self.vbar_content(bounds),
        );
        if !self.word_wrap {
            self.hbar.paint(
                cx,
                self.hbar_track(bounds),
                self.scroll_x,
                self.hbar_content(bounds),
            );
        }
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        let state = |w: &Self| (w.buf.caret, w.scroll_x, w.scroll_y);
        let before = state(self);
        if let Some(pos) = self.drag_scroll.due(now) {
            self.drag_to(pos, self.bounds);
            if before == state(self) {
                self.drag_scroll.set(None);
            }
        }
        (before != state(self), self.drag_scroll.is_active())
    }

    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        (!self.read_only).then(|| self.caret_rect(bounds))
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        self.vbar.hit_thumb(
            self.vbar_track(bounds),
            pos,
            self.scroll_y,
            self.vbar_content(bounds),
        ) || !self.word_wrap
            && self.hbar.hit_thumb(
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
        state: NodeFlags,
    ) -> Propagation {
        let font_size = self.font_size;
        self.ensure_layout(&|s, f| cx.measure_text_styled(s, font_size, f), bounds);
        if self.handle_scrollbars(cx, event, bounds) {
            return Propagation::Stop;
        }
        let policy = self.policy();
        let focused = state.contains(NodeFlags::FOCUSED);
        match event {
            Event::FocusLost => {
                self.buf.end_drag();
                self.drag_scroll.set(None);
                if self.buf.handle_ime(&ImeEvent::Disabled, policy) == Outcome::Edited {
                    self.after_edit(cx, bounds);
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                self.buf.prepare_context_menu(self.hit(*pos, bounds).0);
                self.buf.open_context_menu(cx, *pos, policy);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                click_count,
                modifiers,
            } => {
                let (idx, upstream, under) = self.hit(*pos, bounds);
                let shift = modifiers.contains(Modifiers::SHIFT);
                self.buf
                    .pointer_down(idx, under, *click_count, shift, false);
                self.upstream = upstream && self.buf.caret == idx;
                self.goal_x = None;
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if self.buf.is_dragging() => {
                self.drag_to(*pos, bounds);
                self.goal_x = None;
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp { .. } | Event::PointerCancel => {
                self.buf.end_drag();
                self.drag_scroll.set(None);
                Propagation::Continue
            }
            Event::PointerWheel {
                delta_x,
                delta_y,
                modifiers,
                ..
            } => {
                let (mut dx, mut dy) = (*delta_x, *delta_y);
                if modifiers.contains(Modifiers::SHIFT) && dx.abs() < 1e-6 {
                    dx = dy;
                    dy = 0.0;
                }
                let step = self.line_height * 2.0;
                let (old_x, old_y) = (self.scroll_x, self.scroll_y);
                self.scroll_y = (self.scroll_y - dy * step).clamp(0.0, self.max_scroll_y(bounds));
                self.scroll_x = (self.scroll_x - dx * step).clamp(0.0, self.max_scroll_x(bounds));
                if (self.scroll_x - old_x).abs() > 0.01 || (self.scroll_y - old_y).abs() > 0.01 {
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::PointerPan {
                delta_x, delta_y, ..
            } => {
                let (old_x, old_y) = (self.scroll_x, self.scroll_y);
                self.scroll_y = (old_y - delta_y).clamp(0.0, self.max_scroll_y(bounds));
                self.scroll_x = (old_x - delta_x).clamp(0.0, self.max_scroll_x(bounds));
                if (self.scroll_x - old_x).abs() > 0.01 || (self.scroll_y - old_y).abs() > 0.01 {
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::TextInput(text) if focused && policy.editable => {
                let outcome = self.buf.insert_typed(text, policy);
                self.finish(cx, bounds, outcome)
            }
            Event::Ime(ime) if focused => {
                let outcome = self.buf.handle_ime(ime, policy);
                self.finish(cx, bounds, outcome)
            }
            Event::KeyDown { key, modifiers } if focused => match command_for(*key, *modifiers) {
                Some(command) => self.execute(cx, bounds, command),
                None => Propagation::Continue,
            },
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
        if self.read_only {
            node.set_read_only();
        } else {
            node.add_action(sagui_core::accesskit::Action::SetValue);
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        bounds: Rect,
        state: NodeFlags,
    ) {
        if state.contains(NodeFlags::DISABLED) || self.read_only {
            return;
        }
        if req.action == sagui_core::accesskit::Action::SetValue
            && let Some(sagui_core::accesskit::ActionData::Value(val)) = &req.data
        {
            let outcome = self.buf.replace_all(val);
            self.finish(cx, bounds, outcome);
        }
    }
}
