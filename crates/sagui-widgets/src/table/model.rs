//! The only part of the table that knows the item and key types. The widget
//! works with row numbers and row tokens through [`Model`], so its layout,
//! painting and input code exists once in a program. [`Items`] needs only the
//! keys; what reads an item is in [`Typed`], behind [`Cells`].
use super::column::{Data, Marks, Value};
use super::edit::CellEditor;
use super::picks::Picks;
use crate::CheckState;
use crate::MenuItem;
use crate::engine::{Engine, Keyed, Row, Sort, SortBy, Sorter, Status};
use crate::scroll::RowKey;
use rustc_hash::FxHashMap;
use sagui_core::{
    id::NodeId,
    tree::{TreeLayoutCx, View},
};
use std::{cell::RefCell, hash::Hash, rc::Rc};

/// A mounted cell or detail view and how to tell it that its item changed.
pub(crate) struct Mounted {
    pub node: NodeId,
    pub touch: Box<dyn Fn()>,
}

/// What [`Model::sync`] found.
pub(crate) struct Synced {
    pub revision: u64,
    pub rows: usize,
    pub total: Option<usize>,
    pub status: Status,
    pub has_more: bool,
    /// Tokens of rows that left the source.
    pub removed: Vec<u64>,
    /// Surviving items may have new content.
    pub updated: bool,
}

