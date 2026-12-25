//! [`hex_view`]: offsets, bytes in hex and the same bytes as text.
//!
//! A tall widget inside a `scroll_viewer`: it is as high as all rows and paints
//! only the ones the viewer shows.

use crate::strings::{Strings, strings};
use sagui::core::id::SignalId;
use sagui::core::reactive::{self, FxHashSet, ReactiveProp};
use sagui::core::timer::{Debounced, debounce};
use sagui::localization::Localization;
use sagui::widget_prelude::*;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

/// Selected bytes: from the one the selection started at to the one it ends at,
/// both included, in either order.
///
/// ```
/// let selection = sagui_extras::HexSelection::new(9, 4);
/// assert_eq!(selection.range(), 4..10);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HexSelection {
    /// Where the selection started.
    pub anchor: usize,
    /// The end that the keys and the pointer move.
    pub caret: usize,
}

impl HexSelection {
    /// From `anchor` to `caret`, both included.
    pub fn new(anchor: usize, caret: usize) -> Self {
        Self { anchor, caret }
    }

    /// The selected offsets.
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret).saturating_add(1)
    }
}

/// Which of the two columns of bytes the user works in: it decides what Ctrl+C
/// copies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum HexColumn {
    #[default]
    Hex,
    Text,
}

/// Bytes marked with a tone, such as a header or a checksum.
///
/// ```
/// use sagui::prelude::BadgeTone;
/// let magic = sagui_extras::HexHighlight::new(0..4, BadgeTone::Accent).label("magic");
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct HexHighlight {
    pub range: Range<usize>,
    pub tone: BadgeTone,
    /// Says to screen readers what the colour says.
    pub label: Option<String>,
}

impl HexHighlight {
    pub fn new(range: Range<usize>, tone: BadgeTone) -> Self {
        Self {
            range,
            tone,
            label: None,
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// Bytes as two hex digits each, with a space between.
///
/// ```
/// assert_eq!(sagui_extras::format_hex(&[0, 255]), "00 FF");
/// ```
pub fn format_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 3);
    for (i, byte) in bytes.iter().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        let _ = write!(text, "{byte:02X}");
    }
    text
}

/// Bytes as the text column shows them: printable ASCII, and a dot for the rest.
///
/// ```
/// assert_eq!(sagui_extras::format_text(b"ok\n"), "ok.");
/// ```
pub fn format_text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x20..=0x7e => char::from(b),
            _ => '.',
        })
        .collect()
}

/// A view of `bytes` with offsets, hex and text, for any number of bytes.
///
/// A press or an arrow key selects a byte; dragging, or Shift with a press or a
/// key, selects a range. Home and End go along the row, with Ctrl to the ends of
/// the data; Page Up and Page Down move by a screen. Ctrl+A selects all. Ctrl+C
/// copies in the form of the column in use and Ctrl+Shift+C in the other one.
///
/// Give it a height, as to any scroll view.
///
/// ```
/// use sagui::prelude::*;
/// let view = sagui_extras::hex_view(b"hello".to_vec()).height(240);
/// ```
pub fn hex_view(bytes: impl IntoReactive<Vec<u8>>) -> HexView {
    HexView {
        bytes: bytes.into_reactive(),
        highlights: ReactiveProp::Static(Vec::new()),
        selection: None,
        bytes_per_row: None,
        label: None,
    }
}

/// See [`hex_view`].
pub struct HexView {
    bytes: ReactiveProp<Vec<u8>>,
    highlights: ReactiveProp<Vec<HexHighlight>>,
    selection: Option<RwSignal<Option<HexSelection>>>,
    bytes_per_row: Option<usize>,
    label: Option<ReactiveProp<String>>,
}

impl HexView {
    /// Marks ranges of bytes. Later ones are painted over earlier ones.
    pub fn highlights(mut self, highlights: impl IntoReactive<Vec<HexHighlight>>) -> Self {
        self.highlights = highlights.into_reactive();
        self
    }

