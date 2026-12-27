//! The one implementation of keyed items, visible order, filtering, sorting,
//! selection and navigation behind the data widgets.
//!
//! Three memos keep the work proportional to what changed: keys follow the
//! source, sorting follows keys and sort values, and the visible rows follow
//! both plus the filter. Selecting an item touches none of them.
//!
//! It is compiled once, whatever items and keys an application has: both are
//! held without their type, see [`item`] and [`key`]. A [`Keyed`] handle knows
//! the keys, and an [`Engine`] can read the items too.

mod diff;
mod immutable;
mod item;
mod key;
mod navigation;
mod order;
mod remote;
mod row;
mod selection;
pub(crate) mod source;
#[cfg(test)]
mod tests;

pub(crate) use diff::Changed;
pub(crate) use item::{AnyItem, Items, Read, reader, typed};
pub(crate) use key::{AnyKey, KeyOf, Names, named, numbered};
pub(crate) use navigation::{Move, TypeAhead, step};
pub(crate) use order::{Compare, Headings, SortColumns, SortValue, Sorter, comparer, hide};
pub(crate) use remote::{Control, Delivery, Driver, Status, request};
pub use remote::{Query, Remote, Reply, Sort, remote};
pub use row::Row;
pub(crate) use row::{AnyRow, ReadRow};
pub use selection::SelectedKeys;
pub(crate) use selection::{Many, Selection, Selector, Several, several, single, unbound};
pub use source::IntoSource;
pub(crate) use source::Source;

use crate::{
    repeated::{Made, Told},
    scroll::RowKey,
};
use diff::Keys;
pub(crate) use diff::Page;
use key::Repeats;
use order::{Sorted, Visible};
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::{
    id::{NodeId, SignalId},
    reactive::{self, Effect, Memo, RwSignal, signal},
    tree::{AnyView, TreeLayoutCx},
};
use source::{Kind, Local};
use std::{cell::RefCell, hash::Hash, rc::Rc};

pub(crate) type Predicate = Read<bool>;
/// Gets the item and the search text in lower case.
pub(crate) type Matcher = RcFn<dyn Fn(&AnyItem, &str) -> bool>;
/// Leaves rows of the sorted ones out, given the groups. The last argument says
/// which rows are not loaded yet.
type Fold = RcFn<dyn Fn(Vec<u32>, Headings, &dyn Fn(u32) -> bool) -> (Vec<u32>, Headings)>;

/// The functions that group local rows, and rows that keep their order.
#[derive(Clone, Copy)]
struct GroupBy {
    local: fn(Vec<u32>, &dyn Fn(usize) -> String) -> order::Grouped,
    remote: fn(usize, &dyn Fn(usize) -> Option<String>) -> Headings,
}

/// Grouping, and the functions that do it. Only [`Grouping::new`] names them, so
/// that an application without groups links neither.
pub(crate) struct Grouping {
    label: Read<String>,
    by: GroupBy,
}

impl Grouping {
    /// Call where grouping is asked for, not where a widget is built.
    pub fn new(label: Read<String>) -> Self {
        Self {
            label,
            by: GroupBy {
                local: order::group,
                remote: order::headings,
            },
        }
    }
}

/// What the application says about the items when it makes a widget.
#[derive(Default)]
pub(crate) struct Rules {
    /// For what debug builds say of repeated keys.
    pub made: Made,
    /// Hides local items it rejects. Signals it reads are tracked. A remote
    /// source is never filtered.
    pub filter: Option<Predicate>,
    pub disabled: Option<Predicate>,
    /// Puts rows with the same label together. Remote rows keep their order and
    /// get a heading wherever the label changes.
    pub group: Option<Grouping>,
    /// How [`Keyed::set_text`] matches local items.
    pub matcher: Option<Matcher>,
    /// What [`Keyed::set_sort`] sorts by. An application that sorts nothing
    /// links none of the sort.
    pub columns: Option<Rc<dyn SortItems>>,
}

enum Backend {
    Local(Local),
    Remote(Box<dyn Driver>),
}

/// Which rules there are, for the code that knows no items.
#[derive(Default, Clone, Copy)]
struct Asked {
    filters: bool,
    searches: bool,
    group: Option<GroupBy>,
}

impl Asked {
    fn of(rules: &Rules) -> Self {
        Self {
            filters: rules.filter.is_some(),
            searches: rules.matcher.is_some(),
            group: rules.group.as_ref().map(|group| group.by),
        }
    }
}

