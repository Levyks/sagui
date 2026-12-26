//! The data table: typed, keyed and virtual. See [`table`] and [`Column`].
//!
//! The pieces: [`column`] is what the application declares, `model` the only
//! generic code, `grid` the widget's state and layout, `header`, `body`,
//! `keyboard` and `semantics` its faces, and the rest are behaviours a table
//! only links when it asks for them.

mod arrivals;
mod body;
mod column;
mod configure;
mod copy;
mod edit;
mod grid;
mod header;
mod keyboard;
mod layout;
mod menu;
mod model;
mod narrow;
mod opening;
mod picks;
mod reorder;
mod rows_height;
mod search;
#[cfg(feature = "a11y")]
mod semantics;
mod state;
pub(crate) mod tip;
mod tone;

pub use column::Column;
pub use edit::CellEditor;
pub use state::{TableSelection, TableState, table_state};

use crate::engine::{Engine, Grouping, IntoSource, Keyed, Row, SelectedKeys, Selection};
use crate::scroll::{ScrollHandle, ScrollLink};
use crate::{BadgeTone, CheckState, MenuItem};
use column::{Data, Kind, Spec};
use grid::{Core, Inner, Plugin, Slots, TableWidget, Words};
use sagui_core::{
    geometry::{Point, Rect, RoundedRectRadii},
    id::NodeId,
    reactive::{Bind, Binding, IntoReactive, RwSignal, signal},
    style::TextStyle,
    tree::{UiTree, View, ViewExt},
};
use std::{cell::Cell, collections::HashSet, hash::Hash, rc::Rc};

type Label<T> = Rc<dyn Fn(&T) -> String>;
type RowMenuParts<T> = (model::Menu<T>, fn() -> Box<dyn Plugin>);
type MakePicks<K> = Box<dyn FnOnce() -> Box<dyn picks::Picks<K>>>;
type MakeEngine<T, K> = Box<dyn FnOnce() -> Engine<T, K>>;
type Predicate<T> = Rc<dyn Fn(&T) -> bool>;
type MakeSearch<T, K> =
    Box<dyn FnOnce(Engine<T, K>, Vec<column::MarkedText<T>>, Marks) -> Box<dyn Plugin>>;
type Marks = Rc<Cell<column::Marks>>;
type MakeTone<T, K> = Box<dyn FnOnce(Engine<T, K>) -> tone::Paint>;

/// Makes the plugin that gives a table the height of its rows.
type MakeRows = fn(usize) -> Box<dyn Plugin>;

/// A keyed table of any item type. See [`table`].
pub struct Table<T: 'static, K: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    engine: MakeEngine<T, K>,
    columns: Vec<Column<T>>,
    filter: Option<Predicate<T>>,
    /// Only `.immutable_rows()` links the memory of matches.
    immutable: Option<fn(&Engine<T, K>)>,
    /// Only `.filter_text(..)` links the search.
    search: Option<MakeSearch<T, K>>,
    disabled_rows: Option<Predicate<T>>,
    group: Option<Grouping<T>>,
    label: Option<Label<T>>,
    height: Option<model::RowHeight<T>>,
    detail: Option<model::Detail<T>>,
    row_menu: Option<RowMenuParts<T>>,
    tone: Option<MakeTone<T, K>>,
    plain: Plain<K>,
}

/// What was said about a table without naming its item type, so that the code
/// which reads it is compiled once for each key type.
struct Plain<K: 'static> {
    state: Option<TableState>,
    single: Option<Binding<Option<K>>>,
    multi: Option<Selection<K>>,
    /// A function pointer, so that only `.selection()` links its code.
    matching: Option<MakePicks<K>>,
    /// Only `.shown_into(..)` links the count.
    shown: Option<crate::engine::ShownInto<K>>,
    on_activate: Option<Rc<dyn Fn(K)>>,
    row_height: Option<f64>,
    row_lines: bool,
    cell_navigation: bool,
    configurable: Option<fn(usize) -> Box<dyn Plugin>>,
    copy: Option<fn(bool) -> Box<dyn Plugin>>,
    reorder: Option<reorder::Make<K>>,
    reorder_any_view: bool,
    follow_end: bool,
    copy_headers: bool,
    scroll: Option<ScrollHandle>,
    /// Counts new rows, which only the holder of a handle can ask about.
    arrivals: Option<fn() -> Box<dyn Plugin>>,
    slots: Slots,
    /// Function pointers and closures, so that only their methods link them.
    open: Option<fn() -> Box<dyn Plugin>>,
    max_rows: Option<(usize, MakeRows)>,
    frameless: bool,
    header_style: Option<TextStyle>,
    cell_padding: Option<f64>,
    edge_padding: Option<f64>,
    corners: Option<RoundedRectRadii>,
}