    /// Lets the application read and set the selection. Setting it brings the
    /// caret into view.
    pub fn selection(mut self, selection: RwSignal<Option<HexSelection>>) -> Self {
        self.selection = Some(selection);
        self
    }

    /// Default: 16, or 8 or 4 where 16 do not fit.
    pub fn bytes_per_row(mut self, bytes: usize) -> Self {
        self.bytes_per_row = Some(bytes.max(1));
        self
    }

    /// The accessible name. Default: a localized "Hex view".
    pub fn accessible_label(mut self, label: impl IntoReactive<String>) -> Self {
        self.label = Some(label.into_reactive());
        self
    }
}

impl View for HexView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(move |tree| {
            let scroll = scroll_handle();
            let selection = self.selection.unwrap_or_else(|| signal(None));
            // The language, for the words of the menu.
            let words = signal(0usize);
            let shared = Rc::new(RefCell::new(Shared::default()));
            let timer = Rc::new(RefCell::new(None));
            let repeat = autoscroll(&shared, &timer, scroll, selection);
            *timer.borrow_mut() = Some(repeat);
            let content = Content {
                source: self.bytes,
                highlight_source: self.highlights,
                label_source: self.label,
                label: None,
                selection,
                scroll,
                bytes_per_row: self.bytes_per_row,
                shared: shared.clone(),
                timer,
                words,
                strings: strings("en"),
                grid: Grid::default(),
                column: HexColumn::Hex,
                seen: None,
                reveal: false,
            };
            scroll_viewer(Menu {
                content,
                selection,
                shared,
                words,
            })
            .scroll_handle(scroll)
            .build(tree)
        })
    }
}

/// The content with its context menu.
struct Menu {
    content: Content,
    selection: RwSignal<Option<HexSelection>>,
    shared: Rc<RefCell<Shared>>,
    words: RwSignal<usize>,
}

/// The languages of `strings`, to carry one in a signal.
const LANGUAGES: [&str; 7] = ["en", "pt", "es", "de", "fr", "ja", "zh"];

impl View for Menu {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let Menu {
            content,
            selection,
            shared,
            words,
        } = self;
        let text = move |pick: fn(&Strings) -> &'static str| {
            move || pick(strings(LANGUAGES[words.get()])).to_owned()
        };
        let copy = |column: HexColumn| {
            let shared = shared.clone();
            move |cx: &mut Cx<'_>| {
                if let Some(copied) = shared.borrow().copy(selection.get_untracked(), column) {
                    cx.clipboard_set(&copied);
                }
            }
        };
        let all = shared.clone();
        let items = vec![
            MenuItem::action(text(|s| s.copy_hex), copy(HexColumn::Hex)),
            MenuItem::action(text(|s| s.copy_text), copy(HexColumn::Text)),
            MenuItem::action(text(|s| s.select_all), move |_| {
                let len = all.borrow().bytes.len();
                if len > 0 {
                    selection.set(Some(HexSelection::new(0, len - 1)));
                }
            }),
        ];
        context_menu(content, items).build(tree)
    }
}

/// What the widget, its menu and its timer all read.
#[derive(Default)]
struct Shared {
    bytes: Rc<[u8]>,
    /// The drag, if one is under way past the top or bottom edge: how far, and
    /// the column of the row it selects in.
    beyond: Option<Beyond>,
}

#[derive(Clone, Copy)]
struct Beyond {
    /// Rows to move each time, negative upwards.
    rows: isize,
    in_row: usize,
    bytes_per_row: usize,
    row_height: f64,
}

impl Shared {
    fn copy(&self, selection: Option<HexSelection>, column: HexColumn) -> Option<String> {
        let range = selection?.range();
        let bytes = self
            .bytes
            .get(range.start..range.end.min(self.bytes.len()))?;
        Some(match column {
            HexColumn::Text => format_text(bytes),
            _ => format_hex(bytes),
        })
    }
}

