//! The [`Column`] value: what one column shows, how wide it is and what can be
//! done with it.
use super::edit::{CellEditor, Editing, EditorFactory};
use crate::date::SimpleDate;
use crate::engine::{Comparer, Row, Slots, SortColumns, SortValue};
use crate::label::{IntoTextSource, TextSource};
use crate::rich_text::{Cutter, TextTrimming};
use crate::{BadgeTone, MenuItem};
use sagui_core::localization::{DateOrder, Localization};
use sagui_core::style::FontSpec;
use sagui_core::{
    geometry::{BoxConstraints, Size},
    id::NodeId,
    style::Alignment,
    tree::{AnyView, Side, Squeeze, TreeLayoutCx, View, ViewExt},
};
use std::{cmp::Ordering, rc::Rc};

pub(crate) type Text<T> = Rc<dyn Fn(&T) -> String>;
pub(crate) type CellView<T> = Rc<dyn Fn(Row<T>) -> AnyView>;
/// Gets the items and the slots of the rows it is about.
pub(crate) type Footer<T> = Rc<dyn Fn(Slots<'_, T>, &[u32]) -> String>;
pub(crate) type Menu<T> = Rc<dyn Fn(&T) -> Vec<MenuItem>>;
pub(crate) type RowHeight<T> = Rc<dyn Fn(&T) -> f64>;
pub(crate) type Tone<T> = Rc<dyn Fn(&T) -> Option<BadgeTone>>;
pub(crate) type Format = Rc<dyn Fn(f64) -> String>;
pub(crate) type Number<T> = Rc<dyn Fn(&T) -> f64>;
pub(crate) type Date<T> = Rc<dyn Fn(&T) -> Option<SimpleDate>>;
/// Text that follows the language.
pub(crate) type MarkedText<T> = Rc<dyn Fn(&T, Marks) -> String>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Width {
    Flex(f64),
    Fixed(f64),
    /// Measured from the header and the first rows shown.
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Data,
    /// The selection check boxes.
    Check,
    /// The chevrons that open detail rows.
    Expander,
}

/// Everything about a column that does not depend on the item type.
pub(crate) struct Spec {
    pub id: Option<String>,
    pub title: TextSource,
    pub kind: Kind,
    pub width: Width,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub align: Alignment,
    pub pin: Option<Side>,
    pub hidden: bool,
    /// `None`: sortable if there is something to sort by.
    pub sortable: Option<bool>,
    pub movable: bool,
    pub resizable: bool,
    pub wrap: bool,
    /// Tabular digits and letter spacing of the cells and totals.
    pub font: FontSpec,
    /// Set by [`Column::trimming`].
    pub cut: Option<(TextTrimming, Cutter)>,
    /// Set for a view column, so that the rows of its view keep to the cell.
    pub squeeze: Option<Squeeze>,
    /// Set by [`Column::hide_below`].
    pub hide_below: Option<f64>,
    /// Has text, so that the column can name a row.
    pub names: bool,
    pub footer: bool,
    /// Set with the editor, so that tables without one do not link editing.
    pub editing: Option<fn() -> Box<dyn super::Plugin>>,
    /// Set by [`Column::hide_below`], in the same way.
    pub hiding: Option<fn() -> Box<dyn super::Plugin>>,
}

impl Spec {
    #[inline(never)]
    fn new(title: TextSource, align: Alignment) -> Box<Self> {
        Box::new(Self {
            id: None,
            title,
            kind: Kind::Data,
            width: Width::Flex(1.),
            min: None,
            max: None,
            align,
            pin: None,
            hidden: false,
            sortable: None,
            movable: true,
            resizable: true,
            wrap: false,
            font: FontSpec::default(),
            cut: None,
            squeeze: None,
            hide_below: None,
            names: true,
            footer: false,
            editing: None,
            hiding: None,
        })
    }

    /// The column of selection boxes, or of the chevrons.
    fn boxes(kind: Kind, id: &str) -> Box<Self> {
        let mut spec = Self::new(TextSource::Static(String::new()), Alignment::Center);
        spec.kind = kind;
        spec.id = Some(id.into());
        spec.pin = Some(Side::Left);
        spec.sortable = Some(false);
        spec.names = false;
        spec
    }

    pub(super) fn expander() -> Box<Self> {
        Self::boxes(Kind::Expander, "expander")
    }
}

pub(crate) enum Value<T: 'static> {
    Text(Text<T>),
    Number(Number<T>, Option<Format>),
    View(CellView<T>, Option<Text<T>>),
    /// The date, for sorting, and its text. The text is a closure so that date
    /// formatting is linked only into applications with a date column.
    Date(Date<T>, MarkedText<T>),
    None,
}

