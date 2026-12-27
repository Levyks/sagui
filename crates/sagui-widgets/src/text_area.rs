//! The multi-line text engine shared by [`multi_line_text_box`](crate::multi_line_text_box)
//! and [`code_box`](crate::code_box): caret, selection, undo, scrolling and layout.
//!
//! What only code has (highlighting, line numbers and marks) comes in through
//! [`CodeLayer`], so that a plain text box does not link it.

use crate::code_marks::{MarkRow, MarkSlot, MarkText};
use crate::edit_command::{EditCommand, Motion, command_for};
use crate::label::{IntoTextSource, TextSource};
use crate::scroll::{Scrollbar, ScrollbarOutcome};
use crate::syntax::{LineState, TokenKind};
use crate::text_boundary::snap_to_grapheme;
use crate::text_edit::{DragScroll, EditPolicy, Outcome, TextBuffer, TextLink, TextScroll};
use crate::text_lines::{LineInfo, Lines, Shaper, Span};
use crate::textbox::InputRestyle;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, ImeEvent, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
#[cfg(feature = "a11y")]
use sagui_core::localization::Localization;
use sagui_core::reactive::{self, Binding, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight, Theme};
use sagui_core::tree::TextInputState;
use sagui_core::tree::{CursorType, Cx, NodeFlags, TextInputKind, TreeLayoutCx, UiTree, Widget};

use std::cell::Cell;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