/// The part of the engine's state that knows nothing of items or keys.
#[derive(Default)]
struct View {
    /// The signal of a local source. `None` for a remote one.
    local: Option<SignalId>,
    sorted: Sorted,
    visible: Visible,
    text: String,
    asked: Asked,
    /// A longer text only removes matches, see [`Keyed::set_narrowing`].
    narrows: bool,
    /// The last text searched and the slots it matched, while nothing else that
    /// decides the matches has changed.
    matched: Option<(String, Vec<u32>)>,
    /// The rows the filter and the search left, those of closed groups
    /// included.
    matching: usize,
    sorters: Vec<Sorter>,
    /// The sorters changed, which forces a sort.
    resort: bool,
    /// When the local source was last read, once it was.
    source_epoch: Option<u64>,
}

impl View {
    /// Whether the local source was written since it was last read.
    fn read_source(&mut self, id: SignalId) -> bool {
        // Filter and sort inputs do not reach the key memo, so it runs for
        // writes to the source (and to signals the key function reads).
        let source = std::iter::once(id).collect();
        let written = self
            .source_epoch
            .is_some_and(|read| reactive::dependencies_changed_since(&source, read));
        self.source_epoch = Some(reactive::current_epoch());
        written
    }

    /// Takes the new screen order and returns whether rows moved.
    fn show(&mut self, rows: Vec<u32>, groups: Vec<(usize, Rc<str>)>, slots: usize) -> bool {
        let moved = !self.visible.rows.is_empty() && self.visible.rows != rows;
        self.visible.set(rows, slots);
        self.visible.groups = groups;
        moved
    }

    /// The text to search for, empty for no search.
    fn search(&self) -> &str {
        if self.asked.searches { &self.text } else { "" }
    }

    /// The slots the filter and the search leave, in screen order.
    fn filter(&mut self, items: &Reading<'_>) -> Vec<u32> {
        let text = self.search();
        let searches = !text.is_empty();
        // A filter reads what it likes, so it always sees every item.
        let narrows = self.narrows && !self.asked.filters && searches;
        let rows = if !self.asked.filters && !searches {
            self.sorted.rows.clone()
        } else {
            let from = match &self.matched {
                Some((text, rows)) if narrows && self.text.starts_with(text.as_str()) => rows,
                _ => &self.sorted.rows,
            };
            let mut rows = from.clone();
            rows.retain(|&slot| items.keep(slot as usize, text));
            rows
        };
        self.matched = narrows.then(|| (self.text.clone(), rows.clone()));
        rows
    }

    /// Whether no sort and no grouping was asked for.
    fn plain(&self) -> bool {
        self.sorters.is_empty() && self.asked.group.is_none()
    }
}

/// The part of the engine's state that knows keys but no items.
struct Core {
    items: Rc<Data>,
    keys: Keys,
    view: View,
    changed: diff::Changed,
    /// The keys removed as last told by [`Keyed::take_changes`].
    gone: Vec<AnyKey>,
    told: Told,
    /// Which keys the widget still needs when no item has them.
    held: Option<RcFn<dyn Fn(AnyKey) -> bool>>,
    /// Closed groups, see [`Keyed::set_fold`].
    fold: Option<Fold>,
    /// With rows that never change, the answers already given.
    kept: Option<Box<dyn immutable::Kept>>,
}

/// The items, and what the application said about them.
struct Data {
    backend: Backend,
    key: Rc<dyn KeyOf>,
    rules: RefCell<Rules>,
}

/// Sorts the items. See [`Rules::columns`].
pub(crate) trait SortItems {
    /// Brings `sorted` in the order of `by` and returns whether it changed.
    fn sort(&self, items: &dyn Items, by: &[Sorter], sorted: &mut Sorted, force: bool) -> bool;
}

/// What the memos ask of the keyed state.
trait Model {
    /// Reads the source or places delivered pages, tracked. Returns whether
    /// the keys changed.
    fn take(&mut self) -> bool;
    /// Returns whether the sorted order changed.
    fn sort(&mut self) -> bool;
    fn show(&mut self);
}

/// What the key memo reports: every change of the source, and whether the keys
/// were among it.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    content: u64,
    keys: u64,
}

/// The signals of one engine: two the engine writes, two memos it reads.
#[derive(Clone, Copy)]
struct Signals {
    sort_input: RwSignal<u64>,
    view_input: RwSignal<u64>,
    keys: Memo<Stamp>,
    view: Memo<u64>,
}

