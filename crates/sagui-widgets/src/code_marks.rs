//! Ranges of the text of a [`code_box`](crate::code_box) that the application marks: an
//! underline or a background, a sign beside the line number and a tooltip.
//!
//! Only [`CodeBox::marks`](crate::CodeBox::marks) makes the layer, so a box without
//! marks does not link it.

use crate::text_edit::Damage;
use crate::text_lines::{LineInfo, Lines, Row};
use sagui_core::color::Color;
use sagui_core::event::Event;
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
#[cfg(feature = "a11y")]
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{ReactiveProp, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, Theme};
use sagui_core::timer::{Debounced, debounce};
use sagui_core::tree::{
    Anchor, Cx, NodeFlags, PopupFocus, PopupHandle, Side, TreeLayoutCx, UiTree, View, Widget,
};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

/// What a [`CodeMark`] says about its text. It gives the colour and the sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MarkTone {
    /// The theme's colour for errors. Its sign is a dot.
    Error,
    /// The theme's colour for warnings. Its sign is a square.
    Warning,
    /// The accent of the theme. Its sign is a ring.
    Information,
    /// The accent of the theme, behind the text. Its sign is a bar.
    Highlight,
}

/// A marked range of the text of a [`code_box`](crate::code_box), for
/// [`CodeBox::marks`](crate::CodeBox::marks).
///
/// ```
/// use sagui_widgets::{CodeMark, MarkTone};
///
/// let marks = vec![
///     CodeMark::new(4..9, MarkTone::Error).tooltip("Unknown word"),
///     CodeMark::new(12..20, MarkTone::Highlight),
/// ];
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CodeMark {
    /// Bytes of the whole text, line breaks included.
    pub range: Range<usize>,
    pub tone: MarkTone,
    /// Shown while the pointer rests on the text or on the sign of its line, and read
    /// by screen readers while the caret is on the line.
    pub tooltip: Option<String>,
    /// A background instead of an underline.
    pub background: bool,
}

impl CodeMark {
    /// A mark over the bytes in `range`: underlined, or with a background for
    /// [`MarkTone::Highlight`].
    pub fn new(range: Range<usize>, tone: MarkTone) -> Self {
        Self {
            range,
            tone,
            tooltip: None,
            background: tone == MarkTone::Highlight,
        }
    }

    /// What the mark says.
    #[inline(never)]
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Draws a background behind the text.
    #[inline(never)]
    pub fn background(mut self) -> Self {
        self.background = true;
        self
    }

    /// Draws a line under the text.
    #[inline(never)]
    pub fn underline(mut self) -> Self {
        self.background = false;
        self
    }
}

/// Where the pointer is, in bytes of the text.
enum MarkAt {
    /// On the sign or the number of the line with these bytes.
    Line(Range<usize>),
    /// On the char that starts here.
    Byte(usize),
}

/// Where the text of the box is on the screen.
pub(crate) struct MarkText<'a> {
    pub layout: &'a Lines,
    /// The bytes of the text.
    pub len: usize,
    pub bounds: Rect,
    /// The right edge of the line numbers.
    pub gutter: f64,
    /// Where column 0 of the first row is.
    pub origin: Point,
    pub line_height: f64,
    pub dragging: bool,
}

impl MarkText<'_> {
    /// What the pointer at `pos` is on.
    fn at(&self, pos: Point) -> Option<(MarkAt, Rect)> {
        if !self.bounds.contains(pos) {
            return None;
        }
        let r = ((pos.y - self.origin.y) / self.line_height).floor();
        if r < 0.0 || r >= self.layout.rows.len() as f64 {
            return None;
        }
        let row = self.layout.rows[r as usize];
        let line = &self.layout.lines[row.line];
        let y = self.origin.y + r * self.line_height;
        let anchor = Rect::new(pos.x, y, pos.x + 1.0, y + self.line_height);
        let bytes = self.layout.bytes_of(row.line, self.len);
        if pos.x < self.gutter {
            return Some((MarkAt::Line(bytes), anchor));
        }
        let x = pos.x - self.origin.x + line.xs[row.start];
        // A little past the end, for a mark there.
        if x < line.xs[row.start] || x > line.xs[row.end] + self.line_height * 0.5 {
            return None;
        }
        let column = (row.start..row.end)
            .find(|&i| x < line.xs[i + 1])
            .unwrap_or(row.end);
        let before: usize = line.chars[..column].iter().map(|c| c.len_utf8()).sum();
        Some((MarkAt::Byte(bytes.start + before), anchor))
    }
}