/// Rows by their position on screen. A token names a key for as long as the
/// source has it.
pub(crate) trait Model {
    /// Reads the source, tracked.
    fn sync(&mut self) -> Synced;
    /// `None` for a row that is not loaded.
    fn token(&self, row: usize) -> Option<u64>;
    fn row_of(&self, token: u64) -> Option<usize>;
    /// How many rows are at or before the row's, shown or not.
    fn through(&self, token: u64) -> Option<usize>;
    fn enabled(&self, row: usize) -> bool;
    fn cell(&self, row: usize, column: usize) -> Option<String>;
    /// What the row is called.
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    fn name(&self, row: usize) -> Option<String>;
    fn has_row_heights(&self) -> bool;
    fn row_height(&self, row: usize) -> Option<f64>;
    fn mount_cell(&self, cx: &mut TreeLayoutCx<'_>, row: usize, column: usize) -> Option<Mounted>;
    fn mount_detail(&self, cx: &mut TreeLayoutCx<'_>, row: usize) -> Option<Mounted>;

    fn multiple(&self) -> bool;
    fn selected(&self, row: usize) -> bool;
    fn choose(&mut self, row: usize, toggle: bool, range: bool);
    /// Adds or removes one row, keeping the others.
    fn toggle(&mut self, row: usize);
    fn select_all(&mut self);
    /// Returns whether there was something to clear.
    fn clear_selection(&mut self) -> bool;
    fn header_check(&self) -> CheckState;

    /// Whether there is something to order by. `asked` is `.sortable(true)`,
    /// enough for a remote source.
    fn sortable(&self, column: usize, asked: bool) -> bool;
    fn set_sort(&mut self, sort: &[(usize, bool)], ids: &[String]);
    /// Over every filtered row, or over those of one group.
    fn footer(&self, column: usize, rows: Option<std::ops::Range<usize>>) -> Option<String>;
    fn groups(&self) -> Vec<(usize, Rc<str>)>;
    fn find_key(&self, key: RowKey<'_>) -> Option<usize>;
    fn activate(&self, row: usize);
    fn has_activate(&self) -> bool;

    fn menu(&self, row: usize) -> Vec<MenuItem>;
    fn editable(&self, column: usize) -> bool;
    fn editor(&self, row: usize, column: usize) -> Option<CellEditor>;

    fn ensure_range(&self, range: std::ops::Range<usize>);
    fn load_more(&self);
    fn retry(&self);
}

#[derive(Default)]
struct Tokens<K> {
    by_key: FxHashMap<K, u64>,
    keys: FxHashMap<u64, K>,
    last: u64,
}

pub(crate) type Menu<T> = Rc<dyn Fn(&T) -> Vec<MenuItem>>;
pub(crate) type RowHeight<T> = Rc<dyn Fn(&T) -> f64>;
pub(crate) type Detail<T> = Rc<dyn Fn(Row<T>) -> sagui_core::tree::AnyView>;

/// What reads the items: once for each item type.
pub(crate) struct Typed<T: 'static, K: 'static> {
    pub engine: Engine<T, K>,
    /// By declared column, like the widget's specs.
    pub columns: Vec<Data<T>>,
    pub label: Option<super::column::Text<T>>,
    /// The column that names a row when there is no label.
    pub name_column: Option<usize>,
    pub height: Option<RowHeight<T>>,
    pub detail: Option<Detail<T>>,
    pub row_menu: Option<Menu<T>>,
    /// The separators of the language, shared with the widget.
    pub marks: Rc<std::cell::Cell<Marks>>,
}

/// The methods of [`Model`] that read items, which it passes on.
pub(crate) trait Cells {
    fn cell(&self, row: usize, column: usize) -> Option<String>;
    fn name(&self, row: usize) -> Option<String>;
    fn has_row_heights(&self) -> bool;
    fn row_height(&self, row: usize) -> Option<f64>;
    fn mount_cell(&self, cx: &mut TreeLayoutCx<'_>, row: usize, column: usize) -> Option<Mounted>;
    fn mount_detail(&self, cx: &mut TreeLayoutCx<'_>, row: usize) -> Option<Mounted>;
    fn sortable(&self, column: usize, asked: bool) -> bool;
    fn set_sort(&mut self, sort: &[(usize, bool)], ids: &[String]);
    fn footer(&self, column: usize, rows: Option<std::ops::Range<usize>>) -> Option<String>;
    fn menu(&self, row: usize) -> Vec<MenuItem>;
    fn editable(&self, column: usize) -> bool;
    fn editor(&self, row: usize, column: usize) -> Option<CellEditor>;
}

/// The separators before the language is known.
pub(crate) fn plain_marks() -> Rc<std::cell::Cell<Marks>> {
    Rc::new(std::cell::Cell::new(Marks {
        decimal: '.',
        group: ',',
        date_order: sagui_core::localization::DateOrder::MonthDayYear,
        date_separator: '/',
    }))
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Typed<T, K> {
    /// A row view that reads the key's item, with a way to refresh it.
    fn mount(
        &self,
        cx: &mut TreeLayoutCx<'_>,
        row: usize,
        build: &Rc<dyn Fn(Row<T>) -> sagui_core::tree::AnyView>,
    ) -> Option<Mounted> {
        let key = self.engine.key(row)?;
        let mut handle = None;
        let node = cx.mount_child(|| {
            let row = self.engine.row(key);
            handle = Some(row);
            Deferred(build.clone(), row)
        });
        let handle = handle?;
        Some(Mounted {
            node,
            touch: Box::new(move || handle.touch()),
        })
    }
}

pub(crate) struct Items<K: 'static> {
    engine: Keyed<K>,
    picks: Box<dyn Picks<K>>,
    cells: Box<dyn Cells>,
    on_activate: Option<Rc<dyn Fn(K)>>,
    tokens: RefCell<Tokens<K>>,
}

impl<K: Clone + Eq + Hash + 'static> Items<K> {
    pub fn new(
        engine: Keyed<K>,
        picks: Box<dyn Picks<K>>,
        cells: Box<dyn Cells>,
        on_activate: Option<Rc<dyn Fn(K)>>,
    ) -> Self {
        Self {
            engine,
            picks,
            cells,
            on_activate,
            tokens: RefCell::new(Tokens {
                by_key: FxHashMap::default(),
                keys: FxHashMap::default(),
                last: 0,
            }),
        }
    }
}

/// Runs the builder inside the new node's scope.
struct Deferred<T: 'static>(Rc<dyn Fn(Row<T>) -> sagui_core::tree::AnyView>, Row<T>);

impl<T> View for Deferred<T> {
    fn build(self, tree: &mut sagui_core::tree::UiTree) -> NodeId {
        (self.0)(self.1).build(tree)
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Cells for Typed<T, K> {
    fn cell(&self, row: usize, column: usize) -> Option<String> {
        self.engine.with(|rows| {
            let item = rows.item(row)?;
            Some(self.columns.get(column)?.text(item, self.marks.get()))
        })
    }

    fn name(&self, row: usize) -> Option<String> {
        self.engine.with(|rows| {
            let item = rows.item(row)?;
            Some(match (&self.label, self.name_column) {
                (Some(label), _) => label(item),
                (None, Some(column)) => self.columns[column].text(item, self.marks.get()),
                (None, None) => String::new(),
            })
        })
    }

    fn has_row_heights(&self) -> bool {
        self.height.is_some()
    }

    fn row_height(&self, row: usize) -> Option<f64> {
        let height = self.height.as_ref()?;
        self.engine.with(|rows| Some(height(rows.item(row)?)))
    }

    fn mount_cell(&self, cx: &mut TreeLayoutCx<'_>, row: usize, column: usize) -> Option<Mounted> {
        match &self.columns.get(column)?.value {
            Value::View(build, _) => self.mount(cx, row, build),
            _ => None,
        }
    }

    fn mount_detail(&self, cx: &mut TreeLayoutCx<'_>, row: usize) -> Option<Mounted> {
        self.mount(cx, row, self.detail.as_ref()?)
    }

    fn sortable(&self, column: usize, asked: bool) -> bool {
        self.columns.get(column).is_some_and(|c| {
            c.compare.is_some() || c.sort_value().is_some() || asked && self.engine.is_remote()
        })
    }

    fn set_sort(&mut self, sort: &[(usize, bool)], ids: &[String]) {
        let sorters = sort
            .iter()
            .zip(ids)
            .filter_map(|(&(column, descending), id)| {
                let column = self.columns.get(column)?;
                let by = match (&column.compare, column.sort_value()) {
                    (Some(compare), _) => SortBy::Compare(compare.clone()),
                    (None, Some(value)) => SortBy::Value(value),
                    // A remote source orders the rows itself.
                    (None, None) if self.engine.is_remote() => {
                        SortBy::Compare(Rc::new(|_: &T, _: &T| std::cmp::Ordering::Equal))
                    }
                    (None, None) => return None,
                };
                Some(Sorter {
                    sort: Sort {
                        column: id.clone(),
                        descending,
                    },
                    by,
                })
            })
            .collect();
        self.engine.set_sort(sorters);
    }

    fn footer(&self, column: usize, range: Option<std::ops::Range<usize>>) -> Option<String> {
        let footer = self.columns.get(column)?.footer.as_ref()?;
        self.engine.with(|rows| {
            let range = range.unwrap_or(0..rows.len());
            Some(footer(&mut range.filter_map(|row| rows.item(row))))
        })
    }

    fn menu(&self, row: usize) -> Vec<MenuItem> {
        self.engine.with(|rows| {
            let item = rows.item(row);
            self.row_menu
                .as_ref()
                .zip(item)
                .map_or_else(Vec::new, |(menu, item)| menu(item))
        })
    }

    fn editable(&self, column: usize) -> bool {
        self.columns.get(column).is_some_and(|c| c.editor.is_some())
    }

    fn editor(&self, row: usize, column: usize) -> Option<CellEditor> {
        let editor = self.columns.get(column)?.editor.as_ref()?;
        self.engine.with(|rows| Some(editor(rows.item(row)?)))
    }
}

impl<K: Clone + Eq + Hash + 'static> Model for Items<K> {
    fn sync(&mut self) -> Synced {
        let revision = self.engine.revision();
        let picks = &mut self.picks;
        let engine = &self.engine;
        if !engine.is_remote() {
            engine.with_keys(&mut |rows| picks.prune(rows));
        }
        let changed = engine.take_changes();
        let tokens = self.tokens.get_mut();
        let removed = changed
            .removed
            .iter()
            .filter_map(|key| {
                let token = tokens.by_key.remove(key)?;
                tokens.keys.remove(&token);
                Some(token)
            })
            .collect();
        Synced {
            revision,
            rows: engine.len(),
            total: engine.total(),
            status: engine.status(),
            has_more: engine.has_more(),
            removed,
            updated: changed.updated,
        }
    }

    fn through(&self, token: u64) -> Option<usize> {
        let tokens = self.tokens.borrow();
        self.engine.rows_through(tokens.keys.get(&token)?)
    }

    fn token(&self, row: usize) -> Option<u64> {
        self.engine.with_key(row, |key| {
            let mut tokens = self.tokens.borrow_mut();
            if let Some(&token) = tokens.by_key.get(key) {
                return token;
            }
            tokens.last += 1;
            let token = tokens.last;
            tokens.by_key.insert(key.clone(), token);
            tokens.keys.insert(token, key.clone());
            token
        })
    }

    fn row_of(&self, token: u64) -> Option<usize> {
        let tokens = self.tokens.borrow();
        let key = tokens.keys.get(&token)?;
        self.engine.position(key)
    }

    fn enabled(&self, row: usize) -> bool {
        let mut enabled = false;
        self.engine
            .with_keys(&mut |rows| enabled = rows.is_enabled(row));
        enabled
    }

    fn cell(&self, row: usize, column: usize) -> Option<String> {
        self.cells.cell(row, column)
    }

    fn name(&self, row: usize) -> Option<String> {
        self.cells.name(row)
    }

    fn has_row_heights(&self) -> bool {
        self.cells.has_row_heights()
    }

    fn row_height(&self, row: usize) -> Option<f64> {
        self.cells.row_height(row)
    }

    fn mount_cell(&self, cx: &mut TreeLayoutCx<'_>, row: usize, column: usize) -> Option<Mounted> {
        self.cells.mount_cell(cx, row, column)
    }

    fn mount_detail(&self, cx: &mut TreeLayoutCx<'_>, row: usize) -> Option<Mounted> {
        self.cells.mount_detail(cx, row)
    }

    fn multiple(&self) -> bool {
        self.picks.multiple()
    }

    fn selected(&self, row: usize) -> bool {
        self.engine
            .with_key(row, |key| self.picks.contains(key))
            .unwrap_or(false)
    }

    fn choose(&mut self, row: usize, toggle: bool, range: bool) {
        let picks = &mut self.picks;
        self.engine
            .with_keys(&mut |rows| picks.choose(rows, row, toggle, range));
    }

    fn toggle(&mut self, row: usize) {
        let picks = &mut self.picks;
        self.engine.with_keys(&mut |rows| {
            if let Some(key) = rows.key(row).filter(|_| rows.is_enabled(row)) {
                picks.toggle(rows, key.clone());
            }
        });
    }

    fn select_all(&mut self) {
        let picks = &mut self.picks;
        let remote = self.engine.is_remote();
        self.engine
            .with_keys(&mut |rows| picks.select_all(rows, remote));
    }

    fn clear_selection(&mut self) -> bool {
        self.picks.clear()
    }

    fn header_check(&self) -> CheckState {
        let mut state = CheckState::Unchecked;
        self.engine
            .with_keys(&mut |rows| state = self.picks.state(rows));
        state
    }

    fn sortable(&self, column: usize, asked: bool) -> bool {
        self.cells.sortable(column, asked)
    }

    fn set_sort(&mut self, sort: &[(usize, bool)], ids: &[String]) {
        self.cells.set_sort(sort, ids)
    }

    fn footer(&self, column: usize, range: Option<std::ops::Range<usize>>) -> Option<String> {
        self.cells.footer(column, range)
    }

    fn groups(&self) -> Vec<(usize, Rc<str>)> {
        self.engine.with_groups(<[_]>::to_vec)
    }

    fn find_key(&self, key: RowKey<'_>) -> Option<usize> {
        let key = key.get::<K>()?;
        self.engine.position(key)
    }

    fn activate(&self, row: usize) {
        // The callback may write the items, so nothing may be borrowed.
        if let (Some(activate), Some(key)) = (&self.on_activate, self.engine.key(row)) {
            activate(key);
        }
    }

    fn has_activate(&self) -> bool {
        self.on_activate.is_some()
    }

    fn menu(&self, row: usize) -> Vec<MenuItem> {
        self.cells.menu(row)
    }

    fn editable(&self, column: usize) -> bool {
        self.cells.editable(column)
    }

    fn editor(&self, row: usize, column: usize) -> Option<CellEditor> {
        self.cells.editor(row, column)
    }

    fn ensure_range(&self, range: std::ops::Range<usize>) {
        self.engine.ensure_range(range);
    }

    fn load_more(&self) {
        self.engine.load_more();
    }

    fn retry(&self) {
        self.engine.retry();
    }
}