/// Makes the memos of an engine. Call inside the view that owns them.
fn connect(model: Rc<RefCell<dyn Model>>) -> Signals {
    let sort_input = signal(0);
    let view_input = signal(0);
    let keys = {
        let model = model.clone();
        let mut stamp = Stamp {
            content: 0,
            keys: 0,
        };
        Memo::new(move || {
            stamp.content += 1;
            stamp.keys += u64::from(model.borrow_mut().take());
            stamp
        })
    };
    let sorted = {
        let model = model.clone();
        let mut revision = 0u64;
        Memo::new(move || {
            let _ = sort_input.get();
            let _ = keys.get();
            if model.borrow_mut().sort() {
                revision += 1;
            }
            revision
        })
    };
    let view = {
        let mut revision = 0u64;
        Memo::new(move || {
            let _ = view_input.get();
            let _ = keys.get();
            let _ = sorted.get();
            model.borrow_mut().show();
            revision += 1;
            revision
        })
    };
    Signals {
        sort_input,
        view_input,
        keys,
        view,
    }
}

/// The signal of `.shown_into(..)` and what writes it.
pub(crate) type ShownInto = (RwSignal<usize>, fn(Keyed, RwSignal<usize>));

/// Keeps `count` at the number of rows that match. Only `.shown_into(..)`
/// links this.
pub(crate) fn count_into(rows: Keyed, count: RwSignal<usize>) {
    Effect::new(move || {
        let matching = rows.matching();
        reactive::untracked(|| count.set_if_changed(matching));
    });
}

/// Tells a memo that an input it cannot see changed.
fn bump(input: RwSignal<u64>) {
    input.update(|n| *n += 1);
}

/// The rows of an engine as far as their keys go. Every [`Engine`] is one.
pub(crate) struct Keyed {
    /// Of a remote source.
    control: Option<Rc<dyn Control>>,
    core: Rc<RefCell<Core>>,
    signals: Signals,
}

/// Another handle to the same rows.
impl Clone for Keyed {
    fn clone(&self) -> Self {
        Self {
            control: self.control.clone(),
            core: self.core.clone(),
            signals: self.signals,
        }
    }
}

/// The rows of a widget and their items.
pub(crate) struct Engine {
    keyed: Keyed,
    items: Rc<Data>,
}

/// Another handle to the same rows.
impl Clone for Engine {
    fn clone(&self) -> Self {
        Self {
            keyed: self.keyed.clone(),
            items: self.items.clone(),
        }
    }
}

impl std::ops::Deref for Engine {
    type Target = Keyed;

    fn deref(&self) -> &Keyed {
        &self.keyed
    }
}

impl Engine {
    /// Create inside a mounted view, which owns the engine's memos. Set the
    /// initial sort, then call [`Keyed::start`].
    pub fn new<T: 'static>(source: impl IntoSource<T>, key: Rc<dyn KeyOf>, rules: Rules) -> Self {
        Self::over(source.into_source().0, key, rules)
    }

    /// [`new`](Self::new), once for all item types.
    #[inline(never)]
    pub fn over(source: Kind, key: Rc<dyn KeyOf>, rules: Rules) -> Self {
        let (backend, id, control) = match source {
            Kind::Local(local) => {
                let id = local.id;
                (Backend::Local(local), Some(id), None)
            }
            Kind::Remote(connect) => {
                let driver = connect();
                let control = driver.control();
                (Backend::Remote(driver), None, Some(control))
            }
        };
        let asked = Asked::of(&rules);
        let items = Rc::new(Data {
            backend,
            key,
            rules: RefCell::new(rules),
        });
        Self {
            keyed: Keyed::new(control, items.clone(), id, asked),
            items,
        }
    }

    /// Reads the current rows. Tracked, like a signal. Do not call back into the
    /// engine from `f`.
    pub fn with(&self, f: &mut dyn FnMut(Rows<'_>)) {
        let _ = self.signals.view.get();
        let core = self.core.borrow();
        self.items.read(&mut |items| f(Rows { core: &core, items }));
    }

    /// Gives the item in a slot to `f`, if there is one.
    fn at(&self, slot: Option<usize>, f: &mut dyn FnMut(&AnyItem)) {
        let Some(slot) = slot else { return };
        self.items.read(&mut |items| {
            if let Some(item) = items.at(slot) {
                f(item);
            }
        });
    }

    /// Gives the item of a row on screen to `f`, if it is loaded. Tracked. Do
    /// not call back into the engine from `f`.
    pub fn item(&self, row: usize, f: &mut dyn FnMut(&AnyItem)) {
        self.at(self.keyed.slot(row), f);
    }

    /// [`item`](Self::item) for a key, shown or not.
    pub fn item_of(&self, key: AnyKey, f: &mut dyn FnMut(&AnyItem)) {
        self.at(self.keyed.slot_of(key), f);
    }

    /// Gives `f` the items while they are read, and the slots of the rows on
    /// screen. Tracked. Do not call back into the engine from `f`.
    pub fn read_slots(&self, f: &mut dyn FnMut(&dyn Items, &[u32])) {
        self.with(&mut |rows| f(rows.items, &rows.core.view.visible.rows));
    }

    /// Where the row with a key given from outside is.
    pub fn find(&self, key: RowKey<'_>) -> Option<usize> {
        self.position(self.items.key.find(key)?)
    }

    /// What reads the item with this key, for a [`Row`].
    pub fn reads(&self, key: AnyKey) -> ReadRow {
        let engine = self.clone();
        RcFn::new(Rc::new(move |read| engine.item_of(key, read)))
    }
}