/// The parts of a column that read items.
pub(crate) struct Data<T: 'static> {
    pub value: Value<T>,
    pub compare: Option<Comparer<T>>,
    pub footer: Option<Footer<T>>,
    pub editor: Option<EditorFactory<T>>,
}

impl<T> Data<T> {
    fn new(value: Value<T>) -> Self {
        Self {
            value,
            compare: None,
            footer: None,
            editor: None,
        }
    }

    /// The cell as text: what is drawn, read out, searched for and copied.
    pub fn text(&self, item: &T, marks: Marks) -> String {
        match &self.value {
            Value::Text(text) => text(item),
            Value::Number(value, Some(format)) => format(value(item)),
            Value::Number(value, None) => plain_number(value(item), marks),
            Value::View(_, Some(text)) => text(item),
            Value::Date(_, text) => text(item, marks),
            Value::View(_, None) | Value::None => String::new(),
        }
    }

    /// Whether there is text, for a search.
    pub fn has_text(&self) -> bool {
        !matches!(self.value, Value::View(_, None) | Value::None)
    }

    /// Whether there is something to sort by, and then whether that is a
    /// comparison.
    pub fn sorts(&self) -> Option<bool> {
        if self.compare.is_some() {
            return Some(true);
        }
        (!matches!(self.value, Value::View(..) | Value::None)).then_some(false)
    }

    /// What sorting without a comparator uses.
    fn sort_value(&self, item: &T) -> SortValue {
        match &self.value {
            Value::Text(text) => SortValue::from_cell(&text(item)),
            Value::Number(value, _) => SortValue::Number(value(item)),
            Value::Date(date, _) => match date(item) {
                Some(d) => SortValue::Number(f64::from(
                    d.year * 10_000 + i32::from(d.month) * 100 + i32::from(d.day),
                )),
                // An empty cell goes after every date, like text after numbers.
                None => SortValue::Text(Default::default()),
            },
            Value::View(..) | Value::None => SortValue::Text(Default::default()),
        }
    }
}

/// What was said about a table that reads its items. The model, the sort and the
/// search share it.
pub(crate) struct Readers<T: 'static> {
    pub columns: Vec<Data<T>>,
    pub label: Option<Text<T>>,
    pub height: Option<RowHeight<T>>,
    /// Puts the chevrons in front, as column 0.
    pub detail: Option<CellView<T>>,
    pub row_menu: Option<Menu<T>>,
    pub tone: Option<Tone<T>>,
}

impl<T> Readers<T> {
    /// By number, like the specs. `None` for the chevrons too.
    pub fn column(&self, column: usize) -> Option<&Data<T>> {
        let first = usize::from(self.detail.is_some());
        self.columns.get(column.checked_sub(first)?)
    }
}

impl<T> SortColumns<T> for Readers<T> {
    fn value(&self, column: usize, item: &T) -> SortValue {
        match self.column(column) {
            Some(column) => column.sort_value(item),
            None => SortValue::Text(Default::default()),
        }
    }

    fn comparer(&self, column: usize) -> Option<&Comparer<T>> {
        self.column(column)?.compare.as_ref()
    }
}

/// How the language writes numbers and dates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Marks {
    pub decimal: char,
    pub group: char,
    pub date_order: DateOrder,
    pub date_separator: char,
}