impl<K> Default for Plain<K> {
    fn default() -> Self {
        Self {
            state: None,
            single: None,
            multi: None,
            matching: None,
            shown: None,
            on_activate: None,
            row_height: None,
            row_lines: false,
            cell_navigation: false,
            configurable: None,
            copy: None,
            reorder: None,
            reorder_any_view: false,
            follow_end: false,
            copy_headers: false,
            scroll: None,
            arrivals: None,
            slots: Slots::default(),
            open: None,
            max_rows: None,
            frameless: false,
            header_style: None,
            cell_padding: None,
            edge_padding: None,
            corners: None,
        }
    }
}

/// A table of the items of a signal, a memo or a [`remote`](crate::remote)
/// source. `key` names each item and must be unique.
///
/// Columns are [`Column`] values. Only the rows and columns on screen are built,
/// and a cell view stays while its row does, so typing in it survives changes
/// to the data. The source keeps its order: sorting and filtering only change
/// what is shown.
///
/// Without `.selected`, `.selected_many` or `.selection`, one row can still be
/// highlighted. A key that leaves a local source leaves the selection; a
/// filtered out one stays.
///
/// Keys: arrows, Home, End and Page Up and Down move the selection (Shift for a
/// range, Ctrl to move without selecting). Space toggles, Ctrl+A selects all,
/// Escape clears a multiple selection, Enter activates or edits, F2 edits, and
/// Up from the first row goes to the header, where Enter sorts (Shift adds a
/// column) and Shift+arrows resize.
///
/// ```
/// use sagui_core::reactive::{signal, RwSignal};
/// use sagui_widgets::{Column, table};
/// struct Order { id: u64, customer: String, total: f64 }
///
/// fn orders(rows: RwSignal<Vec<Order>>) -> impl sagui_core::tree::View {
///     table(rows, |o| o.id).columns([
///         Column::check(),
///         Column::text("Customer", |o: &Order| &o.customer).flex(2),
///         Column::number("Total", |o: &Order| o.total)
///             .format(|v| format!("$ {v:.2}"))
///             .footer(|rows| format!("$ {:.2}", rows.map(|o| o.total).sum::<f64>())),
///     ])
/// }
/// ```
///
/// # Panics
///
/// When two items of a local source have the same key.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn table<T: 'static, K: Clone + Eq + Hash + 'static>(
    items: impl IntoSource<T> + 'static,
    key: impl Fn(&T) -> K + 'static,
) -> Table<T, K> {
    Table {
        modifiers: Default::default(),
        engine: Box::new(move || Engine::new(items, key)),
        columns: Vec::new(),
        filter: None,
        immutable: None,
        search: None,
        disabled_rows: None,
        group: None,
        label: None,
        height: None,
        detail: None,
        row_menu: None,
        tone: None,
        plain: Plain::default(),
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Table<T, K> {
    common_modifiers!();
    common_size!();
    common_width!();
    common_height!();

    /// The columns, in order. Calling it again adds more.
    pub fn columns(mut self, columns: impl IntoIterator<Item = Column<T>>) -> Self {
        self.columns.extend(columns);
        self
    }

    /// Keeps sort, widths, order and visibility in a handle the application
    /// can read, set and save.
    pub fn state(mut self, state: TableState) -> Self {
        self.plain.state = Some(state);
        self
    }

    /// The selected key. Next to `.selected_many`, the key last addressed.
    pub fn selected(mut self, value: impl Bind<Option<K>>) -> Self {
        self.plain.single = Some(value.bind());
        self
    }

    /// Any number of rows. Ctrl toggles one, Shift takes a range in the order
    /// shown.
    pub fn selected_many<C: SelectedKeys<K>>(mut self, value: impl Bind<C>) -> Self {
        self.plain.multi = Some(C::selection(value.bind()));
        self
    }

    /// Like `.selected_many`, but "select all" on a remote source also means
    /// the rows that are not loaded. Replaces `.selected` and
    /// `.selected_many`.
    pub fn selection(mut self, value: impl Bind<TableSelection<K>>) -> Self {
        let value = value.bind();
        self.plain.matching = Some(Box::new(move || {
            Box::new(picks::Matching {
                value,
                anchor: None,
            })
        }));
        self
    }

    /// Shows only the items the predicate accepts. Signals it reads are
    /// tracked. A remote source is never filtered here.
    pub fn filter(mut self, predicate: impl Fn(&T) -> bool + 'static) -> Self {
        self.filter = Some(Rc::new(predicate));
        self
    }

    /// Shows the rows that have every word of `text` in their text, computed,
    /// number, date and [`as_text`](Column::as_text) columns, hidden ones
    /// included, in any order, ignoring case and accents, and marks what
    /// matched. Empty text shows everything, and [`filter`](Self::filter) still
    /// applies. With a remote source the text is sent to the loader as
    /// [`Query::text`](crate::Query) instead.
    pub fn filter_text(mut self, text: impl IntoReactive<String>) -> Self {
        let text = text.into_reactive();
        self.search = Some(Box::new(move |engine, columns, marks| {
            search::install(engine, columns, marks, text)
        }));
        self
    }

    /// The application promises that a row with the same key never changes, as
    /// in a log. What [`filter`](Self::filter) and
    /// [`filter_text`](Self::filter_text) said about a key is then remembered,
    /// so a write to the items asks about new keys only, and rows that stay are
    /// not read again. A change of a signal they read, or of the search text,
    /// asks again.
    ///
    /// If the promise is broken, a row that changed keeps the answer and the
    /// cells of its old content: it may stay shown though it no longer matches,
    /// or stay hidden though it does. Give changed content a new key. The
    /// filter must also depend on nothing but the row and signals.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::{Column, table};
    /// let lines = signal(vec![(1u64, "started".to_owned())]);
    /// let view = table(lines, |line| line.0)
    ///     .columns([Column::text("Message", |line: &(u64, String)| &line.1)])
    ///     .immutable_rows();
    /// ```
    pub fn immutable_rows(mut self) -> Self {
        self.immutable = Some(Engine::set_immutable);
        self
    }

    /// Writes the number of rows that [`filter`](Self::filter) and
    /// [`filter_text`](Self::filter_text) leave to `count`, those of closed
    /// groups included. For the total of a remote source use
    /// [`Remote::total_into`](crate::Remote::total_into).
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::{Column, table};
    /// let names = signal(vec!["Ada".to_owned()]);
    /// let shown = signal(0);
    /// let view = table(names, |name| name.clone())
    ///     .columns([Column::text("Name", |name: &String| name)])
    ///     .shown_into(shown);
    /// ```
    pub fn shown_into(mut self, count: RwSignal<usize>) -> Self {
        self.plain.shown = Some((count, crate::engine::count_into));
        self
    }

    /// Rows that cannot be selected, activated or edited.
    pub fn disabled_if(mut self, predicate: impl Fn(&T) -> bool + 'static) -> Self {
        self.disabled_rows = Some(Rc::new(predicate));
        self
    }

    /// The name of a row for accessibility and tests. Default: the first
    /// column.
    pub fn label(self, label: impl Fn(&T) -> &str + 'static) -> Self {
        self.format_label(move |item| label(item).to_owned())
    }

    /// The name of a row for accessibility and tests, made when needed.
    pub fn format_label(mut self, label: impl Fn(&T) -> String + 'static) -> Self {
        self.label = Some(Rc::new(label));
        self
    }

    /// The height of every row. Default: the theme's row height.
    pub fn row_height(mut self, height: impl Into<f64>) -> Self {
        self.plain.row_height = Some(height.into().max(16.));
        self
    }

    /// A height for each row. It is asked of every row when the data changes,
    /// so it should be cheap.
    pub fn row_heights(mut self, height: impl Fn(&T) -> f64 + 'static) -> Self {
        self.height = Some(Rc::new(height));
        self
    }

    /// A hairline under each row.
    pub fn row_lines(mut self) -> Self {
        self.plain.row_lines = true;
        self
    }

    /// Arrow keys move a cursor over cells instead of rows. Enter edits the
    /// cell or goes into its view, and Escape comes back.
    pub fn cell_navigation(mut self) -> Self {
        self.plain.cell_navigation = true;
        self
    }

    /// Lets the rows be moved, by drag (the whole selection, if the row is part
    /// of it), by finger after a long press, and with Alt+Up and Alt+Down. The
    /// table reports the move in keys and changes nothing itself: apply it to the
    /// items, for instance with [`crate::Reorder::apply`].
    ///
    /// Rows do not move while the table is sorted, filtered to fewer rows,
    /// grouped or remote, since what it shows is then not the order being changed.
    /// See [`Table::reorder_in_any_view`].
    pub fn on_reorder(mut self, report: impl Fn(crate::Reorder<K>) + 'static) -> Self {
        self.plain.reorder = Some(reorder::plugin(Rc::new(report)));
        self
    }
    /// Lets `on_reorder` move rows while sorted, filtered, grouped or remote too.
    /// The target and side are then those on screen, for the application to make
    /// sense of.
    pub fn reorder_in_any_view(mut self, any: bool) -> Self {
        self.plain.reorder_any_view = any;
        self
    }
    /// Runs on a double click or Enter on a row.
    pub fn on_activate(mut self, activate: impl Fn(K) + 'static) -> Self {
        self.plain.on_activate = Some(Rc::new(activate));
        self
    }

    /// One click or tap on a row runs [`on_activate`](Self::on_activate), and
    /// rows that open something show a hand cursor. A double click then
    /// activates once, not twice.
    ///
    /// The click still selects the row. These do not activate: a press on a
    /// button, link, check box or field inside a row (it does only that, and
    /// does not select either), Ctrl or Shift clicks, a drag, a press that moved,
    /// the check and chevron columns, and disabled rows. Without `on_activate`
    /// this does nothing.
    ///
    /// ```
    /// use sagui_widgets::{Column, table};
    /// # use sagui_core::reactive::signal;
    /// let names = signal(vec!["Ada".to_owned()]);
    /// table(names, |name| name.clone())
    ///     .columns([Column::text("Name", |name: &String| name)])
    ///     .on_activate(|name| println!("open {name}"))
    ///     .activate_on_click();
    /// ```
    pub fn activate_on_click(mut self) -> Self {
        self.plain.open = Some(opening::plugin);
        self
    }

    /// As tall as its rows, up to `rows` of them, instead of a height of its
    /// own. More rows scroll. The header, footer and sideways scroll bar are on
    /// top of that, a group header counts as a row, and an empty table is tall
    /// enough for what it says. A height the table is given, or a lower limit of
    /// its parent, still wins.
    ///
    /// ```
    /// use sagui_widgets::{Column, table};
    /// # use sagui_core::reactive::signal;
    /// let names = signal(vec!["Ada".to_owned()]);
    /// table(names, |name| name.clone())
    ///     .columns([Column::text("Name", |name: &String| name)])
    ///     .max_rows(8);
    /// ```
    pub fn max_rows(mut self, rows: usize) -> Self {
        self.plain.max_rows = Some((rows.max(1), rows_height::plugin));
        self
    }

    /// Without its border, background and rounded corners, for a table inside
    /// a card. Keyboard focus still shows.
    ///
    /// ```
    /// use sagui_widgets::{Column, table};
    /// # use sagui_core::reactive::signal;
    /// let names = signal(vec!["Ada".to_owned()]);
    /// table(names, |name| name.clone())
    ///     .columns([Column::text("Name", |name: &String| name)])
    ///     .frameless();
    /// ```
    pub fn frameless(mut self) -> Self {
        self.plain.frameless = true;
        self
    }

    /// The space between the left and right edge of the table and its columns, in
    /// DIPs. The highlight of a row covers it. Default: none for a
    /// [`frameless`](Self::frameless) table, else the padding of the theme's menus.
    pub fn edge_padding(mut self, padding: impl Into<f64>) -> Self {
        self.plain.edge_padding = Some(padding.into().max(0.0));
        self
    }

    /// The round corners of what a [`frameless`](Self::frameless) table fills, given
    /// as `(top left, top right, bottom right, bottom left)`. The highlight of a row
    /// or header that lies in such a corner is as round.
    ///
    /// ```
    /// use sagui_widgets::{Column, card, hseparator, label, table, vstack};
    /// # use sagui_core::{geometry::Insets, reactive::signal, style::Theme};
    /// let names = signal(vec!["Ada".to_owned()]);
    /// let round = f64::from(Theme::default().container.radius) - 1.0;
    /// // Up to the edges of the card, inside its line.
    /// card(vstack((
    ///     label("Names"),
    ///     hseparator().line_margin(0.0),
    ///     table(names, |name| name.clone())
    ///         .columns([Column::text("Name", |name: &String| name)])
    ///         .frameless()
    ///         .edge_padding(8.0)
    ///         .corner_radii((0.0, 0.0, round, round)),
    /// )))
    /// .padding(Insets::new(1.0, 1.0, 1.0, 1.0));
    /// ```
    pub fn corner_radii(mut self, radii: impl Into<RoundedRectRadii>) -> Self {
        self.plain.corners = Some(radii.into());
        self
    }

    /// Tints single rows. `None` leaves a row as it is. The tint is see-through,
    /// so selection and hover stay visible under it. Signals the function reads
    /// are followed. Colour is not enough on its own: say the same in a cell.
    ///
    /// ```
    /// use sagui_widgets::{BadgeTone, Column, table};
    /// # use sagui_core::reactive::signal;
    /// let used = signal(vec![40_u32, 100]);
    /// table(used, |n| *n)
    ///     .columns([Column::number("Used", |n: &u32| *n)])
    ///     .row_tone(|n| (*n >= 100).then_some(BadgeTone::Warning));
    /// ```
    pub fn row_tone(mut self, tone: impl Fn(&T) -> Option<BadgeTone> + 'static) -> Self {
        self.tone = Some(Box::new(move |engine| tone::paint(engine, tone)));
        self
    }

    /// The text of the column titles of this table. Default: the theme's label
    /// size in semibold.
    ///
    /// ```
    /// use sagui_core::style::{FontWeight, TextStyle};
    /// use sagui_widgets::{Column, table};
    /// # use sagui_core::reactive::signal;
    /// let names = signal(vec!["Ada".to_owned()]);
    /// table(names, |name| name.clone())
    ///     .columns([Column::text("Name", |name: &String| name)])
    ///     .header_style(TextStyle {
    ///         size: 11.0,
    ///         line_height: 14.0,
    ///         weight: FontWeight::Bold,
    ///     });
    /// ```
    pub fn header_style(mut self, style: TextStyle) -> Self {
        self.plain.header_style = Some(style);
        self
    }

    /// The space left and right inside each cell of this table. Default: the
    /// theme's row padding. The height of a row is [`row_height`](Self::row_height).
    ///
    /// ```
    /// use sagui_widgets::{Column, table};
    /// # use sagui_core::reactive::signal;
    /// let names = signal(vec!["Ada".to_owned()]);
    /// table(names, |name| name.clone())
    ///     .columns([Column::text("Name", |name: &String| name)])
    ///     .cell_padding(6.0);
    /// ```
    pub fn cell_padding(mut self, padding: impl Into<f64>) -> Self {
        self.plain.cell_padding = Some(padding.into().max(0.));
        self
    }

    /// The context menu of a row: right click, the menu key or Shift+F10. The
    /// row is selected first, so the menu can act on the selection.
    pub fn row_menu(mut self, menu: impl Fn(&T) -> Vec<MenuItem> + 'static) -> Self {
        self.row_menu = Some((Rc::new(menu), menu::RowMenu::plugin));
        self
    }

    /// A view that opens under a row from a chevron column. Its height is the
    /// view's own.
    pub fn detail<V: View + 'static>(mut self, detail: impl Fn(Row<T>) -> V + 'static) -> Self {
        self.detail = Some(Rc::new(move |row| detail(row).boxed()));
        self
    }

    /// Groups rows with the same label under a header that folds, with the
    /// column footers of the group. Groups are in order of first appearance. A
    /// remote source keeps its order and gets a header wherever the label
    /// changes.
    pub fn group_by(mut self, label: impl Fn(&T) -> String + 'static) -> Self {
        self.group = Some(Grouping::new(Rc::new(label)));
        self
    }

    /// Lets the user drag headers to reorder columns and choose from the
    /// header's context menu which ones show.
    pub fn configurable_columns(mut self) -> Self {
        self.plain.configurable = Some(|columns| Box::new(configure::Configure::new(columns)));
        self
    }

    /// Ctrl+C copies the selected rows as tab separated text, or the cell
    /// under the cursor with `.cell_navigation()`.
    pub fn copyable(mut self) -> Self {
        self.plain.copy = Some(|headers| Box::new(copy::Copy { headers }));
        self
    }

    /// Like [`copyable`](Self::copyable), with the column titles as first line.
    pub fn copy_headers(mut self) -> Self {
        self.plain.copy_headers = true;
        self.copyable()
    }

    /// Stays at the end while new rows arrive, as a log does. It stops when the
    /// user scrolls up, and starts again when they come back to the end or
    /// [`scroll_to_bottom`](ScrollHandle::scroll_to_bottom) is called.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::{Column, table};
    /// let lines = signal(vec![(1u64, "started".to_owned())]);
    /// let view = table(lines, |line| line.0)
    ///     .columns([Column::text("Message", |line: &(u64, String)| &line.1)])
    ///     .follow_end(true);
    /// ```
    pub fn follow_end(mut self, follow: bool) -> Self {
        self.plain.follow_end = follow;
        self
    }

    /// Lets the application read and move the position, and scroll to a key.
    pub fn scroll_handle(mut self, handle: ScrollHandle) -> Self {
        self.plain.scroll = Some(handle);
        // Counting the new rows is only for who holds a handle.
        self.plain.arrivals = Some(|| Box::<arrivals::Newest>::default());
        self
    }

    /// Shown instead of rows when there are none. Default: "No items".
    pub fn empty<V: View + 'static>(mut self, view: impl Fn() -> V + 'static) -> Self {
        self.plain.slots.empty = Some(Rc::new(move || view().boxed()));
        self
    }

    /// Shown while a remote source loads its first rows.
    pub fn loading<V: View + 'static>(mut self, view: impl Fn() -> V + 'static) -> Self {
        self.plain.slots.loading = Some(Rc::new(move || view().boxed()));
        self
    }

    /// Shown when a remote source failed before giving rows. Gets the message
    /// and a function that asks again. A later page that fails is reported in
    /// a strip over the last rows.
    pub fn failed<V: View + 'static>(
        mut self,
        view: impl Fn(String, Rc<dyn Fn()>) -> V + 'static,
    ) -> Self {
        self.plain.slots.failed = Some(Rc::new(move |message, retry| view(message, retry).boxed()));
        self
    }
}