impl Keyed {
    #[inline(never)]
    fn new(
        control: Option<Rc<dyn Control>>,
        items: Rc<Data>,
        local: Option<SignalId>,
        asked: Asked,
    ) -> Self {
        let core = Rc::new(RefCell::new(Core {
            items,
            keys: Keys::default(),
            view: View {
                local,
                ..View::default()
            },
            changed: Default::default(),
            gone: Vec::new(),
            told: Told::default(),
            held: None,
            fold: None,
            kept: None,
        }));
        let signals = connect(core.clone());
        // The memos have run once by now. The filter is not asked for that, as
        // the sort and the search text are still to come.
        core.borrow_mut().view.asked = asked;
        bump(signals.view_input);
        Self {
            control,
            core,
            signals,
        }
    }

    /// The application promises that a key never names other content, so what
    /// the filter and the search said about it holds until a signal they read
    /// changes, and rows that stay are not read again.
    pub fn set_immutable(&self) {
        self.core.borrow_mut().kept = Some(immutable::memory());
        bump(self.signals.view_input);
    }

    /// Says that the matcher looks for the text inside the item's, so that a
    /// text extending the last one only has to look at what that one matched.
    /// Not true of a rule in general.
    pub fn set_narrowing(&self) {
        self.core.borrow_mut().view.narrows = true;
    }

    /// For a widget that needs keys no item has any more, to give them back to the
    /// application. By default they are forgotten.
    pub fn hold_keys(&self, held: RcFn<dyn Fn(AnyKey) -> bool>) {
        self.core.borrow_mut().held = Some(held);
    }

    /// Orders by the first entry, then the next ones. Empty restores source
    /// order.
    pub fn set_sort(&self, sorters: Vec<Sorter>) {
        let query = self
            .is_remote()
            .then(|| sorters.iter().map(|s| s.sort.clone()).collect());
        {
            let view = &mut self.core.borrow_mut().view;
            view.sorters = sorters;
            view.resort = true;
        }
        match (&self.control, query) {
            (Some(control), Some(query)) => control.set_sort(query),
            _ => bump(self.signals.sort_input),
        }
    }

    /// Begins loading a remote source. Does nothing for local items.
    pub fn start(&self) {
        if let Some(control) = &self.control {
            control.start(false);
        }
    }

    /// [`start`](Self::start) for rows that are not on screen yet: a remote
    /// source is asked at the first [`want`](Self::want), unless it preloads.
    pub fn start_lazy(&self) {
        if let Some(control) = &self.control {
            control.start(true);
        }
    }

    /// The rows of a lazy engine are about to be shown. `now` sends text that
    /// is still waiting for typing to pause.
    pub fn want(&self, now: bool) {
        if let Some(control) = &self.control {
            control.want(now);
        }
    }

    /// Forgets search text a remote source was not sent yet.
    pub fn cancel_text(&self) {
        if let Some(control) = &self.control {
            control.cancel_text();
        }
    }

    /// Whether the rows on screen are the source's, all of them and in its order:
    /// local, unsorted, ungrouped and with nothing filtered out. Tracked.
    pub fn in_source_order(&self) -> bool {
        let _ = self.signals.view.get();
        let core = self.core.borrow();
        !self.is_remote()
            && core.view.plain()
            && core.view.visible.rows.len() == core.keys.by_key.len()
    }

    pub fn is_remote(&self) -> bool {
        self.control.is_some()
    }

    /// The rows the filter and the search leave, those of closed groups
    /// included. Tracked.
    pub fn matching(&self) -> usize {
        self.peek(|core| core.view.matching)
    }