impl Marks {
    pub fn of(localization: &Localization) -> Self {
        let formats = localization.formats();
        Self {
            decimal: formats.decimal_separator,
            group: formats.group_separator(),
            date_order: formats.date_order,
            date_separator: formats.date_separator,
        }
    }
}

/// Whole numbers without decimals and others with up to two, thousands grouped.
pub(crate) fn plain_number(value: f64, marks: Marks) -> String {
    if !value.is_finite() {
        return format!("{value}");
    }
    // Adding zero turns -0 into 0.
    let text = if value.fract() == 0.0 {
        format!("{}", value + 0.0)
    } else {
        format!("{value:.2}")
    };
    let (sign, digits) = text.split_at(usize::from(text.starts_with('-')));
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    let mut out = String::from(sign);
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(marks.group);
        }
        out.push(digit);
    }
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        out.push(marks.decimal);
        out.push_str(part);
    }
    out
}

/// One column of a [`table`](crate::table()).
///
/// Make one with [`text`](Self::text), [`number`](Self::number),
/// [`computed`](Self::computed), [`view`](Self::view) or
/// [`check`](Self::check), change it with the methods, and pass the list to
/// `.columns([..])`.
///
/// A column is identified by its [`id`](Self::id), which defaults to the title
/// it has when the table is built. Saved widths, order and sort refer to that
/// id, so set one when titles are translated.
///
/// Width: by default a column takes an equal share of the free space, at least
/// two and a half rows wide. When the columns do not fit, the table scrolls
/// horizontally.
pub struct Column<T: 'static> {
    pub(crate) spec: Box<Spec>,
    pub(crate) data: Data<T>,
}

impl<T: 'static> std::fmt::Debug for Column<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Column")
            .field("id", &self.spec.id)
            .field("title", &self.spec.title)
            .finish_non_exhaustive()
    }
}