/// One visual row as it is being painted.
pub(crate) struct MarkRow<'a> {
    pub line: &'a LineInfo,
    pub row: Row,
    /// The bytes of the whole line, without its line break.
    pub bytes: Range<usize>,
    pub last_of_line: bool,
    /// Where column 0 of the line is.
    pub origin: Point,
    pub height: f64,
}

/// What the text area asks of the marks.
pub(crate) trait MarkLayer {
    /// Called once, while the box is being built.
    fn mount(&mut self);
    /// Reads the marks of the application; whether anything changed.
    fn update(&mut self) -> bool;
    /// The application wrote the text: the marks are about the new one.
    fn replaced(&mut self);
    /// Brings the marks in line with `text`, which the user's edits changed by `damage`.
    fn follow(&mut self, damage: Option<Damage>, text: &str);
    /// The backgrounds of a row, or its underlines.
    fn paint_row(&self, cx: &mut PaintCx<'_>, row: &MarkRow<'_>, backgrounds: bool);
    /// The sign of the line with the bytes `line`, around `center`.
    fn paint_sign(&self, cx: &mut PaintCx<'_>, line: Range<usize>, center: Point, size: f64);
    /// Follows the pointer for the tooltips; `true` if the event was only for them.
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, text: &MarkText<'_>) -> bool;
    fn has_pending(&self) -> bool;
    #[cfg(feature = "a11y")]
    fn localize(&mut self, localization: &Localization);
    /// What a screen reader is told about the line with the bytes `line`.
    #[cfg(feature = "a11y")]
    fn describe(&self, line: Range<usize>) -> Option<String>;
}

/// Behind a thin pointer, for the reason given at [`CodeSlot`](crate::text_area::CodeSlot).
pub(crate) struct MarkSlot(pub Box<dyn MarkLayer>);

/// A mark in the text as it is now.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placed {
    start: usize,
    end: usize,
    /// In the list of the application.
    index: usize,
}

struct Tip {
    wait: Debounced,
    due: Rc<Cell<bool>>,
    waker: RwSignal<u64>,
}

struct Marks {
    source: ReactiveProp<Vec<CodeMark>>,
    supplied: Vec<CodeMark>,
    /// Where `"\r\n"` was made into `"\n"` in a text that is only shown.
    returns: Option<Rc<RefCell<Vec<usize>>>>,
    /// Sorted by `start`.
    placed: Vec<Placed>,
    /// `reach[i]` is the largest end of `placed[..=i]`.
    reach: Vec<usize>,
    /// Place the supplied marks again, rather than move the placed ones.
    fresh: bool,
    #[cfg(feature = "a11y")]
    words: [String; 4],
    tip: Option<Tip>,
    /// The row and the text of the tooltip that is open or waited for.
    at: Option<(i64, String)>,
    anchor: Rect,
    open: Option<PopupHandle>,
    /// The open tooltip is about marks that have gone.
    outdated: bool,
}

/// The layer behind [`CodeBox::marks`](crate::CodeBox::marks).
pub(crate) fn layer(
    source: ReactiveProp<Vec<CodeMark>>,
    returns: Option<Rc<RefCell<Vec<usize>>>>,
) -> Box<MarkSlot> {
    Box::new(MarkSlot(Box::new(Marks {
        source,
        supplied: Vec::new(),
        returns,
        placed: Vec::new(),
        reach: Vec::new(),
        fresh: true,
        #[cfg(feature = "a11y")]
        words: ["Error", "Warning", "Information", "Highlight"].map(String::from),
        tip: None,
        at: None,
        anchor: Rect::ZERO,
        open: None,
        outdated: false,
    })))
}

/// `at` moved to a char boundary of `text`, down or up.
fn boundary(text: &str, at: usize, up: bool) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at = if up { at + 1 } else { at - 1 };
    }
    at
}

/// The range after `damage`, or `None` if all of its text was taken out. Text put in
/// right before or right after it does not become part of it.
fn moved(start: usize, end: usize, damage: Damage) -> Option<(usize, usize)> {
    let shift = |at: usize| at - damage.old_end + damage.new_end;
    let new_start = if start >= damage.old_end {
        shift(start)
    } else {
        start.min(damage.start)
    };
    let new_end = if end <= damage.start {
        end
    } else if end >= damage.old_end {
        shift(end)
    } else {
        damage.new_end
    };
    let new_end = new_end.max(new_start);
    (start == end || new_start < new_end).then_some((new_start, new_end))
}