    /// Asks about every row again, after something outside signals changed
    /// what matches.
    pub fn forget_matches(&self) {
        if let Some(kept) = &mut self.core.borrow_mut().kept {
            kept.reset();
        }
        bump(self.signals.view_input);
    }

    /// How many rows on screen are at or before the key's. With the source
    /// order kept, a row the filter hides still says where it was.
    pub fn rows_through(&self, key: AnyKey) -> Option<usize> {
        self.peek(|core| {
            let slot = *core.keys.by_key.get(&key)?;
            let visible = &core.view.visible;
            if core.view.plain() {
                Some(visible.rows.partition_point(|&row| row <= slot))
            } else {
                Some(visible.row_of(slot as usize)? + 1)
            }
        })
    }

    /// For `RowViews::held`: the first of `keys` still here, and its row, or
    /// with `newest` how many rows are at or before it.
    pub fn held(&self, keys: &[Option<AnyKey>], newest: bool) -> Option<(usize, usize)> {
        keys.iter().enumerate().find_map(|(nth, key)| {
            let key = (*key)?;
            let at = if newest {
                self.rows_through(key)
            } else {
                self.position(key)
            };
            Some((nth, at?))
        })
    }

    /// The signal behind a local source, to tell whether it was written since a
    /// request was made. `None` for a remote source.
    pub fn source_id(&self) -> Option<SignalId> {
        self.core.borrow().view.local
    }

    /// Changes whenever the rows, their content or the loading state do. Reading
    /// it subscribes the caller.
    pub fn revision(&self) -> u64 {
        self.signals.view.get()
    }

    /// What the keys alone answer. Tracked, like [`Engine::with`].
    fn peek<R>(&self, f: impl FnOnce(&Core) -> R) -> R {
        let _ = self.signals.view.get();
        f(&self.core.borrow())
    }

    /// How many rows are on screen.
    pub(crate) fn len(&self) -> usize {
        self.peek(|core| core.view.visible.rows.len())
    }

    /// Where the item of the row on screen is. Tracked.
    fn slot(&self, row: usize) -> Option<usize> {
        self.peek(|core| core.view.visible.slot(row))
    }

    /// Where the item with this key is, shown or not. Tracked.
    fn slot_of(&self, key: AnyKey) -> Option<usize> {
        self.peek(|core| core.keys.by_key.get(&key).map(|&slot| slot as usize))
    }

    /// The key of the row on screen.
    pub(crate) fn key(&self, row: usize) -> Option<AnyKey> {
        self.peek(|core| {
            let &slot = core.view.visible.rows.get(row)?;
            *core.keys.slots.get(slot as usize)?
        })
    }

    /// What stands for the key of a row, which rows with the same key share.
    pub(crate) fn shared(&self, key: AnyKey) -> AnyKey {
        self.core.borrow().items.key.repeats().key(key)
    }

    /// Whether another row has the key of this one.
    pub(crate) fn repeated(&self, row: usize) -> bool {
        self.peek(|core| {
            let repeats = core.items.key.repeats();
            let slot = core.view.visible.slot(row);
            let key = slot.and_then(|slot| core.keys.slots[slot]);
            !repeats.is_empty() && key.is_some_and(|key| repeats.has(key, &core.keys.by_key))
        })
    }

    /// Where the key is on screen. `None` when it is filtered out or unknown.
    pub(crate) fn position(&self, key: AnyKey) -> Option<usize> {
        self.peek(|core| {
            let &slot = core.keys.by_key.get(&key)?;
            core.view.visible.row_of(slot as usize)
        })
    }

    /// Whether the source has the key, shown or not.
    pub(crate) fn contains(&self, key: AnyKey) -> bool {
        self.peek(|core| core.keys.by_key.contains_key(&key))
    }

    /// Reads the first row and label of each group.
    pub(crate) fn with_groups<R>(&self, f: impl FnOnce(&[(usize, Rc<str>)]) -> R) -> R {
        self.peek(|core| f(&core.view.visible.groups))
    }