/// Moves the selection while a drag rests outside the view.
fn autoscroll(
    shared: &Rc<RefCell<Shared>>,
    timer: &Rc<RefCell<Option<Debounced>>>,
    scroll: ScrollHandle,
    selection: RwSignal<Option<HexSelection>>,
) -> Debounced {
    let shared = shared.clone();
    let again = Rc::downgrade(timer);
    debounce(Duration::from_millis(40), move || {
        let shared = shared.borrow();
        let (Some(beyond), Some(current)) = (shared.beyond, selection.get_untracked()) else {
            return;
        };
        let last = shared.bytes.len().saturating_sub(1);
        let row = (current.caret / beyond.bytes_per_row) as isize + beyond.rows;
        let row = row.clamp(0, (last / beyond.bytes_per_row) as isize) as usize;
        let caret = (row * beyond.bytes_per_row + beyond.in_row).min(last);
        let offset = scroll.offset().y + beyond.rows as f64 * beyond.row_height;
        scroll.set(Point::new(0., offset.max(0.)));
        if caret != current.caret {
            selection.set(Some(HexSelection::new(current.anchor, caret)));
            if let Some(timer) = again.upgrade()
                && let Some(timer) = timer.borrow().as_ref()
            {
                timer.call();
            }
        }
    })
}

/// Where things are, in DIPs from the top left of the content.
#[derive(Clone, Copy)]
struct Grid {
    bytes_per_row: usize,
    /// The advance of one character of the monospace font.
    char_width: f64,
    row: f64,
    text_size: f64,
    /// Digits of an offset.
    digits: usize,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            bytes_per_row: 16,
            char_width: 8.,
            row: 20.,
            text_size: 13.,
            digits: 8,
        }
    }
}

const PAD: f64 = 8.;

impl Grid {
    /// Characters between the start of a row and a byte's hex digits. A wider
    /// gap splits the bytes into eights.
    fn hex_column(&self, in_row: usize) -> usize {
        self.digits + 2 + in_row * 3 + in_row / 8
    }

    fn text_column(&self, in_row: usize) -> usize {
        self.hex_column(self.bytes_per_row - 1) + 4 + in_row
    }

    fn width(&self) -> f64 {
        2. * PAD + self.text_column(self.bytes_per_row) as f64 * self.char_width
    }

    fn x(&self, column: usize) -> f64 {
        PAD + column as f64 * self.char_width
    }

    /// The box of a byte's hex digits or character, in the row at `top`.
    fn cell(&self, origin: Point, row: usize, in_row: usize, column: HexColumn) -> Rect {
        let (at, chars) = match column {
            HexColumn::Text => (self.text_column(in_row), 1.),
            _ => (self.hex_column(in_row), 2.),
        };
        let x = origin.x + self.x(at);
        let y = origin.y + row as f64 * self.row;
        Rect::new(x, y, x + chars * self.char_width, y + self.row)
    }

    /// The byte of a row nearest to `x`, and the column it is in.
    fn across(&self, x: f64, column: Option<HexColumn>) -> (usize, HexColumn) {
        let at = (x - PAD) / self.char_width;
        let column = column.unwrap_or(if at >= self.text_column(0) as f64 - 1. {
            HexColumn::Text
        } else {
            HexColumn::Hex
        });
        let last = self.bytes_per_row - 1;
        let in_row = match column {
            HexColumn::Text => (at - self.text_column(0) as f64).floor().max(0.) as usize,
            _ => (0..last)
                .find(|&i| at < self.hex_column(i + 1) as f64 - 0.5)
                .unwrap_or(last),
        };
        (in_row.min(last), column)
    }
}

/// Fill and ink of a tone, as badges have them.
fn tone_colors(theme: &Theme, tone: BadgeTone) -> (Color, Color) {
    let c = theme.colors;
    match tone {
        BadgeTone::Accent => (c.pill, c.on_pill),
        BadgeTone::Success => (c.success_soft, c.success),
        BadgeTone::Warning => (c.warning_soft, c.warning),
        BadgeTone::Danger => (c.danger_soft, c.danger),
        _ => (c.muted.with_alpha(36), c.text),
    }
}