/// Unique ids, from the ids given or else the titles.
fn ids(specs: &[Spec]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::with_capacity(specs.len());
    for (column, spec) in specs.iter().enumerate() {
        let mut id = spec.id.clone().unwrap_or_else(|| spec.title.eval());
        if ids.contains(&id) {
            id = format!("{id}#{column}");
        }
        ids.push(id);
    }
    ids
}

/// Makes the reorder plugin, which needs the tree.
type MakeReorder<'a> = dyn FnMut(&mut UiTree) -> Box<dyn Plugin> + 'a;

/// The parts of a table that do not know the item and key types.
struct Parts {
    modifiers: sagui_core::tree::Modifiers,
    specs: Vec<Spec>,
    state: Option<TableState>,
    has_footer: bool,
    editing: Option<fn() -> Box<dyn Plugin>>,
    hiding: Option<fn() -> Box<dyn Plugin>>,
    copy: Option<fn(bool) -> Box<dyn Plugin>>,
    copy_headers: bool,
    menu: Option<fn() -> Box<dyn Plugin>>,
    configurable: Option<fn(usize) -> Box<dyn Plugin>>,
    scroll: Option<ScrollHandle>,
    arrivals: Option<fn() -> Box<dyn Plugin>>,
    follow_end: bool,
    cell_navigation: bool,
    row_lines: bool,
    row_height: Option<f64>,
    slots: Slots,
    marks: Marks,
    search: Option<Box<dyn Plugin>>,
    open: Option<fn() -> Box<dyn Plugin>>,
    max_rows: Option<(usize, MakeRows)>,
    tone: Option<tone::Paint>,
    frameless: bool,
    header_style: Option<TextStyle>,
    cell_padding: Option<f64>,
    edge_padding: Option<f64>,
    corners: Option<RoundedRectRadii>,
}