/// The char of `line` at the byte `at` of the text.
fn column(line: &LineInfo, bytes: &Range<usize>, at: usize) -> usize {
    let target = at.clamp(bytes.start, bytes.end) - bytes.start;
    if bytes.len() == line.len() {
        return target;
    }
    let mut byte = 0;
    for (column, c) in line.chars.iter().enumerate() {
        if byte >= target {
            return column;
        }
        byte += c.len_utf8();
    }
    line.len()
}

fn color(tone: MarkTone, theme: &Theme) -> Color {
    match tone {
        MarkTone::Error => theme.colors.danger,
        MarkTone::Warning => theme.colors.warning,
        MarkTone::Information | MarkTone::Highlight => theme.colors.accent,
    }
}

/// From the least to the most severe, which is drawn last.
const TONES: [MarkTone; 4] = [
    MarkTone::Highlight,
    MarkTone::Information,
    MarkTone::Warning,
    MarkTone::Error,
];

impl Marks {
    fn place(&mut self, text: &str) {
        let returns = self.returns.as_ref().map(|r| r.borrow());
        let at = |byte: usize| match &returns {
            Some(removed) => byte - removed.partition_point(|&r| r < byte),
            None => byte,
        };
        self.placed.clear();
        self.placed
            .extend(self.supplied.iter().enumerate().map(|(index, mark)| {
                let start = boundary(text, at(mark.range.start), false);
                let end = if mark.range.end > mark.range.start {
                    boundary(text, at(mark.range.end), true).max(start)
                } else {
                    start
                };
                Placed { start, end, index }
            }));
    }

    fn index(&mut self) {
        sagui_core::sort_slice_by(&mut self.placed, &mut |a, b| a.start.cmp(&b.start));
        self.reach.clear();
        let mut reach = 0;
        self.reach.extend(self.placed.iter().map(|p| {
            reach = reach.max(p.end);
            reach
        }));
    }

    /// The marks with something on the line with the bytes `line`. Its line break, at
    /// `line.end`, counts as part of it.
    fn on_line<'a>(&'a self, line: &Range<usize>) -> impl Iterator<Item = &'a Placed> + use<'a> {
        let (from, to) = (line.start, line.end);
        let last = self.placed.partition_point(|p| p.start <= to);
        let first = self.reach[..last].partition_point(|&end| end < from);
        self.placed[first..last]
            .iter()
            .filter(move |p| p.end > from || p.start == p.end && p.start >= from)
    }

    fn mark(&self, placed: &Placed) -> Option<&CodeMark> {
        self.supplied.get(placed.index)
    }

    fn found(&self, at: &MarkAt) -> String {
        let mut texts: Vec<&str> = Vec::new();
        let mut add = |p: &Placed| {
            if let Some(text) = self.mark(p).and_then(|m| m.tooltip.as_deref()) {
                texts.push(text);
            }
        };
        match at {
            MarkAt::Line(line) => self.on_line(line).for_each(&mut add),
            MarkAt::Byte(byte) => {
                let last = self.placed.partition_point(|p| p.start <= *byte);
                let first = self.reach[..last].partition_point(|&end| end < *byte);
                self.placed[first..last]
                    .iter()
                    .filter(|p| *byte < p.end || p.start == *byte)
                    .for_each(&mut add);
            }
        }
        texts.join("\n")
    }

    fn hide(&mut self, cx: &mut Cx<'_>) {
        self.at = None;
        self.outdated = false;
        if let Some(tip) = &self.tip {
            tip.due.set(false);
            tip.wait.cancel();
        }
        if let Some(popup) = self.open.take() {
            cx.close_popup_of(popup);
        }
    }

    /// The pointer is over `at`, or over nothing that can have a tooltip.
    fn hover(&mut self, cx: &mut Cx<'_>, at: Option<(MarkAt, Rect)>) {
        let found = at.and_then(|(at, anchor)| {
            let text = self.found(&at);
            // The row, and whether it is the sign that is pointed at.
            let key = (anchor.y0.round() as i64) * 2 + i64::from(matches!(at, MarkAt::Line(_)));
            (!text.is_empty()).then_some(((key, text), anchor))
        });
        match found {
            Some((at, anchor)) => {
                if self.at.as_ref() != Some(&at) {
                    self.hide(cx);
                    self.at = Some(at);
                    self.anchor = anchor;
                    if let Some(tip) = &self.tip {
                        tip.wait.call();
                    }
                }
            }
            None => self.hide(cx),
        }
    }

    /// The wait is over, or what is open is out of date.
    fn pending(&mut self, cx: &mut Cx<'_>) {
        if self.outdated {
            self.hide(cx);
        }
        let due = self.tip.as_ref().is_some_and(|tip| tip.due.take());
        if let Some((_, text)) = self.at.as_ref().filter(|_| due) {
            let popup = cx
                .popup(CardView(text.clone()))
                .anchor(Anchor::Rect(self.anchor))
                .side(Side::Bottom)
                .focus(PopupFocus::None)
                .open();
            self.open = Some(popup);
        }
    }
}

