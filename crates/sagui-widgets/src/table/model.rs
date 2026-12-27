//! The only part of the table that knows the item and key types. The widget
//! works with row numbers and row tokens through [`Model`], so its layout,
//! painting and input code exists once in a program. [`Items`] needs only the
//! keys; what reads an item is in [`Typed`], behind [`Cells`].
use super::column::{Marks, Readers, Value};
use super::edit::CellEditor;
use super::picks::Picks;
use crate::engine::{Engine, Keyed, Sort, Sorter, Status};
use crate::scroll::RowKey;
use crate::{BadgeTone, CheckState, MenuItem};
use sagui_core::{id::NodeId, tree::TreeLayoutCx};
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
    fn tone(&self, row: usize) -> Option<BadgeTone>;

    fn ensure_range(&self, range: std::ops::Range<usize>);
    fn load_more(&self);
    fn retry(&self);
}

#[derive(Default)]
struct Tokens<K> {
    by_key: sagui_core::map::Map<K, u64>,
    keys: sagui_core::map::Map<u64, K>,
    last: u64,
}

/// What reads the items: once for each item type.
pub(crate) struct Typed<T: 'static, K: 'static> {
    pub engine: Engine<T, K>,
    pub readers: Rc<Readers<T>>,
}

/// A question about the item of a row.
#[derive(Clone, Copy)]
pub(crate) enum Ask {
    Cell(usize),
    /// Its name, or else the text of this column.
    Name(Option<usize>),
    Height,
    Menu,
    Editor(usize),
    Tone,
}

pub(crate) enum Answer {
    Text(String),
    Height(f64),
    Menu(Vec<MenuItem>),
    Editor(CellEditor),
    Tone(BadgeTone),
}

/// What [`Model`] asks of the items. One method for the small questions, as each
/// method is compiled again for every item type.
pub(crate) trait Cells<K> {
    fn engine(&self) -> &Keyed<K>;
    fn ask(&self, row: usize, ask: Ask, marks: Marks) -> Option<Answer>;
    /// The view of a cell, or the detail view without a column.
    fn mount(&self, cx: &mut TreeLayoutCx<'_>, key: K, column: Option<usize>) -> Option<Mounted>;
    /// Over the visible rows in `range`, or all of them.
    fn footer(&self, column: usize, range: Option<std::ops::Range<usize>>) -> Option<String>;
    /// See [`Data::sorts`](super::column::Data::sorts).
    fn sorts(&self, column: usize) -> Option<bool>;
    fn has_row_heights(&self) -> bool;
    fn editable(&self, column: usize) -> bool;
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

pub(crate) struct Items<K: 'static> {
    engine: Keyed<K>,
    picks: Box<dyn Picks<K>>,
    cells: Box<dyn Cells<K>>,
    on_activate: Option<Rc<dyn Fn(K)>>,
    tokens: RefCell<Tokens<K>>,
    /// The column that names a row when there is no label.
    name_column: Option<usize>,
    /// The separators of the language, shared with the widget.
    marks: Rc<std::cell::Cell<Marks>>,
}

impl<K: Clone + Eq + Hash + 'static> Items<K> {
    pub fn new(
        engine: Keyed<K>,
        picks: Box<dyn Picks<K>>,
        cells: Box<dyn Cells<K>>,
        on_activate: Option<Rc<dyn Fn(K)>>,
        name_column: Option<usize>,
        marks: Rc<std::cell::Cell<Marks>>,
    ) -> Self {
        Self {
            engine,
            picks,
            cells,
            on_activate,
            name_column,
            marks,
            tokens: RefCell::new(Tokens {
                by_key: sagui_core::map::Map::default(),
                keys: sagui_core::map::Map::default(),
                last: 0,
            }),
        }
    }

    fn ask(&self, row: usize, ask: Ask) -> Option<Answer> {
        self.cells.ask(row, ask, self.marks.get())
    }