struct Content {
    source: ReactiveProp<Vec<u8>>,
    highlight_source: ReactiveProp<Vec<HexHighlight>>,
    label_source: Option<ReactiveProp<String>>,
    label: Option<(String, Vec<HexHighlight>)>,
    selection: RwSignal<Option<HexSelection>>,
    scroll: ScrollHandle,
    bytes_per_row: Option<usize>,
    shared: Rc<RefCell<Shared>>,
    timer: Rc<RefCell<Option<Debounced>>>,
    words: RwSignal<usize>,
    strings: &'static Strings,
    grid: Grid,
    column: HexColumn,
    /// The selection of the last update, and whether it moved since.
    seen: Option<HexSelection>,
    reveal: bool,
}

impl Content {
    fn len(&self) -> usize {
        self.shared.borrow().bytes.len()
    }

    fn highlights(&self) -> &[HexHighlight] {
        self.label.as_ref().map_or(&[], |l| &l.1)
    }

    fn rows(&self) -> usize {
        self.len().div_ceil(self.grid.bytes_per_row)
    }

    /// The selection, cut to the data.
    fn selected(&self) -> Option<Range<usize>> {
        let range = self.selection.get().map(HexSelection::range)?;
        let end = range.end.min(self.len());
        (range.start < end).then_some(range.start..end)
    }

    /// The height of the viewport, and the offset in it. The scroll view has no
    /// way to ask for them; what it can scroll by gives the first.
    fn view(&self, content_height: f64) -> (f64, f64) {
        let height = content_height - self.scroll.max_offset().y;
        (self.scroll.offset().y, height.max(self.grid.row))
    }

    /// The rows in sight, for content `height` tall.
    fn visible_rows(&self, height: f64) -> Range<usize> {
        let (offset, view) = self.view(height);
        let first = (offset / self.grid.row).floor().max(0.) as usize;
        let end = ((offset + view) / self.grid.row).ceil() as usize;
        first.min(self.rows())..end.min(self.rows())
    }

    fn content_height(&self) -> f64 {
        self.rows().max(1) as f64 * self.grid.row
    }

    /// Scrolls as little as needed to show the caret.
    fn show(&self, caret: usize) {
        let (offset, view) = self.view(self.content_height());
        let top = (caret / self.grid.bytes_per_row) as f64 * self.grid.row;
        let next = offset.min(top).max(top + self.grid.row - view);
        if next != offset {
            self.scroll.set(Point::new(0., next));
        }
    }

    fn select(&mut self, cx: &mut Cx<'_>, caret: usize, extend: bool) {
        let anchor = self
            .selection
            .get_untracked()
            .filter(|_| extend)
            .map_or(caret, |s| s.anchor.min(self.len().saturating_sub(1)));
        let next = HexSelection::new(anchor, caret);
        if self.selection.get_untracked() != Some(next) {
            self.selection.set(Some(next));
            self.show(caret);
            self.seen = Some(next);
            cx.request_paint();
        }
    }

    /// The byte under `pos`, or the nearest one, and its column.
    fn byte_at(&self, bounds: Rect, pos: Point, column: Option<HexColumn>) -> (usize, HexColumn) {
        let row = ((pos.y - bounds.y0) / self.grid.row).floor().max(0.) as usize;
        let row = row.min(self.rows().saturating_sub(1));
        let (in_row, column) = self.grid.across(pos.x - bounds.x0, column);
        let at = row * self.grid.bytes_per_row + in_row;
        (at.min(self.len().saturating_sub(1)), column)
    }

    fn copy(&self, cx: &mut Cx<'_>, column: HexColumn) -> bool {
        let copied = self
            .shared
            .borrow()
            .copy(self.selection.get_untracked(), column);
        match copied {
            Some(text) => {
                cx.clipboard_set(&text);
                true
            }
            None => false,
        }
    }