impl MarkLayer for Marks {
    fn mount(&mut self) {
        let due = Rc::new(Cell::new(false));
        let ready = due.clone();
        let waker = signal(0);
        let wait = debounce(Duration::from_millis(500), move || {
            ready.set(true);
            waker.update(|n| *n += 1);
        });
        self.tip = Some(Tip { wait, due, waker });
    }

    fn update(&mut self) -> bool {
        if let Some(tip) = &self.tip {
            let _ = tip.waker.get();
        }
        let changed = self.source.update(&mut self.supplied);
        if changed {
            self.fresh = true;
        }
        changed
    }

    fn replaced(&mut self) {
        self.fresh = true;
    }

    fn follow(&mut self, damage: Option<Damage>, text: &str) {
        if std::mem::take(&mut self.fresh) {
            self.place(text);
        } else if let Some(damage) = damage {
            self.placed.retain_mut(|p| {
                let Some((start, end)) = moved(p.start, p.end, damage) else {
                    return false;
                };
                p.start = boundary(text, start, false);
                p.end = boundary(text, end, true);
                true
            });
        } else {
            return;
        }
        self.index();
        self.outdated = self.open.is_some() || self.at.is_some();
    }

    fn paint_row(&self, cx: &mut PaintCx<'_>, row: &MarkRow<'_>, backgrounds: bool) {
        let theme = *cx.theme();
        let line = row.line;
        let (from, to) = (row.row.start, row.row.end);
        for tone in TONES {
            for placed in self.on_line(&row.bytes) {
                let Some(mark) = self.mark(placed) else {
                    continue;
                };
                if mark.tone != tone || mark.background != backgrounds {
                    continue;
                }
                let start = column(line, &row.bytes, placed.start);
                let end = column(line, &row.bytes, placed.end);
                let empty = placed.start == placed.end;
                let newline = row.last_of_line && placed.end > row.bytes.end;
                let (a, b) = (start.clamp(from, to), end.clamp(from, to));
                let here = if empty {
                    start >= from && (start < to || row.last_of_line)
                } else {
                    a < b || newline
                };
                if !here {
                    continue;
                }
                let x0 = row.origin.x + line.xs[a];
                let mut x1 = row.origin.x + line.xs[b.max(a)];
                if empty || newline {
                    x1 += row.height * 0.35;
                }
                let color = color(tone, &theme);
                let bottom = row.origin.y + row.height;
                if backgrounds {
                    let alpha = if theme.dark { 80 } else { 48 };
                    let rect = Rect::new(x0, row.origin.y, x1, bottom);
                    cx.fill_rect(rect, color.with_alpha(alpha));
                } else {
                    cx.fill_rect(Rect::new(x0, bottom - 2.0, x1, bottom), color);
                }
            }
        }
    }

    fn paint_sign(&self, cx: &mut PaintCx<'_>, line: Range<usize>, center: Point, size: f64) {
        // The most severe one of the line.
        let rank = |tone| TONES.iter().position(|&t| t == tone);
        let Some(tone) = self
            .on_line(&line)
            .filter_map(|p| Some(self.mark(p)?.tone))
            .max_by_key(|&tone| rank(tone))
        else {
            return;
        };
        let color = color(tone, cx.theme());
        let half = size * 0.5;
        let square = Rect::new(
            center.x - half,
            center.y - half,
            center.x + half,
            center.y + half,
        );
        match tone {
            MarkTone::Error => {
                cx.fill_rounded_rect(RoundedRect::from_rect(square, half), color);
            }
            MarkTone::Warning => cx.fill_rect(square, color),
            MarkTone::Information => {
                let ring = square.inset(-0.75);
                cx.stroke_rounded_rect(RoundedRect::from_rect(ring, half), color, 1.5);
            }
            MarkTone::Highlight => {
                cx.fill_rect(square.inset((-size * 0.3, 1.0)), color);
            }
        }
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, text: &MarkText<'_>) -> bool {
        match event {
            Event::PendingChange => {
                self.pending(cx);
                return true;
            }
            Event::PointerMove { pos, .. } if !text.dragging => self.hover(cx, text.at(*pos)),
            Event::PointerLeave
            | Event::PointerDown { .. }
            | Event::PointerWheel { .. }
            | Event::PointerPan { .. }
            | Event::KeyDown { .. }
            | Event::TextInput(_)
            | Event::FocusLost => self.hide(cx),
            _ => {}
        }
        false
    }