    /// The rows by their keys. Tracked. Do not call back into the engine from
    /// `f`.
    pub(crate) fn with_keys(&self, f: &mut dyn FnMut(&RowKeys<'_>)) {
        let _ = self.signals.view.get();
        let core = self.core.borrow();
        core.items.ask(&mut |items| {
            f(&RowKeys {
                visible: &core.view.visible,
                keys: &core.keys,
                repeats: core.items.key.repeats(),
                items,
            });
        });
    }

    /// Drops selected keys that were deleted from a local source. A remote source
    /// never prunes, and a widget that keeps missing keys does not call this.
    pub fn prune(&self, selector: &Selector) {
        if !self.is_remote() {
            self.with_keys(&mut |rows| selector.prune_keys(rows));
        }
    }

    /// The changes since the last call.
    pub fn take_changes(&self) -> Changed {
        let _ = self.signals.view.get();
        let mut core = self.core.borrow_mut();
        let mut changed = std::mem::take(&mut core.changed);
        // A row that was replaced may have come back since.
        let core = &mut *core;
        let here = &core.keys.by_key;
        changed.removed.retain(|key| !here.contains_key(key));
        // What went before that and is still gone, nothing asks about any more.
        for key in std::mem::replace(&mut core.gone, changed.removed.clone()) {
            core.release(key);
        }
        changed
    }

    /// Forgets a key that the widget held, unless it still does or an item has it.
    pub fn release(&self, key: AnyKey) {
        self.core.borrow().release(key);
    }

    /// Leaves rows of closed groups out, keeping their headings. Call again
    /// when what is closed changes.
    pub fn set_fold(&self, fold: Option<Fold>) {
        self.core.borrow_mut().fold = fold;
        bump(self.signals.view_input);
    }

    /// The search text: filters local items, or asks a remote source again.
    pub fn set_text(&self, text: &str) {
        match &self.control {
            None => {
                let text = text.to_lowercase();
                if self.core.borrow().view.text != text {
                    self.core.borrow_mut().view.text = text;
                    bump(self.signals.view_input);
                }
            }
            Some(control) => control.set_text(text),
        }
    }

    pub fn status(&self) -> Status {
        let _ = self.signals.view.get();
        self.control
            .as_ref()
            .map_or(Status::Ready, |control| control.status())
    }

    /// Rows matching the current query, if that is known.
    pub fn total(&self) -> Option<usize> {
        let _ = self.signals.view.get();
        match &self.control {
            None => Some(self.core.borrow().view.visible.rows.len()),
            Some(control) => {
                control.total().or_else(|| {
                    // The last page told how long the list is.
                    (!control.has_more() && control.status() == Status::Ready)
                        .then(|| self.core.borrow().keys.slots.len())
                })
            }
        }
    }

    pub fn has_more(&self) -> bool {
        let _ = self.signals.keys.get();
        self.control
            .as_ref()
            .is_some_and(|control| control.has_more())
    }

    /// Asks for the next page, unless one is on its way or the last one failed.
    pub fn load_more(&self) {
        if let Some(control) = &self.control {
            control.load_more();
        }
    }

    /// Asks for whatever is missing to show these rows.
    pub fn ensure_range(&self, range: std::ops::Range<usize>) {
        let Some(control) = &self.control else {
            return;
        };
        let core = self.core.borrow();
        let range = if core.fold.is_some() {
            // The source counts the rows that are left out too.
            let slot = |row: usize| core.view.visible.rows.get(row).map(|&slot| slot as usize);
            let (Some(start), Some(end)) = (slot(range.start), slot(range.end.wrapping_sub(1)))
            else {
                return;
            };
            start..end + 1
        } else {
            range
        };
        drop(core);
        control.ensure_range(range);
    }

    pub fn retry(&self) {
        if let Some(control) = &self.control {
            control.retry();
        }
    }
}

/// Mounts a view of the item that `read` gives, made inside the view's scope,
/// with a way to refresh it.
#[inline(never)]
pub(crate) fn mount_row(
    cx: &mut TreeLayoutCx<'_>,
    read: ReadRow,
    make: &dyn Fn(AnyRow) -> AnyView,
) -> (NodeId, BoxFn<dyn Fn()>) {
    let mut handle = None;
    let node = cx.mount_child(|| {
        let row = AnyRow::new(read);
        handle = Some(row);
        make(row)
    });
    let row = handle.expect("a view is made once");
    (node, BoxFn::new(Box::new(move || row.touch())))
}

impl Data {
    fn read(&self, f: &mut dyn FnMut(&dyn Items)) {
        match &self.backend {
            Backend::Local(source) => (source.read)(f),
            Backend::Remote(driver) => driver.read(f),
        }
    }