    fn drag_to(&mut self, cx: &mut Cx<'_>, bounds: Rect, pos: Point) {
        let (offset, view) = self.view(bounds.height());
        let top = bounds.y0 + offset;
        let beyond = if pos.y < top {
            Some(((pos.y - top) / self.grid.row).floor())
        } else if pos.y > top + view {
            Some(((pos.y - top - view) / self.grid.row).ceil())
        } else {
            None
        };
        // Outside, the timer moves the selection, at a pace of its own.
        let inside = Point::new(pos.x, pos.y.clamp(top, top + view - 0.5));
        let (in_row, _) = self.grid.across(pos.x - bounds.x0, Some(self.column));
        let was = self.shared.borrow().beyond.is_some();
        self.shared.borrow_mut().beyond = beyond.map(|rows| Beyond {
            rows: (rows as isize).clamp(-8, 8),
            in_row,
            bytes_per_row: self.grid.bytes_per_row,
            row_height: self.grid.row,
        });
        if beyond.is_none() {
            let (at, _) = self.byte_at(bounds, inside, Some(self.column));
            self.select(cx, at, true);
        } else if !was && let Some(timer) = self.timer.borrow().as_ref() {
            timer.call();
        }
    }

    fn end_drag(&mut self) {
        self.shared.borrow_mut().beyond = None;
        if let Some(timer) = self.timer.borrow().as_ref() {
            timer.cancel();
        }
    }

    #[cfg(feature = "a11y")]
    fn row_text(&self, row: usize) -> String {
        let shared = self.shared.borrow();
        let start = row * self.grid.bytes_per_row;
        let end = (start + self.grid.bytes_per_row).min(shared.bytes.len());
        let bytes = &shared.bytes[start..end];
        let mut text = format!(
            "{start:0digits$X}: {}, {}",
            format_hex(bytes),
            format_text(bytes),
            digits = self.grid.digits
        );
        for highlight in self.highlights() {
            if highlight.range.start < end
                && highlight.range.end > start
                && let Some(label) = &highlight.label
            {
                text += &format!(", {label}");
            }
        }
        text
    }
}