impl<T: 'static> Column<T> {
    fn new(title: impl IntoTextSource, value: Value<T>, align: Alignment) -> Self {
        Self {
            spec: Spec::new(title.into_text_source(), align),
            data: Data::new(value),
        }
    }

    /// Text borrowed from the item. Sorts numbers by value and other text
    /// ignoring case.
    pub fn text(title: impl IntoTextSource, value: impl Fn(&T) -> &str + 'static) -> Self {
        Self::computed(title, move |item| value(item).to_owned())
    }

    /// Text made from the item, for example with `format!`. Otherwise like
    /// [`text`](Self::text).
    pub fn computed(title: impl IntoTextSource, value: impl Fn(&T) -> String + 'static) -> Self {
        Self::new(title, Value::Text(Rc::new(value)), Alignment::Start)
    }

    /// A number: aligned to the end and sorted by value. Without
    /// [`format`](Self::format), whole numbers are shown as they are and others
    /// with up to two decimals, using the decimal and thousands separators of the
    /// language.
    pub fn number<N: Into<f64>>(
        title: impl IntoTextSource,
        value: impl Fn(&T) -> N + 'static,
    ) -> Self {
        Self::new(
            title,
            Value::Number(Rc::new(move |item| value(item).into()), None),
            Alignment::End,
        )
        .tabular_digits()
    }

    /// A date, from a [`SimpleDate`] or an `Option<SimpleDate>`, written in
    /// the short form of the language and sorted by the calendar. A missing
    /// date is an empty cell, sorted after the others. For an editor, give
    /// [`editor`](Self::editor) a [`date_picker`](crate::date_picker).
    pub fn date<D: Into<Option<SimpleDate>>>(
        title: impl IntoTextSource,
        value: impl Fn(&T) -> D + 'static,
    ) -> Self {
        let date: Date<T> = Rc::new(move |item| value(item).into());
        let read = date.clone();
        let text: MarkedText<T> = Rc::new(move |item, marks| {
            let Some(d) = read(item) else {
                return String::new();
            };
            let (y, m, d, s) = (d.year, d.month, d.day, marks.date_separator);
            match marks.date_order {
                DateOrder::MonthDayYear => format!("{m:02}{s}{d:02}{s}{y:04}"),
                DateOrder::DayMonthYear => format!("{d:02}{s}{m:02}{s}{y:04}"),
                DateOrder::YearMonthDay => format!("{y:04}{s}{m:02}{s}{d:02}"),
            }
        });
        Self::new(title, Value::Date(date, text), Alignment::Start)
    }

    /// Digits of equal width in the cells and totals, so that they line up and a
    /// changing number does not move. A [`number`](Self::number) column has
    /// them already.
    ///
    /// ```
    /// use sagui_widgets::table::Column;
    ///
    /// let code: Column<u32> = Column::computed("Code", |n| format!("#{n}")).tabular_digits();
    /// ```
    #[inline(never)]
    pub fn tabular_digits(mut self) -> Self {
        self.spec.font.tabular = true;
        self
    }

    /// Extra space after every character of the cells and totals, in thousandths
    /// of the font size; a negative value moves them together.
    ///
    /// ```
    /// use sagui_widgets::table::Column;
    ///
    /// let code: Column<String> = Column::text("Code", |code: &String| code).letter_spacing(40);
    /// ```
    #[inline(never)]
    pub fn letter_spacing(mut self, spacing: i16) -> Self {
        self.spec.font.spacing = spacing;
        self
    }

    /// How a [`date`](Self::date) column writes its dates. Other columns ignore
    /// it.
    #[inline(never)]
    pub fn format_date(mut self, format: impl Fn(SimpleDate) -> String + 'static) -> Self {
        if let Value::Date(date, text) = &mut self.data.value {
            let date = date.clone();
            *text = Rc::new(move |item, _| date(item).map(&format).unwrap_or_default());
        }
        self
    }

    /// A view in each cell. A row in it that is wider than the cell narrows its
    /// widest views, so texts are cut. With [`wrap`](Self::wrap), the table's row
    /// grows with the view. The builder runs once when the cell comes into view
    /// and gets a [`Row`] handle: read the item inside reactive closures, and a
    /// change to it updates the view in place, so an input keeps its focus and
    /// caret. Items are not compared, so there is no form that rebuilds only
    /// changed rows.
    ///
    /// The column cannot be sorted or copied until it is given
    /// [`as_text`](Self::as_text), [`sort_by`](Self::sort_by) or
    /// [`sort_key`](Self::sort_key).
    pub fn view<V: View + 'static>(
        title: impl IntoTextSource,
        build: impl Fn(Row<T>) -> V + 'static,
    ) -> Self {
        let mut column = Self::new(
            title,
            Value::View(Rc::new(move |row| build(row).boxed()), None),
            Alignment::Start,
        );
        column.spec.squeeze = Some(squeeze);
        column.spec.names = false;
        column
    }

    /// Check boxes that select rows, with a header box for all of them. Pinned
    /// to the left. Bind `.selected_many` or `.selection` to read the choice.
    pub fn check() -> Self {
        Self {
            spec: Spec::boxes(Kind::Check, "check"),
            data: Data::new(Value::None),
        }
    }

    /// Names the column in saved state and in remote sort requests. Defaults to
    /// the title.
    #[inline(never)]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.spec.id = Some(id.into());
        self
    }

    /// A fixed width. The user can still resize the column.
    #[inline(never)]
    pub fn width(mut self, width: impl Into<f64>) -> Self {
        self.spec.width = Width::Fixed(width.into().max(0.));
        self
    }

    /// The share of the free space this column takes, relative to the other
    /// flexible columns. Default 1.
    #[inline(never)]
    pub fn flex(mut self, weight: impl Into<f64>) -> Self {
        self.spec.width = Width::Flex(weight.into().max(0.));
        self
    }

    /// As wide as its header and the rows shown first need. A double click on
    /// the divider measures again, for any column.
    #[inline(never)]
    pub fn auto_width(mut self) -> Self {
        self.spec.width = Width::Auto;
        self
    }

    /// The narrowest the column gets, also while resizing.
    #[inline(never)]
    pub fn min_width(mut self, width: impl Into<f64>) -> Self {
        self.spec.min = Some(width.into().max(0.));
        self
    }

    /// The widest the column gets, also while resizing.
    #[inline(never)]
    pub fn max_width(mut self, width: impl Into<f64>) -> Self {
        self.spec.max = Some(width.into().max(0.));
        self
    }

    /// Where the header and the cells sit. Numbers default to `End`, check
    /// boxes to `Center`, the rest to `Start`. With `Start`, `Center` and `End` a
    /// view in a cell is as wide as its content, except one that fills the width
    /// by nature, such as a text field. `Stretch` gives any view the whole cell.
    #[inline(never)]
    pub fn align(mut self, align: Alignment) -> Self {
        self.spec.align = align;
        self
    }

    /// Leaves the column out while the table is narrower than `width`. A column
    /// left out has no place in the header, the keyboard's way, copies or the
    /// column menu; a sort by it stays. At least one column of data always
    /// shows: the one with the smallest width.
    ///
    /// ```
    /// use sagui_widgets::Column;
    ///
    /// let size: Column<u64> = Column::number("Size", |n| *n as f64).hide_below(520);
    /// ```
    #[inline(never)]
    pub fn hide_below(mut self, width: impl Into<f64>) -> Self {
        self.spec.hide_below = Some(width.into());
        self.spec.hiding = Some(super::narrow::plugin);
        self
    }

    /// Keeps the column at the left or right edge while the others scroll.
    /// `Side::Top` and `Side::Bottom` do nothing. Pins are ignored while the
    /// pinned columns would leave no room for the others.
    #[inline(never)]
    pub fn pin(mut self, side: Side) -> Self {
        self.spec.pin = matches!(side, Side::Left | Side::Right).then_some(side);
        self
    }

    /// Hidden until shown from the column menu or through
    /// [`TableState`](crate::TableState).
    #[inline(never)]
    pub fn hidden(mut self) -> Self {
        self.spec.hidden = true;
        self
    }

    /// Text that does not fit goes to more lines, and the row grows with it.
    #[inline(never)]
    pub fn wrap(mut self) -> Self {
        self.spec.wrap = true;
        self
    }

    /// How text that does not fit is cut. Without this it ends in an ellipsis.
    /// The whole text stays in the tooltip, in copies and for screen readers.
    ///
    /// ```
    /// use sagui_widgets::{Column, TextTrimming};
    ///
    /// let topic = Column::text("Topic", |topic: &String| topic)
    ///     .trimming(TextTrimming::MiddleEllipsis);
    /// ```
    #[inline(never)]
    pub fn trimming(mut self, trimming: TextTrimming) -> Self {
        self.spec.cut = Some((trimming, crate::rich_text::shorten));
        self
    }

    /// How a [`number`](Self::number) column writes its values, footer not
    /// included. Other columns ignore it.
    #[inline(never)]
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        if let Value::Number(_, slot) = &mut self.data.value {
            *slot = Some(Rc::new(format));
        }
        self
    }

    /// The text of a [`view`](Self::view) cell, used for sorting, copying, the
    /// row name and accessibility. Other columns ignore it.
    #[inline(never)]
    pub fn as_text(mut self, text: impl Fn(&T) -> String + 'static) -> Self {
        if let Value::View(_, slot) = &mut self.data.value {
            let text: Text<T> = Rc::new(text);
            *slot = Some(text.clone());
            self.spec.names = true;
            if self.data.compare.is_none() {
                self.data.compare = Some(Comparer::new(Rc::new(move |a, b| {
                    SortValue::from_cell(&text(a)).compare(&SortValue::from_cell(&text(b)))
                })));
            }
        }
        self
    }

    /// Sorts by comparing items.
    #[inline(never)]
    pub fn sort_by(mut self, compare: impl Fn(&T, &T) -> Ordering + 'static) -> Self {
        self.data.compare = Some(Comparer::new(Rc::new(compare)));
        self
    }

    /// Sorts by a value taken from each item.
    #[inline(never)]
    pub fn sort_key<S: Ord>(self, key: impl Fn(&T) -> S + 'static) -> Self {
        self.sort_by(move |a, b| key(a).cmp(&key(b)))
    }

    /// Whether a click on the header sorts. On by default for columns that have
    /// something to sort by. A remote source only needs the id, so a view
    /// column may turn it on there.
    #[inline(never)]
    pub fn sortable(mut self, sortable: bool) -> Self {
        self.spec.sortable = Some(sortable);
        self
    }

    /// With `false`, the column keeps its place under
    /// [`configurable_columns`](crate::Table::configurable_columns): the user
    /// cannot drag it, and no other column can be dragged across it. The order
    /// set through [`TableState`](crate::TableState) still applies.
    #[inline(never)]
    pub fn movable(mut self, movable: bool) -> Self {
        self.spec.movable = movable;
        self
    }

    /// With `false`, the user cannot change the width: the divider does not
    /// drag and a double click on it does nothing.
    #[inline(never)]
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.spec.resizable = resizable;
        self
    }

    /// A text under the column, computed from the rows that pass the filter. In
    /// a grouped table, also shown in each group header for that group. A
    /// remote source only has the rows it loaded.
    #[inline(never)]
    pub fn footer(
        mut self,
        footer: impl Fn(&mut dyn Iterator<Item = &T>) -> String + 'static,
    ) -> Self {
        self.data.footer = Some(Rc::new(move |items, slots| {
            footer(&mut slots.iter().filter_map(|&slot| items.get(slot as usize)))
        }));
        self.spec.footer = true;
        self
    }

    /// Makes the cells editable: Enter, F2 or a double click builds an editor
    /// for the item. See [`CellEditor`].
    #[inline(never)]
    pub fn editor(mut self, editor: impl Fn(&T) -> CellEditor + 'static) -> Self {
        self.data.editor = Some(Rc::new(editor));
        self.spec.editing = Some(Editing::plugin);
        self
    }
}