    fn has_pending(&self) -> bool {
        self.outdated || self.tip.as_ref().is_some_and(|tip| tip.due.get())
    }

    #[cfg(feature = "a11y")]
    fn localize(&mut self, localization: &Localization) {
        let messages = [
            Message::MarkError,
            Message::MarkWarning,
            Message::MarkInformation,
            Message::MarkHighlight,
        ];
        for (word, message) in self.words.iter_mut().zip(messages) {
            localization.message(message).clone_into(word);
        }
    }

    #[cfg(feature = "a11y")]
    fn describe(&self, line: Range<usize>) -> Option<String> {
        let lines: Vec<String> = self
            .on_line(&line)
            .filter_map(|p| self.mark(p))
            .map(|mark| {
                let word = &self.words[mark.tone as usize];
                match &mark.tooltip {
                    Some(text) => format!("{word}: {text}"),
                    None => word.clone(),
                }
            })
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

struct CardView(String);

impl View for CardView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            Card {
                text: self.0,
                lines: Vec::new(),
            },
            Default::default(),
        )
    }
}

/// The floating card with the text of the marks under the pointer. It looks like a
/// tooltip of the tree and takes no input.
struct Card {
    text: String,
    lines: Vec<String>,
}

impl Widget for Card {
    fn blocks_outside_press(&self) -> bool {
        false
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        let theme = cx.theme();
        let pad = f64::from(theme.floating.padding);
        let caption = theme.typography.caption;
        let size = f64::from(caption.size);
        let limit = (size * 26.0).min((c.max.width - pad * 4.0).max(0.0));
        let font = FontSpec::new(FontFamily::default(), caption.weight);
        let width = |line: &str| cx.measure_text_styled(line, size, &font).width;
        self.lines.clear();
        for part in self.text.lines() {
            let ranges = sagui_core::line_break::wrap(part, true, &|s| width(s) <= limit);
            self.lines
                .extend(ranges.into_iter().map(|r| part[r].to_string()));
        }
        let widest = self.lines.iter().map(|l| width(l)).fold(0.0, f64::max);
        c.constrain(Size::new(
            widest.ceil() + pad * 4.0,
            f64::from(caption.line_height) * self.lines.len() as f64 + pad * 2.0,
        ))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        cx.draw_floating(bounds);
        let theme = *cx.theme();
        let pad = f64::from(theme.floating.padding);
        let caption = theme.typography.caption;
        let size = f64::from(caption.size);
        let line = f64::from(caption.line_height);
        for (i, text) in self.lines.iter().enumerate() {
            let middle = bounds.y0 + pad + line * (i as f64 + 0.5);
            cx.draw_text_styled(
                text.clone(),
                Point::new(bounds.x0 + pad * 2.0, middle - size * 0.665),
                size,
                FontSpec::new(FontFamily::default(), caption.weight),
                theme.colors.text,
            );
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Tooltip);
        node.set_label(self.text.clone());
        Some(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn damage(start: usize, old_end: usize, new_end: usize) -> Damage {
        Damage {
            start,
            old_end,
            new_end,
        }
    }

    #[test]
    fn a_mark_moves_with_its_text_and_goes_with_it() {
        // Typed before, right before, inside, right after and after the mark 4..8.
        assert_eq!(moved(4, 8, damage(0, 0, 2)), Some((6, 10)));
        assert_eq!(moved(4, 8, damage(4, 4, 6)), Some((6, 10)));
        assert_eq!(moved(4, 8, damage(5, 5, 6)), Some((4, 9)));
        assert_eq!(moved(4, 8, damage(8, 8, 9)), Some((4, 8)));
        assert_eq!(moved(4, 8, damage(9, 9, 10)), Some((4, 8)));
        // Taken out: all of it, more than it, and its start.
        assert_eq!(moved(4, 8, damage(4, 8, 4)), None);
        assert_eq!(moved(4, 8, damage(2, 10, 2)), None);
        assert_eq!(moved(4, 8, damage(2, 6, 2)), Some((2, 4)));
        // An empty mark stays one.
        assert_eq!(moved(4, 4, damage(2, 6, 2)), Some((2, 2)));
    }
}