/// Number and date marks of the app's language, before anything reads a cell.
fn localize(tree: &UiTree, marks: &Marks) {
    if tree.language_tag().is_some() {
        marks.set(column::Marks::of(tree.localization()));
    }
}

/// Builds the widget around the model: everything here exists once in a program.
/// `reorder` and `start` are the two steps that need the engine.
fn assemble(
    tree: &mut UiTree,
    parts: Parts,
    mut model: Box<dyn model::Model>,
    start: &dyn Fn(),
    reorder: Option<&mut MakeReorder<'_>>,
) -> NodeId {
    let specs = parts.specs;
    let has_footer = parts.has_footer;
    let marks = parts.marks;
    let ids = ids(&specs);
    let state = parts.state.unwrap_or_else(table_state);
    sagui_core::reactive::untracked(|| {
        if state.saved.with(|s| s.0.hidden.is_none()) {
            let hidden = specs
                .iter()
                .zip(&ids)
                .filter(|(spec, _)| spec.hidden)
                .map(|(_, id)| id.clone())
                .collect();
            state.set_hidden(hidden);
        }
    });
    let columns = specs.len();
    let mut core = Core {
        id: Rc::new(Cell::new(NodeId::default())),
        titles: vec![String::new(); columns],
        specs,
        ids,
        state,
        saved: Default::default(),
        shown: Vec::new(),
        narrow: Vec::new(),
        columns: Default::default(),
        auto: vec![None; columns],
        fit: None,
        look: Default::default(),
        words: Words::default(),
        scroll: Point::ZERO,
        link: ScrollLink::new(parts.scroll),
        lines: Default::default(),
        display: None,
        groups: Vec::new(),
        collapsed: Default::default(),
        expanded: Default::default(),
        detail_heights: Default::default(),
        wrapped: Default::default(),
        rows: 0,
        total: None,
        status: crate::engine::Status::Ready,
        has_more: false,
        revision: 0,
        header_check: CheckState::Unchecked,
        has_footer,
        footers: Vec::new(),
        group_footers: Vec::new(),
        slot_width: 0.,
        cursor: None,
        column: 0,
        header_cursor: None,
        cell_navigation: parts.cell_navigation,
        row_lines: parts.row_lines,
        row_height: parts.row_height,
        hover: Default::default(),
        pin: None,
        measured: None,
        resizing: None,
        pressed_header: None,
        on_divider: false,
        bounds: Rect::ZERO,
        header: Rect::ZERO,
        body: Rect::ZERO,
        bar_room: 0.,
        strip: Rect::ZERO,
        marks,
        footer: Rect::ZERO,
        opens: parts.open.is_some() && model.has_activate(),
        border: if parts.frameless { 0. } else { 1. },
        header_style: parts.header_style,
        cell_padding: parts.cell_padding,
        edge_padding: parts.edge_padding,
        corners: parts.corners,
        tone: parts.tone,
    };
    if parts.follow_end {
        core.link.follow_end();
    }
    core.saved = sagui_core::reactive::untracked(|| state.saved.with(|s| s.0.clone()));
    grid::apply_sort(&mut core, &mut *model);
    start();

    let waker = signal(0);
    let mut plugins: Vec<Box<dyn Plugin>> = Vec::new();
    if let Some(hiding) = parts.hiding {
        plugins.push(hiding());
    }
    plugins.extend(parts.search);
    if let Some(editing) = parts.editing {
        plugins.push(editing());
    }
    if let Some(arrivals) = parts.arrivals {
        plugins.push(arrivals());
    }
    if let Some(copy) = parts.copy {
        plugins.push(copy(parts.copy_headers));
    }
    if let Some(menu) = parts.menu {
        plugins.push(menu());
    }
    if let Some(configure) = parts.configurable {
        plugins.push(configure(columns));
    }
    // Before reordering, which keeps some presses to itself.
    if let Some(open) = parts.open.filter(|_| core.opens) {
        plugins.push(open());
    }
    if let Some(reorder) = reorder {
        plugins.push(reorder(tree));
    }
    if let Some((rows, plugin)) = parts.max_rows {
        plugins.push(plugin(rows));
    }
    plugins.push(Box::new(tip::Tip::new(move || waker.update(|n| *n += 1))));

    let id = core.id.clone();
    let inner = Inner::new(core, model, parts.slots, waker);
    let node = tree.insert_widget(
        TableWidget {
            inner,
            plugins,
            clicks: Default::default(),
        },
        Default::default(),
    );
    id.set(node);
    parts.modifiers.apply(tree, node)
}