/// What makes a box show code.
pub(crate) trait CodeLayer {
    /// Reads the reactive properties. Returns whether the lines must be highlighted
    /// again, and whether anything changed.
    fn update(&mut self) -> (bool, bool);
    /// The coloured runs of one line, covering all of it; `state` moves on to where the
    /// next line starts.
    fn highlight(&self, line: &str, state: &mut LineState) -> Vec<Span>;
    fn color(&self, kind: TokenKind, theme: &Theme) -> Color;
    fn line_numbers(&self) -> bool;
    /// The background of the line numbers, `width` wide from the left edge of the box.
    fn paint_gutter(
        &self,
        cx: &mut PaintCx<'_>,
        bounds: Rect,
        width: f64,
        style: &crate::textbox::InputStyle,
    );
    /// The number of line `line`, counted from 0.
    fn paint_number(&self, cx: &mut PaintCx<'_>, line: usize, at: Point, size: f64);
    /// [`Widget::preview_key`]; `editable` is whether the box can be typed in now.
    fn preview_key(&mut self, key: Key, modifiers: Modifiers, editable: bool) -> bool;
    fn focused_by_tab(&mut self);
    /// The text was changed by something that sends no event.
    #[cfg(feature = "a11y")]
    fn touched(&mut self);
    /// What showing code does with an event: `None` leaves it to the text editor.
    fn event(
        &mut self,
        buf: &mut TextBuffer,
        event: &Event,
        policy: EditPolicy,
        tab_width: usize,
    ) -> Option<Outcome>;
    #[cfg(feature = "a11y")]
    fn localize(&mut self, localization: &Localization);
    #[cfg(feature = "a11y")]
    fn describe(&self, node: &mut sagui_core::accesskit::Node);
    /// Paints the box instead of the frame of a field, while it is read-only.
    fn frame(&self) -> Option<FramePaint>;
    fn marks(&self) -> Option<&MarkSlot>;
    fn marks_mut(&mut self) -> Option<&mut MarkSlot>;
}

/// The bounds and state of a box, painted in its own way.
pub(crate) type FramePaint = fn(&mut PaintCx<'_>, Rect, NodeFlags, &InputRestyle);

/// The code layer as it is handed to [`Area::build`], behind a thin pointer.
///
/// It must not be passed as `Option<Box<dyn CodeLayer>>`: the vtable half of that `None` is
/// undefined, so the compiler takes the only vtable there is to be the value in every
/// case, writes it into `build`, and a plain text box then links the whole layer.
pub(crate) struct CodeSlot(pub Box<dyn CodeLayer>);

/// The properties that both boxes have.
pub(crate) struct Area {
    pub text: Binding<String>,
    /// The text has nowhere to be written to: the box is read-only.
    pub shown: bool,
    pub placeholder: TextSource,
    pub font_size: Option<f64>,
    pub width: f64,
    pub height: f64,
    pub rows: Option<(usize, usize)>,
    pub max_length: Option<usize>,
    pub show_count: bool,
    pub tab_width: usize,
    pub word_wrap: Option<ReactiveProp<bool>>,
    pub read_only: Option<ReactiveProp<bool>>,
    pub link: Option<Box<dyn TextLink>>,
    pub restyle: InputRestyle,
    /// The text is in the fixed-width family.
    pub mono: bool,
    /// Almost no room at the sides, for a box without a frame.
    pub bare: bool,
}

impl Area {
    pub fn new(text: Binding<String>, width: f64, height: f64) -> Self {
        Self {
            text,
            shown: false,
            placeholder: "".into_text_source(),
            font_size: None,
            width,
            height,
            rows: None,
            max_length: None,
            show_count: false,
            tab_width: 4,
            word_wrap: None,
            read_only: None,
            link: None,
            restyle: None,
            mono: false,
            bare: false,
        }
    }

    pub fn build(
        self,
        tree: &mut UiTree,
        mut options: crate::form::InputOptions<String>,
        code: Option<Box<CodeSlot>>,
    ) -> NodeId {
        let invalid = Rc::new(Cell::new(false));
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
        buf.link = self.link;
        if self.shown {
            // Reading starts at the top, not where typing would.
            buf.select(0, 0);
        }
        options.insert(
            tree,
            self.text,
            TextAreaWidget {
                buf,
                restyle: self.restyle,
                mono: self.mono,
                bare: self.bare,
                shown: self.shown,
                placeholder_source: self.placeholder,
                placeholder: String::new(),
                source_font_size: self.font_size,
                font_size: 0.0,
                width: self.width,
                height: self.height,
                grow: self.rows,
                padding: Insets::ZERO,
                digit_width: 0.0,
                digit_center: 0.0,
                gutter_space: 0.0,
                invalid,
                word_wrap_prop: self.word_wrap,
                word_wrap: false,
                line_numbers: false,
                code: code.map(|slot| slot.0),
                code_leading: 1.0,
                read_only_prop: self.read_only,
                read_only: false,
                disabled: false,
                warned: false,
                scroll_x: 0.0,
                scroll_y: 0.0,
                line_height: 0.0,
                layout: Lines::default(),
                stale: true,
                tab_width: self.tab_width,
                scroll_to: None,
                advance: None,
                char_widths: sagui_core::map::Map::default(),
                measured_scale: 0.,
                text_probe: Size::ZERO,
                bounds: Rect::ZERO,
                upstream: false,
                goal_x: None,
                reveal_caret: false,
                drag_scroll: DragScroll::default(),
                vbar: Scrollbar::default(),
                hbar: Scrollbar::horizontal(),
            },
        )
    }
}

/// The builder methods that both boxes have, on a type with an `area` field.
macro_rules! area_methods {
    () => {
        /// A hint shown while the box is empty.
        #[inline(never)]
        pub fn placeholder(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.area.placeholder = text.into_text_source();
            self
        }

        #[inline(never)]
        pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> Self {
            self.area.width = width.into();
            self.area.height = height.into();
            self
        }

        /// The text size in DIP. The default is that of the theme.
        #[inline(never)]
        pub fn font_size(mut self, size: impl Into<f64>) -> Self {
            self.area.font_size = Some(size.into().max(1.0));
            self
        }

        /// Makes the height follow the text, between `min` and `max` visual rows
        /// (wrapped rows count). Longer text scrolls inside. This replaces the fixed
        /// height of [`size`](Self::size); an explicit `.height(..)` still wins.
        #[inline(never)]
        pub fn rows(mut self, min: usize, max: usize) -> Self {
            let min = min.max(1);
            self.area.rows = Some((min, max.max(min)));
            self
        }

        /// The longest text that can be typed or pasted, in grapheme clusters; a line
        /// break counts as one. Longer text written by the application is shown whole.
        #[inline(never)]
        pub fn max_length(mut self, max: usize) -> Self {
            self.area.max_length = Some(max);
            self
        }

        /// Shows the number of characters under the box, with the limit of
        /// [`max_length`](Self::max_length) if there is one.
        #[inline(never)]
        pub fn show_count(mut self) -> Self {
            self.area.show_count = true;
            self
        }

        /// Wraps long logical lines into visual rows at the available width (breaking at
        /// whitespace, falling back to a char break). Disables horizontal scrolling.
        #[inline(never)]
        pub fn word_wrap(mut self, enabled: impl sagui_core::reactive::IntoReactive<bool>) -> Self {
            self.area.word_wrap = Some(enabled.into_reactive());
            self
        }

        /// Read-only mode: no caret, typing, paste, cut, or undo. Selection, Ctrl+A,
        /// Ctrl+C, and the context menu's Copy keep working.
        #[inline(never)]
        pub fn read_only(
            mut self,
            read_only: impl sagui_core::reactive::IntoReactive<bool>,
        ) -> Self {
            self.area.read_only = Some(read_only.into_reactive());
            self
        }

        /// Attaches a [`TextHandle`](crate::TextHandle): the selection, edits and
        /// scrolling, from the application.
        #[inline(never)]
        pub fn text_handle(mut self, handle: crate::TextHandle) -> Self {
            self.area.link = Some(handle.link());
            self
        }
    };
}
pub(crate) use area_methods;

pub(crate) struct TextAreaWidget {
    buf: TextBuffer,
    restyle: InputRestyle,
    mono: bool,
    bare: bool,
    shown: bool,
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
    /// From the top of a line of code to the middle of its digits.
    digit_center: f64,
    gutter_space: f64,
    invalid: Rc<Cell<bool>>,
    word_wrap_prop: Option<ReactiveProp<bool>>,
    word_wrap: bool,
    line_numbers: bool,
    /// `None` for plain text.
    code: Option<Box<dyn CodeLayer>>,
    /// Line height over text size of the code style.
    code_leading: f64,
    read_only_prop: Option<ReactiveProp<bool>>,
    read_only: bool,
    disabled: bool,
    /// `.read_only(false)` on shown text was already reported.
    warned: bool,
    scroll_x: f64,
    scroll_y: f64,
    line_height: f64,
    layout: Lines,
    /// Build all lines again: the font or the language changed.
    stale: bool,
    tab_width: usize,
    /// Where the handle asked to scroll, carried out at the next layout.
    scroll_to: Option<TextScroll>,
    /// The advance of the monospace font, in code.
    advance: Option<f64>,
    char_widths: sagui_core::map::Map<char, f64>,
    measured_scale: f64,
    /// A sample as last measured. It differs under another text measurer.
    text_probe: Size,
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

impl TextAreaWidget {
    pub(crate) fn finger_event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
    ) -> Propagation {
        match *event {
            Event::LongPress { pos } => {
                let (idx, _, under) = self.hit(pos, bounds);
                self.buf.hold(idx, under, false);
                self.upstream = false;
                self.goal_x = None;
                cx.request_paint();
            }
            Event::MoveSelection { end, pos } => {
                let (idx, upstream, _) = self.hit(pos, bounds);
                self.buf.move_end(end, idx);
                self.upstream = upstream && self.buf.caret == idx;
                self.goal_x = None;
                self.after_move(cx, bounds);
            }
            Event::TextTools { area } => self.buf.open_tools(cx, area, self.policy()),
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }

    /// The caret at both ends of the selection, `None` for one out of view.
    pub(crate) fn selection_ends(&self, bounds: Rect) -> [Option<Rect>; 2] {
        let (start, end) = self.buf.selection_or_caret();
        [(start, false), (end, end > start)].map(|(idx, upstream)| {
            let row = self.row_of(idx, upstream);
            let caret = self.caret_at(self.x_in_row(idx, row), row, bounds);
            let shown = bounds.inflate(2.0, 0.0).contains(caret.center());
            shown.then_some(caret)
        })
    }

    fn font(&self) -> FontSpec {
        if self.code.is_some() || self.mono {
            FontSpec::new(FontFamily::Monospace, FontWeight::Normal)
        } else {
            FontSpec::default()
        }
    }

    fn gutter_w(&self) -> f64 {
        if !self.line_numbers {
            return 0.0;
        }
        let digits = self.layout.lines.len().max(1).to_string().len().max(3);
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

    fn max_scroll_x(&self, bounds: Rect) -> f64 {
        if self.word_wrap {
            0.0
        } else {
            (self.layout.max_width + 2.0 - self.view_w(bounds)).max(0.0)
        }
    }

    fn hbar_visible(&self, bounds: Rect) -> bool {
        self.max_scroll_x(bounds) > 0.5
    }

    fn bottom_reserve(&self, bounds: Rect) -> f64 {
        if self.hbar_visible(bounds) {
            self.hbar.breadth() - 2.0
        } else {
            0.0
        }
    }

    fn max_scroll_y(&self, bounds: Rect) -> f64 {
        let content_h = self.layout.rows.len() as f64 * self.line_height
            + self.padding.y_value()
            + self.bottom_reserve(bounds);
        (content_h - bounds.height()).max(0.0)
    }

    fn vbar_track(&self, bounds: Rect) -> Rect {
        let bottom = if self.hbar_visible(bounds) {
            self.hbar.breadth()
        } else {
            0.0
        };
        Rect::new(bounds.x0, bounds.y0, bounds.x1 - 1.0, bounds.y1 - bottom)
    }

    fn hbar_track(&self, bounds: Rect) -> Rect {
        let right = if self.max_scroll_y(bounds) > 0.5 {
            self.vbar.breadth()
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

    /// Brings the offsets and tokens of the lines up to date with the text: all of them
    /// after a change of font or language, else the ones an edit touched.
    fn rebuild_lines(&mut self, measure: &dyn Fn(&str, &FontSpec) -> Size) {
        let all = self.stale;
        let damage = self.buf.take_damage();
        if let Some(marks) = self.code.as_mut().and_then(|code| code.marks_mut()) {
            marks.0.follow(damage, &self.buf.cached_text);
        }
        if !all && damage.is_none() {
            return;
        }
        let font = self.font();
        let mono = self.code.is_some();
        if all {
            self.line_height = if mono {
                self.font_size * self.code_leading
            } else {
                (measure("Ag", &font).height * 1.1).max(self.font_size * 1.3)
            };
            self.advance = mono.then(|| measure("0000000000", &font).width / 10.0);
        }
        let code = self.code.as_deref();
        let highlight =
            code.map(|code| move |line: &str, state: &mut LineState| code.highlight(line, state));
        let mut shaper = Shaper {
            measure,
            font,
            advance: self.advance,
            widths: &mut self.char_widths,
            tab_width: self.tab_width,
            highlight: highlight.as_ref().map(|f| f as _),
        };
        match damage.filter(|_| !all) {
            Some(damage) => self
                .layout
                .update(&mut shaper, &self.buf.cached_text, damage),
            None => self.layout.rebuild(&mut shaper, &self.buf.cached_text),
        }
        self.stale = false;
    }

    fn ensure_layout(&mut self, measure: &dyn Fn(&str, &FontSpec) -> Size, bounds: Rect) {
        self.rebuild_lines(measure);
        let wrap = self.word_wrap.then(|| self.view_w(bounds));
        self.layout.wrap(wrap);
        self.settle_rows(measure, bounds);
    }

    /// A monospace font does not kern.
    fn settle_rows(&mut self, measure: &dyn Fn(&str, &FontSpec) -> Size, bounds: Rect) {
        if self.advance.is_none() {
            let (rows, font) = (self.visible_rows(bounds), self.font());
            self.layout.settle(rows, &|text| measure(text, &font).width);
        }
    }

    /// The rows that can be seen.
    fn visible_rows(&self, bounds: Rect) -> std::ops::Range<usize> {
        let first = ((self.scroll_y - self.padding.y0) / self.line_height)
            .floor()
            .max(0.0) as usize;
        let visible = ((bounds.height() / self.line_height).ceil() as usize).saturating_add(2);
        // Lines of no height would be without number.
        let visible = visible.min(self.layout.rows.len());
        let last = (first.saturating_add(visible)).min(self.layout.rows.len());
        first.min(last)..last
    }

    fn line_of(&self, idx: usize) -> usize {
        self.layout
            .lines
            .partition_point(|l| l.start <= idx)
            .saturating_sub(1)
    }

    fn is_last_row_of_line(&self, r: usize) -> bool {
        let row = self.layout.rows[r];
        r + 1 == self.layout.line_first_row[row.line + 1]
    }

    /// Visual row containing char `idx` (`upstream` prefers the end of a wrapped row).
    fn row_of(&self, idx: usize, upstream: bool) -> usize {
        if self.layout.rows.is_empty() {
            return 0;
        }
        let li = self.line_of(idx);
        let line = &self.layout.lines[li];
        let col = idx.saturating_sub(line.start).min(line.len());
        let (r0, r1) = (
            self.layout.line_first_row[li],
            self.layout.line_first_row[li + 1],
        );
        for (r, row) in self.layout.rows.iter().enumerate().take(r1).skip(r0) {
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
        self.x_in_row(self.buf.caret, self.caret_row())
    }

    /// The x of the caret before char `idx` in row `r`, from the start of the row.
    fn x_in_row(&self, idx: usize, r: usize) -> f64 {
        let Some(row) = self.layout.rows.get(r) else {
            return 0.0;
        };
        let line = &self.layout.lines[row.line];
        let col = idx.saturating_sub(line.start).min(line.len());
        line.xs[col] - line.xs[row.start]
    }

    /// Char index (and upstream affinity) nearest to `x` (relative to the row start) in row `r`.
    fn col_in_row(&self, r: usize, x: f64) -> (usize, bool) {
        let row = self.layout.rows[r];
        let line = &self.layout.lines[row.line];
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
        if self.layout.rows.is_empty() {
            return (0, false, 0);
        }
        let y = pos.y - (bounds.y0 + self.padding.y0) + self.scroll_y;
        let r = ((y / self.line_height).floor().max(0.0) as usize).min(self.layout.rows.len() - 1);
        let x = pos.x - self.text_left(bounds) + self.scroll_x;
        let (idx, upstream) = self.col_in_row(r, x);
        let row = self.layout.rows[r];
        let line = &self.layout.lines[row.line];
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
            let last = self.layout.rows.len().saturating_sub(1);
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
                let row = *self.layout.rows.get(r)?;
                let start = self.layout.lines[row.line].start;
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
        self.scroll_into_view(self.buf.caret, self.upstream, bounds);
    }

    fn scroll_into_view(&mut self, idx: usize, upstream: bool, bounds: Rect) {
        if self.layout.rows.is_empty() {
            return;
        }
        let r = self.row_of(idx, upstream);
        let top = r as f64 * self.line_height;
        let view_h = (bounds.height() - self.padding.y_value() - self.bottom_reserve(bounds))
            .max(self.line_height);
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if top + self.line_height > self.scroll_y + view_h {
            self.scroll_y = top + self.line_height - view_h;
        }
        if !self.word_wrap {
            let x = self.x_in_row(idx, r);
            let view_w = self.view_w(bounds);
            if x < self.scroll_x {
                self.scroll_x = x;
            } else if x + 2.0 > self.scroll_x + view_w {
                self.scroll_x = x + 2.0 - view_w;
            }
        }
        self.clamp_scroll(bounds);
    }

    fn scroll_as_asked(&mut self, to: TextScroll, bounds: Rect) {
        match to {
            TextScroll::Line(line) => {
                let line = line.min(self.layout.lines.len().saturating_sub(1));
                if let Some(&row) = self.layout.line_first_row.get(line) {
                    self.scroll_y = row as f64 * self.line_height;
                    self.clamp_scroll(bounds);
                }
            }
            TextScroll::Char(idx) => self.scroll_into_view(idx, false, bounds),
        }
    }

    fn line_bytes(&self, line: usize) -> std::ops::Range<usize> {
        self.layout.bytes_of(line, self.buf.cached_text.len())
    }

    /// The tooltips of the marks: `true` if the event was only for them.
    fn marks_event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect) -> bool {
        let gutter = bounds.x0 + self.gutter_w();
        let origin = Point::new(
            self.text_left(bounds) - self.scroll_x,
            bounds.y0 + self.padding.y0 - self.scroll_y,
        );
        let Some(marks) = self.code.as_mut().and_then(|code| code.marks_mut()) else {
            return false;
        };
        let text = MarkText {
            layout: &self.layout,
            len: self.buf.cached_text.len(),
            bounds,
            gutter,
            origin,
            line_height: self.line_height,
            dragging: self.buf.is_dragging(),
        };
        marks.0.event(cx, event, &text)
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
        self.caret_at(self.caret_x_in_row(), self.caret_row(), bounds)
    }

    /// The caret at `x` in visual row `row`.
    fn caret_at(&self, x: f64, row: usize, bounds: Rect) -> Rect {
        let x = self.text_left(bounds) - self.scroll_x + x;
        let y = bounds.y0 + self.padding.y0 - self.scroll_y + row as f64 * self.line_height;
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
        let sel = self.buf.selection_chars().filter(|_| focused);
        let marks = self.code.as_deref().and_then(|code| code.marks());
        for r in self.visible_rows(bounds) {
            let row = self.layout.rows[r];
            let line = &self.layout.lines[row.line];
            let y = base_y + r as f64 * self.line_height;
            // x of column `c` of this row.
            let ox = self.text_left(bounds) - self.scroll_x - line.xs[row.start];

            let marked = marks.map(|_| MarkRow {
                line,
                row,
                bytes: self.line_bytes(row.line),
                last_of_line: self.is_last_row_of_line(r),
                origin: Point::new(ox, y),
                height: self.line_height,
            });
            if let (Some(marks), Some(marked)) = (marks, &marked) {
                marks.0.paint_row(cx, marked, true);
            }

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
            // One run (plain text, or a long line without highlighting) is cut to what
            // can be seen.
            if let Some(code) = self.code.as_deref().filter(|_| line.tokens.len() > 1) {
                for tok in &line.tokens {
                    let a = tok.start.max(row.start);
                    let b = tok.end.min(row.end);
                    if a >= b || line.xs[b] < x_min || line.xs[a] > x_max {
                        continue;
                    }
                    let run = &line.chars[a..b];
                    if run.iter().all(|c| c.is_whitespace()) {
                        continue;
                    }
                    let color = code.color(tok.kind, &theme);
                    self.draw_run(cx, line, a..b, Point::new(ox, y), font, color);
                }
            } else {
                let a = line.xs[row.start..=row.end]
                    .partition_point(|&x| x < x_min)
                    .saturating_sub(1)
                    + row.start;
                let b = (line.xs[row.start..=row.end].partition_point(|&x| x <= x_max) + row.start)
                    .min(row.end);
                if a < b {
                    let ink = match (self.code.as_deref(), line.tokens.first()) {
                        (Some(code), Some(tok)) if tok.kind != TokenKind::Plain => {
                            code.color(tok.kind, &theme)
                        }
                        _ => ink,
                    };
                    self.draw_run(cx, line, a..b, Point::new(ox, y), font, ink);
                }
            }
            if let (Some(marks), Some(marked)) = (marks, &marked) {
                marks.0.paint_row(cx, marked, false);
            }
        }

        if focused && !self.read_only && !self.layout.rows.is_empty() {
            cx.fill_rect(self.caret_rect(bounds), theme.colors.text);
        }
    }

    fn on_event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let font_size = self.font_size;
        self.ensure_layout(&|s, f| cx.measure_text_styled(s, font_size, f), bounds);
        if self.marks_event(cx, event, bounds) {
            return Propagation::Stop;
        }
        if self.handle_scrollbars(cx, event, bounds) {
            return Propagation::Stop;
        }
        let policy = self.policy();
        let focused = state.contains(NodeFlags::FOCUSED);
        if (focused || matches!(event, Event::FocusLost))
            && let Some(code) = &mut self.code
            && let Some(outcome) = code.event(&mut self.buf, event, policy, self.tab_width)
        {
            return self.finish(cx, bounds, outcome);
        }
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
            Event::LongPress { .. } | Event::MoveSelection { .. } | Event::TextTools { .. } => {
                crate::text_edit::fingers().map_or(Propagation::Continue, |fingers| {
                    (fingers.on_area)(self, cx, event, bounds)
                })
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
            } if event.scroll_delta(1.0).is_some() => {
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
            Event::ReplaceText {
                range,
                text,
                selection,
                composing,
            } if focused => {
                let outcome =
                    self.buf
                        .replace_text(policy, range, text, *selection, composing.as_ref());
                self.finish(cx, bounds, outcome)
            }
            Event::KeyDown { key, modifiers } if focused => match command_for(*key, *modifiers) {
                Some(command) => self.execute(cx, bounds, command),
                None => Propagation::Continue,
            },
            _ => Propagation::Continue,
        }
    }

    /// Draws the chars `range` of `line`, leaving out the tabs: what follows one starts at
    /// its own offset. `origin` is where column 0 of the line is.
    fn draw_run(
        &self,
        cx: &mut PaintCx<'_>,
        line: &LineInfo,
        range: std::ops::Range<usize>,
        origin: Point,
        font: &FontSpec,
        color: Color,
    ) {
        let mut at = range.start;
        for run in line.chars[range].split(|&c| c == '\t') {
            if !run.is_empty() {
                cx.draw_text_styled(
                    run.iter().collect::<String>(),
                    Point::new(origin.x + line.xs[at], origin.y),
                    self.font_size,
                    font.clone(),
                    color,
                );
            }
            at += run.len() + 1;
        }
    }
}

impl Widget for TextAreaWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Text)
    }

    /// A press on a scroll bar or on the line numbers is not one on the text.
    fn keeps_focus_on_press(&self, pos: Point, bounds: Rect) -> bool {
        let (vt, ht) = (self.vbar_track(bounds), self.hbar_track(bounds));
        self.vbar
            .hit_track(vt, pos, self.scroll_y, self.vbar_content(bounds))
            || self
                .hbar
                .hit_track(ht, pos, self.scroll_x, self.hbar_content(bounds))
            || pos.x < bounds.x0 + self.gutter_w()
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let caret = self.buf.caret;
        let (mut changed, mut deps) = self.buf.update_reactive();
        if std::mem::take(&mut self.buf.written)
            && let Some(marks) = self.code.as_mut().and_then(|code| code.marks_mut())
        {
            marks.0.replaced();
        }
        if changed {
            self.upstream = false;
            self.goal_x = None;
            // An edit from the context menu moved the caret; an outside write need not scroll.
            self.reveal_caret |= self.buf.caret != caret && !self.shown;
        }
        let (prop_changed, pdeps) = reactive::track_reads(|| {
            let next_ph = self.placeholder_source.eval();
            let ph_changed = next_ph != self.placeholder;
            self.placeholder = next_ph;
            let (relines, code_changed) = match &mut self.code {
                Some(code) => code.update(),
                None => (false, false),
            };
            self.stale |= relines;
            let numbers = self.code.as_ref().is_some_and(|c| c.line_numbers());
            self.line_numbers = numbers;
            let mut read_only = self
                .read_only_prop
                .as_ref()
                .map_or(self.shown, ReactiveProp::eval);
            if self.shown && !read_only {
                read_only = true;
                if !std::mem::replace(&mut self.warned, true) {
                    #[cfg(debug_assertions)]
                    eprintln!(
                        "sagui: `.read_only(false)` on a box that shows a text with no signal \
                         to write to; it stays read-only."
                    );
                }
            }
            let ro_changed = std::mem::replace(&mut self.read_only, read_only) != read_only;
            // Prose wraps unless told otherwise; code keeps its lines.
            let wrap = self
                .word_wrap_prop
                .as_ref()
                .map_or(self.code.is_none(), ReactiveProp::eval);
            let wrap_changed = std::mem::replace(&mut self.word_wrap, wrap) != wrap;
            ph_changed || wrap_changed || code_changed || ro_changed
        });
        if self.word_wrap {
            self.scroll_x = 0.0;
        }
        deps.extend(pdeps);
        changed |= prop_changed;
        // After the properties, so that the handle sees whether the box is read-only now.
        // The handle acts for the user, who cannot edit a disabled box.
        let mut policy = self.policy();
        policy.editable &= !self.disabled;
        let (effect, handle_deps) = self.buf.run_link(policy);
        deps.extend(handle_deps);
        if effect.changed {
            self.upstream = false;
            self.goal_x = None;
            changed = true;
        }
        self.reveal_caret |= effect.reveal;
        if effect.reveal || effect.scroll.is_some() {
            self.scroll_to = effect.scroll;
        }
        (changed, deps)
    }

    fn has_pending_change(&self) -> bool {
        let marks = self.code.as_deref().and_then(|code| code.marks());
        marks.is_some_and(|marks| marks.0.has_pending())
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
        let style = if self.code.is_some() {
            code
        } else {
            theme.typography.body
        };
        let font_size = self.source_font_size.unwrap_or_else(|| style.size.into());
        self.code_leading = f64::from(code.line_height / code.size);
        // Bare text starts where the things around it do.
        let side = if self.bare {
            0.0
        } else {
            f64::from(input.padding_x)
        };
        let (x, y) = (side, gap * 2.0);
        self.padding = Insets::new(x, y, x, y);
        self.gutter_space = x * 2.0;
        if self.code.is_some() {
            let mono = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
            self.digit_width = cx.measure_text_styled("0000000000", font_size, &mono).width / 10.0;
            // Digits are about 0.7 of the size over the baseline.
            self.digit_center = cx
                .text_baseline(font_size, &mono)
                .map_or(font_size * 0.55, |at| at - font_size * 0.35);
        }
        let probe = cx.measure_text_styled("Ag... 0123456789", font_size, &self.font());
        if self.measured_scale != cx.dpi_scale()
            || self.font_size != font_size
            || self.text_probe != probe
        {
            self.text_probe = probe;
            self.measured_scale = cx.dpi_scale();
            self.font_size = font_size;
            self.char_widths.clear();
            self.stale = true;
        }
        self.rebuild_lines(&|s, f| cx.measure_text_styled(s, font_size, f));
        if self.grow.is_some() {
            // One row is as high as an input, with its text where the input has it.
            let glyphs = cx.measure_text_styled("Ag", font_size, &self.font()).height;
            let above = ((f64::from(input.height) - glyphs) * 0.5).max(0.0);
            let below = (f64::from(input.height) - self.line_height - above).max(0.0);
            self.padding = Insets::new(x, above, x, below);
        }
        let width = self.width.min(constraints.max.width);
        let height = match self.grow {
            Some((min, max)) => {
                let wrap = self.view_w(Rect::new(0.0, 0.0, width, 0.0));
                self.layout.wrap(self.word_wrap.then_some(wrap));
                let rows = self.layout.rows.len().clamp(min, max) as f64;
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
        if let Some(to) = self.scroll_to.take() {
            self.scroll_as_asked(to, bounds);
        }
        self.clamp_scroll(bounds);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let focused = state.contains(NodeFlags::FOCUSED);
        let ink = if state.contains(NodeFlags::DISABLED) {
            theme.colors.disabled_text
        } else {
            theme.colors.text
        };
        let gutter_w = self.gutter_w();
        let font = self.font();
        let invalid = self.invalid.get();
        let (read_only, restyle) = (self.read_only, &self.restyle);
        let quiet = self.code.as_deref().and_then(|code| code.frame());
        match quiet.filter(|_| read_only && !invalid) {
            Some(frame) => frame(cx, bounds, state, restyle),
            None => {
                crate::chrome::field_with(
                    cx,
                    bounds,
                    state,
                    invalid,
                    read_only,
                    restyle,
                    |cx, style| {
                        if let Some(code) = self.code.as_deref().filter(|_| self.line_numbers) {
                            code.paint_gutter(cx, bounds, gutter_w, style);
                        }
                    },
                );
            }
        }

        // A box to read without a frame, as in `details`, still shows where the
        // keyboard is.
        if self.bare && read_only && state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, bounds, theme.row.radius);
        }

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

        if let Some(code) = self.code.as_deref().filter(|_| self.line_numbers) {
            let numbers_clip = Rect::new(bounds.x0 + 1.0, content.y0, text_clip.x0, content.y1);
            cx.with_clip(numbers_clip, |cx| {
                let base_y = bounds.y0 + self.padding.y0 - self.scroll_y;
                for r in self.visible_rows(bounds) {
                    let row = self.layout.rows[r];
                    let y = base_y + r as f64 * self.line_height;
                    if row.start != 0 || y + self.line_height < bounds.y0 || y > bounds.y1 {
                        continue;
                    }
                    let at = Point::new(bounds.x0 + self.padding.x0 * 0.5, y);
                    code.paint_number(cx, row.line, at, self.font_size);
                    if let Some(marks) = code.marks() {
                        // In the room right of the numbers.
                        let x = bounds.x0 + gutter_w - self.padding.x0 * 0.6;
                        // Level with the middle of the digits.
                        let center = Point::new(x, y + self.digit_center);
                        let size = (self.padding.x0 * 0.7).min(self.line_height * 0.4);
                        marks
                            .0
                            .paint_sign(cx, self.line_bytes(row.line), center, size);
                    }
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

    #[cfg(feature = "a11y")]
    fn localization_changed(&mut self, localization: &Localization) {
        if let Some(code) = &mut self.code {
            code.localize(localization);
        }
    }

    fn preview_key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        let editable = !self.read_only && !self.disabled;
        self.code
            .as_mut()
            .is_some_and(|code| code.preview_key(key, modifiers, editable))
    }

    fn focused_by_tab(&mut self) {
        if let Some(code) = &mut self.code {
            code.focused_by_tab();
        }
    }

    fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        self.buf.publish_link(!self.read_only && !disabled);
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
        self.buf.publish_link(!self.read_only && !self.disabled);
        (before != state(self), self.drag_scroll.is_active())
    }

    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        (!self.read_only).then(|| self.caret_rect(bounds))
    }

    fn text_input_state(&self) -> Option<TextInputState<'_>> {
        (!self.read_only).then(|| self.buf.input_state())
    }

    fn touch_info(&self, bounds: Rect) -> sagui_core::tree::TouchInfo {
        let ends = crate::text_edit::fingers().map(|fingers| (fingers.area_ends)(self, bounds));
        let (x, y) = (self.max_scroll_x(bounds), self.max_scroll_y(bounds));
        sagui_core::tree::TouchInfo::selection(ends)
            .and_scrolls(bounds, x > 0.5, y > 0.5)
            .at(Point::new(self.scroll_x, self.scroll_y), Point::new(x, y))
    }

    fn text_input_kind(&self) -> TextInputKind {
        if self.code.is_some() {
            TextInputKind::Code
        } else {
            TextInputKind::Multiline
        }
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
        let propagation = self.on_event(cx, event, bounds, state);
        // It may have scrolled other rows into sight.
        let font_size = self.font_size;
        self.settle_rows(&|s, f| cx.measure_text_styled(s, font_size, f), bounds);
        self.buf.publish_link(!self.read_only && !self.disabled);
        propagation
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
            if let Some(code) = &self.code
                && !self.disabled
            {
                code.describe(&mut node);
            }
        }
        if let Some(marks) = self.code.as_deref().and_then(|code| code.marks())
            && !self.layout.lines.is_empty()
        {
            let line = self.line_bytes(self.line_of(self.buf.caret));
            if let Some(mut said) = marks.0.describe(line) {
                if let Some(hint) = node.description() {
                    said.push('\n');
                    said.push_str(hint);
                }
                node.set_description(said);
            }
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
            if let Some(code) = &mut self.code {
                code.touched();
            }
            let outcome = self.buf.replace_all(val);
            self.finish(cx, bounds, outcome);
            self.buf.publish_link(true);
        }
    }
}