    /// The keys of a local source, or `None` when they are still `old`.
    fn keys(&self, old: &[Option<AnyKey>]) -> Option<Vec<Option<AnyKey>>> {
        let name = &self.key;
        let repeats = name.repeats();
        // Not in the loop, as there are many rows and hardly ever a repeat.
        let shared: Option<Vec<_>> = (!repeats.is_empty())
            .then(|| old.iter().map(|key| Some(repeats.key((*key)?))).collect());
        let old = shared.as_deref().unwrap_or(old);
        let mut keys = None;
        self.read(&mut |items| {
            let items = || (0..items.count()).filter_map(|slot| items.at(slot));
            let mut rest = old.iter();
            let same = items()
                .all(|item| matches!(rest.next(), Some(Some(old)) if name.is(item, *old)))
                && rest.next().is_none();
            if !same {
                let mut new = Vec::with_capacity(old.len());
                new.extend(items().map(|item| Some(name.key(item))));
                keys = Some(new);
            }
        });
        keys
    }

    /// Places the pages a remote source delivered. Returns whether any came.
    fn deliver(&self, keys: &mut Keys, changed: &mut Changed) -> bool {
        match &self.backend {
            Backend::Local(_) => false,
            Backend::Remote(driver) => driver.deliver(&*self.key, keys, changed),
        }
    }

    fn sort(&self, by: &[Sorter], sorted: &mut Sorted, force: bool) -> bool {
        let mut moved = false;
        if let Some(columns) = &self.rules.borrow().columns {
            self.read(&mut |items| moved = columns.sort(items, by, sorted, force));
        }
        moved
    }

    /// Gives `f` the answers about single items, while they are read.
    fn ask(&self, f: &mut dyn FnMut(&Reading<'_>)) {
        let rules = &*self.rules.borrow();
        self.read(&mut |items| f(&Reading { rules, items }));
    }
}

/// Answers about the item in a slot.
struct Reading<'a> {
    rules: &'a Rules,
    items: &'a dyn Items,
}

impl Reading<'_> {
    /// Whether the filter and the search for `text`, if it is not empty, leave
    /// the item.
    fn keep(&self, slot: usize, text: &str) -> bool {
        let Some(item) = self.items.at(slot) else {
            return false;
        };
        let rules = self.rules;
        rules.filter.as_ref().is_none_or(|keep| keep(item))
            && (text.is_empty()
                || rules
                    .matcher
                    .as_ref()
                    .is_none_or(|matches| matches(item, text)))
    }

    /// Whether the row is loaded and not disabled.
    fn enabled(&self, slot: usize) -> bool {
        let off = self.rules.disabled.as_ref();
        self.items
            .at(slot)
            .is_some_and(|item| off.is_none_or(|off| !off(item)))
    }

    /// The group of a loaded row.
    fn group(&self, slot: usize) -> Option<String> {
        Some((self.rules.group.as_ref()?.label)(self.items.at(slot)?))
    }
}

impl Core {
    fn release(&self, key: AnyKey) {
        let held = self.held.as_ref().is_some_and(|held| held(key));
        if !held && !self.keys.by_key.contains_key(&key) {
            self.items.key.forget(key);
        }
    }
}

impl Model for Core {
    fn take(&mut self) -> bool {
        let Some(id) = self.view.local else {
            return self.items.deliver(&mut self.keys, &mut self.changed);
        };
        self.changed.updated |= self.view.read_source(id);
        // Any write to the items: what matched before says nothing now.
        self.view.matched = None;
        let keys = self.items.keys(&self.keys.slots);
        let changed = keys.is_some();
        if let Some(keys) = keys {
            let repeats = self.items.key.repeats();
            let same = self.keys.assign(keys, repeats, &mut self.changed);
            self.told.check(self.items.rules.borrow().made, same);
            if let Some(kept) = &mut self.kept {
                kept.forget(&self.changed.removed);
            }
        }
        if let Some(kept) = &mut self.kept {
            if self.items.key.repeats().is_empty() {
                // Rows that never change have nothing new to show, moved or not.
                self.changed.updated = false;
            } else {
                // Which of the rows with one key is the first may be another.
                kept.reset();
            }
        }
        changed
    }

    fn sort(&mut self) -> bool {
        let view = &mut self.view;
        if view.local.is_none() || view.sorters.is_empty() {
            return view.sorted.reset(self.keys.slots.len());
        }
        // New keys alone do not force a sort: the values decide.
        let force = std::mem::take(&mut view.resort);
        let moved = self.items.sort(&view.sorters, &mut view.sorted, force);
        if moved {
            view.matched = None;
        }
        moved
    }