/// What the items of a table gave.
struct Made<K: 'static> {
    engine: Keyed<K>,
    cells: Box<dyn model::Cells>,
    specs: Vec<Spec>,
    has_footer: bool,
    editing: Option<fn() -> Box<dyn Plugin>>,
    hiding: Option<fn() -> Box<dyn Plugin>>,
    menu: Option<fn() -> Box<dyn Plugin>>,
    search: Option<Box<dyn Plugin>>,
    tone: Option<tone::Paint>,
    marks: Marks,
}

/// The rest of [`Table::build`], once for each key type.
#[inline(never)]
fn finish<K: Clone + Eq + Hash + 'static>(
    tree: &mut UiTree,
    modifiers: sagui_core::tree::Modifiers,
    plain: Plain<K>,
    made: Made<K>,
) -> NodeId {
    let engine = made.engine;
    let picks: Box<dyn picks::Picks<K>> = match plain.matching {
        Some(matching) => matching(),
        None => {
            // Check boxes need somewhere to keep several rows.
            let has_check = made.specs.iter().any(|s| s.kind == Kind::Check);
            let multi = plain.multi.or_else(|| {
                (has_check && plain.single.is_none())
                    .then(|| Selection::Several(Box::new(signal(HashSet::new()).bind())))
            });
            Box::new(picks::Chosen::new(plain.single, multi, || signal(None)))
        }
    };
    // Once the search is in place: counting asks what matches.
    if let Some((count, watch)) = plain.shown {
        watch(engine.clone(), count);
    }
    let parts = Parts {
        modifiers,
        search: made.search,
        specs: made.specs,
        state: plain.state,
        has_footer: made.has_footer,
        editing: made.editing,
        hiding: made.hiding,
        copy: plain.copy,
        copy_headers: plain.copy_headers,
        menu: made.menu,
        configurable: plain.configurable,
        scroll: plain.scroll,
        arrivals: plain.arrivals,
        follow_end: plain.follow_end,
        cell_navigation: plain.cell_navigation,
        row_lines: plain.row_lines,
        row_height: plain.row_height,
        slots: plain.slots,
        marks: made.marks,
        open: plain.open,
        max_rows: plain.max_rows,
        tone: made.tone,
        frameless: plain.frameless,
        header_style: plain.header_style,
        cell_padding: plain.cell_padding,
        edge_padding: plain.edge_padding,
        corners: plain.corners,
    };
    let model = model::Items::new(engine.clone(), picks, made.cells, plain.on_activate);
    let any_view = plain.reorder_any_view;
    let mut reorder = plain.reorder.map(|make| {
        let engine = engine.clone();
        let mut make = Some(make);
        move |tree: &mut UiTree| {
            let make = make.take().expect("plugins are built once");
            make(tree, engine.clone(), any_view)
        }
    });
    assemble(
        tree,
        parts,
        Box::new(model),
        &|| engine.start(),
        reorder.as_mut().map(|make| make as &mut MakeReorder<'_>),
    )
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> View for Table<T, K> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let make = move |tree: &mut UiTree| {
            assert!(
                !self.columns.is_empty(),
                "table() needs at least one column"
            );
            if self.detail.is_some() {
                self.columns.insert(0, Column::expander());
            }
            let mut specs = Vec::with_capacity(self.columns.len());
            let mut data: Vec<Data<T>> = Vec::with_capacity(self.columns.len());
            let mut editing = None;
            let mut hiding = None;
            for column in self.columns {
                editing = editing.or(column.editing);
                hiding = hiding.or(column.hiding);
                specs.push(column.spec);
                data.push(column.data);
            }
            let has_footer = data.iter().any(|d| d.footer.is_some());
            let name_column = specs.iter().zip(&data).position(|(spec, d)| {
                spec.kind == Kind::Data && !matches!(d.value, column::Value::View(_, None))
            });

            let engine = (self.engine)();
            engine.set_filter(self.filter);
            engine.set_disabled(self.disabled_rows);
            engine.set_group(self.group);
            if let Some(immutable) = self.immutable {
                immutable(&engine);
            }
            let (row_menu, menu) = self.row_menu.unzip();
            let marks = model::plain_marks();
            localize(tree, &marks);
            let search = self.search.map(|make| {
                let columns = data.iter().filter_map(Data::searched).collect();
                make(engine.clone(), columns, marks.clone())
            });
            let made = Made {
                engine: Keyed::clone(&engine),
                tone: self.tone.map(|make| make(engine.clone())),
                cells: Box::new(model::Typed {
                    engine,
                    columns: data,
                    label: self.label,
                    name_column,
                    height: self.height,
                    detail: self.detail,
                    row_menu,
                    marks: marks.clone(),
                }),
                specs,
                has_footer,
                editing,
                hiding,
                menu,
                search,
                marks,
            };
            finish(tree, self.modifiers, self.plain, made)
        };
        crate::mount_out_of_line(tree, Box::new(make))
    }
}