impl View for Content {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

impl Widget for Content {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Text)
    }

    fn localization_changed(&mut self, localization: &Localization) {
        let tag = &localization.formats().language_tag;
        self.strings = strings(tag);
        let language = tag.split(['-', '_']).next().unwrap_or("");
        self.words
            .set(LANGUAGES.iter().position(|&l| l == language).unwrap_or(0));
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let bytes = self.source.eval();
            let highlights = self.highlight_source.eval();
            let label = self.label_source.as_ref().map(|l| l.eval());
            self.label = Some((label.unwrap_or_default(), highlights));
            {
                let mut shared = self.shared.borrow_mut();
                if *shared.bytes != *bytes {
                    shared.bytes = bytes.into();
                }
            }
            let selection = self.selection.get();
            if selection != self.seen {
                self.seen = selection;
                self.reveal = true;
            }
            true
        })
    }

    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], limits: BoxConstraints) -> Size {
        let size = f64::from(cx.theme().typography.code.size);
        let font = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
        let sample = cx.measure_text_styled("0000000000000000", size, &font);
        let mut grid = Grid {
            bytes_per_row: 16,
            char_width: sample.width / 16.,
            row: (sample.height + 4.).ceil(),
            text_size: size,
            // 8 digits reach 4 GiB.
            digits: if self.len() > u32::MAX as usize {
                12
            } else {
                8
            },
        };
        match self.bytes_per_row {
            Some(bytes) => grid.bytes_per_row = bytes,
            None => {
                while grid.bytes_per_row > 4 && grid.width() > limits.max.width {
                    grid.bytes_per_row /= 2;
                }
            }
        }
        self.grid = grid;
        limits.constrain(Size::new(grid.width(), self.content_height()))
    }

    fn arrange(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], _: Rect) {
        // A selection set from outside is brought into view.
        if std::mem::take(&mut self.reveal)
            && let Some(selection) = self.selection.get_untracked()
            && selection.caret < self.len()
        {
            self.show(selection.caret);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let colors = theme.colors;
        let grid = self.grid;
        let font = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
        let inset = (grid.row - grid.text_size * 1.3).max(0.) * 0.5;
        if self.len() == 0 {
            cx.draw_text(
                self.strings.no_data,
                Point::new(bounds.x0 + PAD, bounds.y0 + inset),
                grid.text_size,
                colors.muted,
            );
            return;
        }
        let shared = self.shared.borrow();
        let selected = self.selected();
        let fill = if state.contains(NodeFlags::FOCUSED) {
            colors.selection
        } else {
            colors.selection_inactive
        };
        for row in self.visible_rows(bounds.height()) {
            let start = row * grid.bytes_per_row;
            let end = (start + grid.bytes_per_row).min(shared.bytes.len());
            let y = bounds.y0 + row as f64 * grid.row;
            // One box per column behind the bytes of `range` that are in this row.
            let mut mark = |range: &Range<usize>, color: Color| {
                let (from, to) = (range.start.max(start), range.end.min(end));
                if from >= to {
                    return;
                }
                for column in [HexColumn::Hex, HexColumn::Text] {
                    let first = grid.cell(bounds.origin(), row, from - start, column);
                    let last = grid.cell(bounds.origin(), row, to - 1 - start, column);
                    cx.fill_rect(first.union(last), color);
                }
            };
            for highlight in self.highlights() {
                mark(&highlight.range, tone_colors(theme, highlight.tone).0);
            }
            if let Some(selected) = &selected {
                mark(selected, fill);
            }
            let text = |cx: &mut PaintCx<'_>, text: String, column: usize, color: Color| {
                let at = Point::new(bounds.x0 + grid.x(column), y + inset);
                cx.draw_text_styled(text, at, grid.text_size, font.clone(), color);
            };
            text(
                cx,
                format!("{start:0digits$X}", digits = grid.digits),
                0,
                colors.muted,
            );
            // Runs of one ink, so that a toned byte has the ink of its tone.
            let ink = |at: usize| {
                if selected.as_ref().is_some_and(|s| s.contains(&at)) {
                    return colors.text;
                }
                self.highlights()
                    .iter()
                    .rfind(|h| h.range.contains(&at))
                    .map_or(colors.text, |h| tone_colors(theme, h.tone).1)
            };
            let mut from = start;
            while from < end {
                let color = ink(from);
                let to = (from + 1..end).find(|&at| ink(at) != color).unwrap_or(end);
                let mut hex = String::new();
                for at in from..to {
                    let in_row = at - start;
                    let _ = write!(hex, "{:02X}", shared.bytes[at]);
                    if at + 1 < to {
                        let gap = grid.hex_column(in_row + 1) - grid.hex_column(in_row) - 2;
                        hex.extend(std::iter::repeat_n(' ', gap));
                    }
                }
                text(cx, hex, grid.hex_column(from - start), color);
                text(
                    cx,
                    format_text(&shared.bytes[from..to]),
                    grid.text_column(from - start),
                    color,
                );
                from = to;
            }
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let caret = self
                .selection
                .get()
                .map_or(0, |s| s.caret.min(self.len() - 1));
            let row = caret / grid.bytes_per_row;
            let cell = grid.cell(
                bounds.origin(),
                row,
                caret % grid.bytes_per_row,
                self.column,
            );
            cx.stroke_rect(cell.inflate(1., 0.), colors.focus_ring, 2.);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) || self.len() == 0 {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
                ..
            } => {
                let (at, column) = self.byte_at(bounds, pos, None);
                self.column = column;
                cx.keep_pointer();
                self.select(cx, at, modifiers.contains(Modifiers::SHIFT));
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                // A press outside the selection moves it; the menu opens after.
                let (at, column) = self.byte_at(bounds, pos, None);
                self.column = column;
                if !self.selected().is_some_and(|s| s.contains(&at)) {
                    self.select(cx, at, false);
                }
                Propagation::Continue
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                self.drag_to(cx, bounds, pos);
                Propagation::Stop
            }
            Event::PointerUp { .. } | Event::PointerCancel | Event::FocusLost => {
                self.end_drag();
                Propagation::Continue
            }
            Event::KeyDown { key, modifiers } => {
                let command = modifiers.intersects(Modifiers::CTRL | Modifiers::META);
                let shift = modifiers.contains(Modifiers::SHIFT);
                if modifiers.contains(Modifiers::ALT) {
                    return Propagation::Continue;
                }
                let last = self.len() - 1;
                let width = self.grid.bytes_per_row;
                let current = self.selection.get_untracked();
                let at = current.map(|s| s.caret.min(last));
                let page = (self.view(bounds.height()).1 / self.grid.row)
                    .floor()
                    .max(1.) as usize
                    * width;
                let from = at.unwrap_or(0);
                let next = match key {
                    Key::Char('c' | 'C') if command => {
                        let other = match self.column {
                            HexColumn::Text => HexColumn::Hex,
                            _ => HexColumn::Text,
                        };
                        let column = if shift { other } else { self.column };
                        return if self.copy(cx, column) {
                            Propagation::Stop
                        } else {
                            Propagation::Continue
                        };
                    }
                    Key::Char('a' | 'A') if command => {
                        self.selection.set(Some(HexSelection::new(0, last)));
                        self.seen = Some(HexSelection::new(0, last));
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                    Key::Escape if current.is_some() => {
                        self.selection.set(None);
                        self.seen = None;
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                    Key::Left => from.saturating_sub(1),
                    Key::Right => (from + 1).min(last),
                    Key::Up => from.checked_sub(width).unwrap_or(from),
                    Key::Down if from + width <= last => from + width,
                    // To the short last row.
                    Key::Down if from / width < last / width => last,
                    Key::Down => from,
                    Key::PageUp if from >= page => from - page,
                    Key::PageUp => from % width,
                    Key::PageDown => (from + page).min(last),
                    Key::Home if command => 0,
                    Key::End if command => last,
                    Key::Home => from - from % width,
                    Key::End => (from - from % width + width - 1).min(last),
                    _ => return Propagation::Continue,
                };
                // The first key starts at the first byte.
                let next = if at.is_none() && !command { 0 } else { next };
                self.select(cx, next, shift);
                self.show(next);
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui::core::accesskit::Node> {
        use sagui::core::accesskit::{Node, Role};
        let mut node = Node::new(Role::ListBox);
        let label = self.label.as_ref().map_or("", |l| l.0.as_str());
        node.set_label(if label.is_empty() {
            self.strings.hex_view
        } else {
            label
        });
        match self.selected() {
            Some(range) => node.set_value(format!(
                "{}: {}, {} {:X}",
                self.strings.selected,
                range.len(),
                self.strings.offset,
                range.start
            )),
            None if self.len() == 0 => node.set_value(self.strings.no_data),
            None => {}
        }
        node.set_size_of_set(self.rows());
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui::core::tree::SemanticChild> {
        use sagui::core::accesskit::{Node, Role};
        let selected = self.selected();
        self.visible_rows(bounds.height())
            .map(|row| {
                let mut node = Node::new(Role::ListBoxOption);
                node.set_label(self.row_text(row));
                node.set_position_in_set(row + 1);
                let start = row * self.grid.bytes_per_row;
                node.set_selected(
                    selected.as_ref().is_some_and(|s| {
                        s.start < start + self.grid.bytes_per_row && s.end > start
                    }),
                );
                let top = bounds.y0 + row as f64 * self.grid.row;
                let rect = Rect::new(bounds.x0, top, bounds.x1, top + self.grid.row);
                sagui::core::tree::SemanticChild::new(format!("row:{row}"), rect, node)
            })
            .collect()
    }
}