/// Takes width from the widest views first, so that the small ones, such as an
/// icon or a badge, stay whole.
fn squeeze(
    cx: &mut TreeLayoutCx<'_>,
    children: &[NodeId],
    sizes: &mut [Size],
    (row, available): (f64, f64),
    limits: BoxConstraints,
) -> (f64, f64) {
    let before: f64 = sizes.iter().map(|s| s.width).sum();
    let room = available - (row - before);
    let mut widths: Vec<f64> = sizes.iter().map(|s| s.width).collect();
    sagui_core::sort_f64(&mut widths);
    // The width that no child may pass for all of them to fit.
    let mut left = room.max(0.);
    let mut cap = f64::INFINITY;
    for (i, &width) in widths.iter().enumerate() {
        let share = left / (widths.len() - i) as f64;
        if width > share {
            cap = share;
            break;
        }
        left -= width;
    }
    for (&child, size) in children.iter().zip(&mut *sizes) {
        if size.width > cap {
            let mut limits = limits;
            limits.max.width = cap;
            *size = cx.measure_child(child, limits);
        }
    }
    let after: f64 = sizes.iter().map(|s| s.width).sum();
    let tallest = sizes.iter().fold(0.0, |tallest, s| s.height.max(tallest));
    (row + after - before, tallest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_group_thousands_the_way_the_language_does() {
        let marks = Marks {
            decimal: ',',
            group: '.',
            date_order: DateOrder::DayMonthYear,
            date_separator: '/',
        };
        assert_eq!(plain_number(1_234_567.5, marks), "1.234.567,5");
        assert_eq!(plain_number(-1000.0, marks), "-1.000");
        assert_eq!(plain_number(999.0, marks), "999");
        assert_eq!(plain_number(-0.0, marks), "0");
        assert_eq!(plain_number(f64::INFINITY, marks), "inf");
    }
}