    fn mount(
        &self,
        cx: &mut TreeLayoutCx<'_>,
        row: usize,
        column: Option<usize>,
    ) -> Option<Mounted> {
        self.cells.mount(cx, self.engine.key(row)?, column)
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Cells<K> for Typed<T, K> {
    fn engine(&self) -> &Keyed<K> {
        &self.engine
    }

    fn ask(&self, row: usize, ask: Ask, marks: Marks) -> Option<Answer> {
        let readers = &*self.readers;
        let mut answer = None;
        self.engine.item(row, &mut |item| {
            answer = match (ask, &readers.label) {
                (Ask::Name(_), Some(label)) => Some(Answer::Text(label(item))),
                (Ask::Name(None), None) => Some(Answer::Text(String::new())),
                (Ask::Cell(column) | Ask::Name(Some(column)), _) => readers
                    .column(column)
                    .map(|column| Answer::Text(column.text(item, marks))),
                (Ask::Editor(column), _) => readers
                    .column(column)
                    .and_then(|column| column.editor.as_ref())
                    .map(|f| Answer::Editor(f(item))),
                (Ask::Height, _) => readers.height.as_ref().map(|f| Answer::Height(f(item))),
                (Ask::Menu, _) => readers.row_menu.as_ref().map(|f| Answer::Menu(f(item))),
                (Ask::Tone, _) => readers
                    .tone
                    .as_ref()
                    .and_then(|f| f(item))
                    .map(Answer::Tone),
            };
        });
        answer
    }

    fn mount(&self, cx: &mut TreeLayoutCx<'_>, key: K, column: Option<usize>) -> Option<Mounted> {
        let build = match column {
            None => self.readers.detail.as_ref()?,
            Some(column) => match &self.readers.column(column)?.value {
                Value::View(build, _) => build,
                _ => return None,
            },
        };
        let (node, touch) = self.engine.mount(cx, key, &**build);
        Some(Mounted { node, touch })
    }

    fn footer(&self, column: usize, range: Option<std::ops::Range<usize>>) -> Option<String> {
        let footer = self.readers.column(column)?.footer.as_ref()?;
        let mut text = None;
        self.engine.read_slots(&mut |items, slots| {
            let slots = range.clone().map_or(slots, |range| &slots[range]);
            text = Some(footer(items, slots));
        });
        text
    }

    fn sorts(&self, column: usize) -> Option<bool> {
        self.readers.column(column)?.sorts()
    }

    fn has_row_heights(&self) -> bool {
        self.readers.height.is_some()
    }

    fn editable(&self, column: usize) -> bool {
        let column = self.readers.column(column);
        column.is_some_and(|column| column.editor.is_some())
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
        match self.ask(row, Ask::Cell(column))? {
            Answer::Text(text) => Some(text),
            _ => None,
        }
    }

    fn name(&self, row: usize) -> Option<String> {
        match self.ask(row, Ask::Name(self.name_column))? {
            Answer::Text(text) => Some(text),
            _ => None,
        }
    }

    fn has_row_heights(&self) -> bool {
        self.cells.has_row_heights()
    }

    fn row_height(&self, row: usize) -> Option<f64> {
        match self.ask(row, Ask::Height)? {
            Answer::Height(height) => Some(height),
            _ => None,
        }
    }

    fn mount_cell(&self, cx: &mut TreeLayoutCx<'_>, row: usize, column: usize) -> Option<Mounted> {
        self.mount(cx, row, Some(column))
    }

    fn mount_detail(&self, cx: &mut TreeLayoutCx<'_>, row: usize) -> Option<Mounted> {
        self.mount(cx, row, None)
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
        self.cells.sorts(column).is_some() || asked && self.engine.is_remote()
    }

    fn set_sort(&mut self, sort: &[(usize, bool)], ids: &[String]) {
        let remote = self.engine.is_remote();
        let sorters = sort
            .iter()
            .zip(ids)
            .filter_map(|(&(column, descending), id)| {
                Some(Sorter {
                    compares: match self.cells.sorts(column) {
                        // A remote source orders the rows itself.
                        None if !remote => return None,
                        compares => compares == Some(true),
                    },
                    column,
                    sort: Sort {
                        column: id.clone(),
                        descending,
                    },
                })
            });
        self.engine.set_sort(sorters.collect());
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
        match self.ask(row, Ask::Menu) {
            Some(Answer::Menu(items)) => items,
            _ => Vec::new(),
        }
    }

    fn editable(&self, column: usize) -> bool {
        self.cells.editable(column)
    }

    fn editor(&self, row: usize, column: usize) -> Option<CellEditor> {
        match self.ask(row, Ask::Editor(column))? {
            Answer::Editor(editor) => Some(editor),
            _ => None,
        }
    }

    fn tone(&self, row: usize) -> Option<BadgeTone> {
        match self.ask(row, Ask::Tone)? {
            Answer::Tone(tone) => Some(tone),
            _ => None,
        }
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