    fn show(&mut self) {
        let (view, keys, kept) = (&mut self.view, &self.keys, &mut self.kept);
        let (mut rows, mut groups) = (Vec::new(), Vec::new());
        self.items.ask(&mut |items| {
            if view.local.is_none() {
                rows = view.sorted.rows.clone();
                if let Some(by) = view.asked.group {
                    groups = (by.remote)(rows.len(), &|row| items.group(row));
                }
                return;
            }
            rows = match kept {
                Some(kept) if view.asked.filters || !view.search().is_empty() => {
                    let text = view.search();
                    let keep = |slot: u32| items.keep(slot as usize, text);
                    let rows = &view.sorted.rows;
                    let shown = kept.select(rows, &keys.slots, text, view.narrows, &keep);
                    view.matched = None;
                    shown
                }
                _ => view.filter(items),
            };
            if let Some(by) = view.asked.group {
                let label = |slot| items.group(slot).unwrap_or_default();
                (rows, groups) = (by.local)(std::mem::take(&mut rows), &label);
            }
        });
        view.matching = rows.len();
        if let Some(fold) = self.fold.as_ref().filter(|_| !groups.is_empty()) {
            self.items.ask(&mut |items| {
                // A remote row still to come is in no group yet.
                let late = |slot: u32| items.items.at(slot as usize).is_none();
                (rows, groups) = fold(
                    std::mem::take(&mut rows),
                    std::mem::take(&mut groups),
                    &late,
                );
            });
        }
        self.changed.moved |= view.show(rows, groups, keys.slots.len());
    }
}

/// The rows as a widget sees them. Row numbers are positions on screen.
pub(crate) struct Rows<'a> {
    core: &'a Core,
    items: &'a dyn Items,
}

impl<'a> Rows<'a> {
    pub fn len(&self) -> usize {
        self.core.view.visible.rows.len()
    }

    fn slot(&self, row: usize) -> Option<usize> {
        self.core.view.visible.slot(row)
    }

    /// `None` past the end and for a row that is not loaded.
    pub fn item(&self, row: usize) -> Option<&'a AnyItem> {
        self.items.at(self.slot(row)?)
    }

    pub fn key(&self, row: usize) -> Option<AnyKey> {
        *self.core.keys.slots.get(self.slot(row)?)?
    }

    /// Where the key is on screen. `None` when it is filtered out or unknown.
    pub fn position(&self, key: AnyKey) -> Option<usize> {
        let slot = *self.core.keys.by_key.get(&key)?;
        self.core.view.visible.row_of(slot as usize)
    }

    /// Whether the source has the key, shown or not.
    pub fn contains(&self, key: AnyKey) -> bool {
        self.core.keys.by_key.contains_key(&key)
    }

    /// The item with this key, shown or not.
    pub fn item_of(&self, key: AnyKey) -> Option<&'a AnyItem> {
        self.items.at(*self.core.keys.by_key.get(&key)? as usize)
    }

    /// The first row and label of each group.
    pub fn groups(&self) -> &'a [(usize, Rc<str>)] {
        &self.core.view.visible.groups
    }
}

/// [`Rows`] as selection sees them.
pub(crate) struct RowKeys<'a> {
    visible: &'a Visible,
    keys: &'a Keys,
    repeats: &'a Repeats,
    items: &'a Reading<'a>,
}

impl RowKeys<'_> {
    pub(crate) fn len(&self) -> usize {
        self.visible.rows.len()
    }

    pub(crate) fn key(&self, row: usize) -> Option<AnyKey> {
        *self.keys.slots.get(self.visible.slot(row)?)?
    }

    pub(crate) fn position(&self, key: AnyKey) -> Option<usize> {
        self.visible.row_of(*self.keys.by_key.get(&key)? as usize)
    }

    pub(crate) fn contains(&self, key: AnyKey) -> bool {
        self.keys.by_key.contains_key(&key)
    }

    /// Loaded and not disabled: it can be highlighted and chosen.
    pub(crate) fn is_enabled(&self, row: usize) -> bool {
        self.visible
            .slot(row)
            .is_some_and(|slot| self.items.enabled(slot))
    }

    pub(crate) fn enabled_key(&self, row: usize) -> Option<AnyKey> {
        self.key(row).filter(|_| self.is_enabled(row))
    }

    /// What rows with the same key share: what is chosen counts for all of them.
    pub(crate) fn shared(&self, key: AnyKey) -> AnyKey {
        self.repeats.key(key)
    }

    /// The [shared](Self::shared) keys of these rows, without the disabled ones. A
    /// key comes once for each row that has it.
    pub(crate) fn enabled(&self, rows: std::ops::Range<usize>) -> Vec<AnyKey> {
        rows.filter_map(|row| Some(self.shared(self.enabled_key(row)?)))
            .collect()
    }
}
