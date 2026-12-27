//! [`command_palette`]: find and run an application's actions from the keyboard.

use crate::chrome;
use crate::engine::{Delivery, Driver, IntoSource, Items, Read, Remote, Status, reader};
use crate::label::{IntoTextSource, TextSource};
use crate::list::{ListModel, ListPane, PaneStyle, Picker, Synced, key_id};
use crate::menu::{ItemIcon, chord_text, key_names, localized_keys};
use crate::scroll::{RowKey, ScrollHandle, scroll_handle};
use crate::select::search::{self, Editor};
use crate::status::{Retry, StatusViews};
use crate::virtual_rows::{Built, RowViews};
use rustc_hash::FxHashSet;
use sagui_core::command::{KeyChord, UiAction, action};
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, Effect, ReactiveScope, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::{TextStyle, Theme};
use sagui_core::tree::TextInputState;
use sagui_core::tree::{
    CloseReason, Cx, NodeFlags, PopupFocus, PopupHandle, PopupOptions, TreeLayoutCx, UiTree, View,
    Widget,
};
use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::ops::Range;
use std::rc::Rc;

/// Rows shown before the list scrolls.
const MAX_ROWS: usize = 8;
/// How many commands are remembered as recent.
const RECENT: usize = 8;

/// A search box over a list of the application's [`UiAction`]s, opened in the middle
/// of the window near its top.
///
/// Each entry shows the action's icon, label and shortcut, and the group it was
/// added with. Typing searches labels, groups and
/// [`keywords`](UiAction::keywords) without regard to case or accents, and
/// highlights what matched in a label. The words of a search may come in any
/// order. The best matches come first, whatever their group: a label that is the
/// text, then one that starts with it, then one with a word that starts with it,
/// then the text anywhere in a label, then in a
/// [`description`](PaletteItem::description), then in a group or keywords. Ties
/// keep the order the application gave. With no text, the commands run last come
/// first. Up and Down move, Enter runs, Escape closes and focus goes back to
/// where it was. A disabled action is listed but cannot be run.
///
/// Besides fixed commands, entries can come from the application's data
/// ([`results`](Self::results)) and from a search that takes time
/// ([`remote_results`](Self::remote_results)).
///
/// The palette takes no space where it is placed. No key opens it unless the
/// application gives one; Ctrl+K is a common choice.
///
/// ```ignore
/// command_palette()
///     .group("File", [open_file, save])
///     .actions([settings])
///     .shortcut(KeyChord::ctrl(Key::Char('k')))
/// ```
pub fn command_palette() -> CommandPalette {
    CommandPalette {
        sections: Vec::new(),
        commands: 0,
        limit: None,
        shortcut: None,
        open: None,
    }
}

/// One entry of a [`command_palette`]: an action and what the palette shows
/// besides its label. A [`UiAction`] is taken wherever this is, so it is only
/// needed for the options below.
///
/// ```ignore
/// palette_item(action("orders").run(open_orders))
///     .description("Stream in the production cluster")
///     .trailing("2.1M messages")
/// ```
pub struct PaletteItem {
    action: UiAction,
    description: Option<TextSource>,
    trailing: Option<TextSource>,
    key: Option<u64>,
}

/// An entry of a [`command_palette`] that runs `action`. See [`PaletteItem`].
///
/// ```ignore
/// palette_item(action("Ada Lovelace")).description("ada@example.com")
/// ```
pub fn palette_item(action: UiAction) -> PaletteItem {
    PaletteItem {
        action,
        description: None,
        trailing: None,
        key: None,
    }
}

impl From<UiAction> for PaletteItem {
    fn from(action: UiAction) -> Self {
        palette_item(action)
    }
}

impl PaletteItem {
    /// A second, muted line under the label. The search looks in it too.
    ///
    /// ```ignore
    /// palette_item(open).description("Last changed yesterday")
    /// ```
    #[inline(never)]
    pub fn description(mut self, text: impl IntoTextSource) -> Self {
        self.description = Some(text.into_text_source());
        self
    }

    /// A short text at the right end of the row, such as a count.
    ///
    /// ```ignore
    /// palette_item(open).trailing("2.1M messages")
    /// ```
    #[inline(never)]
    pub fn trailing(mut self, text: impl IntoTextSource) -> Self {
        self.trailing = Some(text.into_text_source());
        self
    }

    /// What tells this result from the others, so that the highlight stays on it
    /// when results are loaded again. Without one, the label and the description
    /// do.
    ///
    /// ```ignore
    /// palette_item(open).key(order.id)
    /// ```
    #[inline(never)]
    pub fn key(mut self, key: impl Hash) -> Self {
        self.key = Some(key_id(&key));
        self
    }
}

/// Builder made by [`command_palette`].
pub struct CommandPalette {
    sections: Vec<Section>,
    /// How many fixed commands there are.
    commands: usize,
    limit: Option<(usize, Limiter)>,
    shortcut: Option<KeyChord>,
    open: Option<Binding<bool>>,
}

/// What one call that adds entries added.
struct Section {
    title: Option<Rc<TextSource>>,
    entries: Entries,
}

enum Entries {
    Fixed(Vec<Rc<Item>>),
    /// Found while the palette is open. Only the methods that add such entries
    /// make one, so that nothing else links what loads them.
    Found(Open),
}

/// Starts looking for entries, once for each opening.
type Open = BoxFn<dyn Fn(Option<Rc<TextSource>>, RwSignal<String>) -> Box<dyn Live>>;

struct Item {
    entry: PaletteItem,
    group: Option<Rc<TextSource>>,
    /// The number of a fixed command, by which it is remembered as recent.
    command: Option<usize>,
    /// Owns the signals of an action made by a search, for as long as the entry
    /// is listed or about to be run.
    _scope: Option<Rc<ReactiveScope>>,
}

/// The entries of a section found while the palette is open.
trait Live {
    /// Takes in what arrived. Returns a number that changes with the entries and
    /// the state, and subscribes to it.
    fn poll(&self) -> u64;
    fn items(&self) -> Vec<Rc<Item>>;
    fn state(&self) -> Status;
    /// Whether the entries answer an earlier search text.
    fn stale(&self) -> bool {
        false
    }
    fn retry(&self) {}
}

/// Entries the application finds right away.
struct Found {
    items: Rc<RefCell<Vec<Rc<Item>>>>,
    version: RwSignal<u64>,
}

impl Live for Found {
    fn poll(&self) -> u64 {
        self.version.get()
    }

    fn items(&self) -> Vec<Rc<Item>> {
        self.items.borrow().clone()
    }

    fn state(&self) -> Status {
        Status::Ready
    }
}

/// Entries that take time.
struct Loaded {
    driver: Rc<Box<dyn Driver>>,
    /// The pages and the place of each row in its page.
    rows: RefCell<Vec<(Rc<dyn Items>, usize)>>,
    items: RefCell<Vec<Rc<Item>>>,
    group: Option<Rc<TextSource>>,
    entry: Read<PaletteItem>,
}

impl Live for Loaded {
    fn poll(&self) -> u64 {
        let control = self.driver.control();
        let version = control.version();
        let deliveries = self.driver.drain();
        if deliveries.is_empty() {
            return version;
        }
        let mut rows = self.rows.borrow_mut();
        for delivery in deliveries {
            match delivery {
                Delivery::Clear => rows.clear(),
                Delivery::Page {
                    reset,
                    offset,
                    items,
                    ..
                } => {
                    rows.truncate(if reset { 0 } else { offset });
                    rows.extend((0..items.count()).map(|at| (items.clone(), at)));
                }
            }
        }
        reactive::untracked(|| {
            let mut scope = ReactiveScope::new();
            let entry =
                |(page, at): &(Rc<dyn Items>, usize)| page.at(*at).map(|row| (self.entry)(row));
            let entries: Vec<_> = scope.run(|| rows.iter().filter_map(entry).collect());
            *self.items.borrow_mut() = items_of(entries, &self.group, scope);
        });
        version
    }

    fn items(&self) -> Vec<Rc<Item>> {
        self.items.borrow().clone()
    }

    fn state(&self) -> Status {
        let control = self.driver.control();
        match control.status() {
            failed @ Status::Failed(_) => failed,
            _ if !control.settled() => Status::Loading,
            Status::LoadingMore => Status::LoadingMore,
            _ => Status::Ready,
        }
    }

    fn stale(&self) -> bool {
        !self.driver.control().settled()
    }

    fn retry(&self) {
        self.driver.control().retry();
    }
}

fn items_of(
    entries: Vec<PaletteItem>,
    group: &Option<Rc<TextSource>>,
    scope: ReactiveScope,
) -> Vec<Rc<Item>> {
    let scope = Rc::new(scope);
    let item = |entry| {
        Rc::new(Item {
            entry,
            group: group.clone(),
            command: None,
            _scope: Some(scope.clone()),
        })
    };
    entries.into_iter().map(item).collect()
}

impl CommandPalette {
    /// Adds commands without a group.
    #[inline(never)]
    pub fn actions(self, actions: impl IntoIterator<Item = impl Into<PaletteItem>>) -> Self {
        self.fixed(None, actions)
    }

    /// Adds commands shown with the name of their group, which the search also
    /// looks in.
    #[inline(never)]
    pub fn group(
        self,
        title: impl IntoTextSource,
        actions: impl IntoIterator<Item = impl Into<PaletteItem>>,
    ) -> Self {
        self.fixed(Some(Rc::new(title.into_text_source())), actions)
    }

    fn fixed(
        mut self,
        title: Option<Rc<TextSource>>,
        actions: impl IntoIterator<Item = impl Into<PaletteItem>>,
    ) -> Self {
        let items = actions
            .into_iter()
            .map(|entry| {
                self.commands += 1;
                Rc::new(Item {
                    entry: entry.into(),
                    group: title.clone(),
                    command: Some(self.commands - 1),
                    _scope: None,
                })
            })
            .collect();
        self.sections.push(Section {
            title,
            entries: Entries::Fixed(items),
        });
        self
    }

    /// Adds a group of entries found in the application's data. `find` is called
    /// with the search text, empty when there is none, and returns what to list
    /// for it. Like a [`memo`](sagui_core::reactive::memo), it is called again
    /// when a signal it read changes, also while the palette is open.
    ///
    /// All it returns is listed, ranked like the commands; matching the text is
    /// its job. Make the actions inside `find`.
    ///
    /// ```ignore
    /// command_palette().results("Streams", move |text| {
    ///     streams.with(|all| {
    ///         all.iter()
    ///             .filter(|s| search::matches_words(&s.name, text))
    ///             .map(|s| palette_item(action(s.name.clone())).key(s.id))
    ///             .collect::<Vec<_>>()
    ///     })
    /// })
    /// ```
    #[inline(never)]
    pub fn results<I>(
        mut self,
        title: impl IntoTextSource,
        find: impl Fn(&str) -> I + 'static,
    ) -> Self
    where
        I: IntoIterator,
        I::Item: Into<PaletteItem>,
    {
        let find = Rc::new(find);
        let open: Open = BoxFn::new(Box::new(move |group, query| {
            let found = Found {
                items: Rc::default(),
                version: signal(0),
            };
            let (items, version, find) = (found.items.clone(), found.version, find.clone());
            Effect::new(move || {
                let text = query.get();
                let mut scope = ReactiveScope::new();
                let entries = scope.run(|| find(&text).into_iter().map(Into::into).collect());
                let old = items.replace(items_of(entries, &group, scope));
                drop(old);
                version.update(|n| *n += 1);
            });
            Box::new(found)
        }));
        self.sections.push(Section {
            title: Some(Rc::new(title.into_text_source())),
            entries: Entries::Found(open),
        });
        self
    }

    /// Adds a group of entries from a search that takes time. `source` is a
    /// [`remote`](crate::remote) loader, asked for the search text as a list is,
    /// with its delay, its least number of characters and its page size. Its
    /// first page is what is listed. `entry` says how to show and run one item.
    ///
    /// While a search is on its way the palette says that it is loading and
    /// keeps what it had; Enter does not run an entry of an earlier search text.
    /// A failure is shown with a button to try again.
    ///
    /// ```ignore
    /// let search = remote(move |query: Query, reply: Reply<Order>| {
    ///     server.search(query.text, reply);
    /// });
    /// command_palette().remote_results("Orders", search, move |order| {
    ///     palette_item(action(order.name.clone()).run(open(order.id))).key(order.id)
    /// })
    /// ```
    #[inline(never)]
    pub fn remote_results<T: 'static, E: Into<PaletteItem>>(
        mut self,
        title: impl IntoTextSource,
        source: Remote<T>,
        entry: impl Fn(&T) -> E + 'static,
    ) -> Self {
        let entry = reader(move |item| entry(item).into());
        let open: Open = BoxFn::new(Box::new(move |group, query| {
            let crate::engine::source::Kind::Remote(make) = source.clone().into_source().0 else {
                unreachable!("a remote source is remote");
            };
            let driver = Rc::new(make());
            driver.control().start(false);
            let asked = driver.clone();
            Effect::new(move || {
                let text = query.get();
                reactive::untracked(|| asked.control().set_text(&text));
            });
            Box::new(Loaded {
                driver,
                rows: RefCell::default(),
                items: RefCell::default(),
                group,
                entry: entry.clone(),
            })
        }));
        self.sections.push(Section {
            title: Some(Rc::new(title.into_text_source())),
            entries: Entries::Found(open),
        });
        self
    }

    /// Lists at most `rows` entries of each group, followed by one that shows
    /// the rest of the group. Commands without a group are all listed.
    ///
    /// ```ignore
    /// command_palette().group_limit(5)
    /// ```
    #[inline(never)]
    pub fn group_limit(mut self, rows: usize) -> Self {
        self.limit = Some((rows.max(1), limit));
        self
    }

    /// The keys that open the palette from anywhere in its window.
    #[inline(never)]
    pub fn shortcut(mut self, chord: KeyChord) -> Self {
        self.shortcut = Some(chord);
        self
    }

    /// Opens the palette while `open` is true, for a button or menu item. The
    /// palette sets it back to false when it closes.
    #[inline(never)]
    pub fn open(mut self, open: impl Bind<bool>) -> Self {
        self.open = Some(open.bind());
        self
    }
}

impl View for CommandPalette {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            let open = self.open.unwrap_or_else(|| signal(false).bind());
            let id = tree.insert_widget(
                Host {
                    shared: Rc::new(Shared {
                        sections: self.sections,
                        limit: self.limit,
                        recent: RefCell::default(),
                    }),
                    open: open.clone(),
                    alive: signal(()),
                    cached_open: false,
                    handle: None,
                },
                Default::default(),
            );
            if let Some(chord) = self.shortcut {
                let opener = action(String::new())
                    .shortcut(chord)
                    .run(move || open.set(true));
                tree.bind_action(id, opener);
            }
            id
        })
    }
}

/// One row of the list.
enum Entry {
    Item {
        item: Rc<Item>,
        section: usize,
    },
    /// Lists the `hidden` entries of a section that [`limit`] left out.
    More {
        section: usize,
        hidden: usize,
    },
}

/// Cuts ranked entries down to the limit of each group.
type Limiter = fn(Vec<Entry>, &[Section], usize, &sagui_core::map::Set<usize>) -> Vec<Entry>;

fn limit(
    ranked: Vec<Entry>,
    sections: &[Section],
    rows: usize,
    expanded: &sagui_core::map::Set<usize>,
) -> Vec<Entry> {
    let cut = |section: usize| sections[section].title.is_some() && !expanded.contains(&section);
    let mut counts = vec![0; sections.len()];
    for entry in &ranked {
        if let Entry::Item { section, .. } = entry {
            counts[*section] += 1;
        }
    }
    let mut seen = vec![0; sections.len()];
    let mut kept = Vec::with_capacity(ranked.len());
    for entry in ranked {
        let Entry::Item { section, .. } = entry else {
            continue;
        };
        seen[section] += 1;
        if !cut(section) || seen[section] <= rows {
            kept.push(entry);
        }
        // After the last one of the group that is listed.
        if cut(section) && seen[section] == rows && counts[section] > rows {
            let hidden = counts[section] - rows;
            kept.push(Entry::More { section, hidden });
        }
    }
    kept
}

/// What lasts from one opening to the next.
struct Shared {
    sections: Vec<Section>,
    limit: Option<(usize, Limiter)>,
    /// Numbers of the fixed commands run, the last one first.
    recent: RefCell<Vec<usize>>,
}

/// How well an entry matches, the smaller the better, or `None` when nothing of
/// it does. `query` is folded and trimmed.
fn rank(item: &Item, query: &str) -> Option<u8> {
    let words = || query.split_whitespace();
    let fold = crate::fold::fold;
    let label = fold(&item.entry.action.label());
    let starts_word = |word: &str| {
        label.match_indices(word).any(|(at, _)| {
            !label[..at]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
        })
    };
    if crate::fold::has_words(&label, query) {
        return Some(if label.trim() == query {
            0
        } else if label.starts_with(query) {
            1
        } else if words().all(starts_word) {
            2
        } else {
            3
        });
    }
    let second = item.entry.description.as_ref().map(TextSource::eval);
    let mut text = format!("{label}\n{}", fold(&second.unwrap_or_default()));
    if crate::fold::has_words(&text, query) {
        return Some(4);
    }
    let group = item.group.as_ref().map(|group| group.eval());
    for more in [group, item.entry.action.keyword_text()]
        .into_iter()
        .flatten()
    {
        text.push('\n');
        text.push_str(&fold(&more));
    }
    crate::fold::has_words(&text, query).then_some(5)
}

impl Shared {
    /// The entries to list for `query`, ranked. `found` holds those of the
    /// sections searched while the palette is open.
    fn matching(&self, query: &str, found: &[Option<Box<dyn Live>>]) -> Vec<Entry> {
        let wanted = crate::fold::fold(query);
        let wanted = wanted.trim();
        let recent = self.recent.borrow();
        let mut ranked = Vec::new();
        for (section, entries) in self.sections.iter().enumerate() {
            let (items, fixed) = match (&entries.entries, &found[section]) {
                (Entries::Fixed(items), _) => (items.clone(), true),
                (_, Some(live)) => (live.items(), false),
                _ => continue,
            };
            for item in items {
                let rank = if wanted.is_empty() {
                    let ran = |command| recent.iter().position(|&r| r == command);
                    item.command.and_then(ran).unwrap_or(RECENT)
                } else {
                    match rank(&item, wanted) {
                        Some(rank) => usize::from(rank),
                        // What a search returned is listed also when nothing
                        // that shows says why.
                        None if !fixed => 6,
                        None => continue,
                    }
                };
                ranked.push((rank, Entry::Item { item, section }));
            }
        }
        sagui_core::sort_slice_by(&mut ranked, &mut |a, b| a.0.cmp(&b.0));
        ranked.into_iter().map(|(_, entry)| entry).collect()
    }

    fn ran(&self, command: usize) {
        let mut recent = self.recent.borrow_mut();
        recent.retain(|&other| other != command);
        recent.insert(0, command);
        recent.truncate(RECENT);
    }
}

/// The texts the list and the dialog say, in the current language.
#[derive(Default)]
struct Texts {
    #[cfg(feature = "a11y")]
    results: String,
    more: String,
    loading: String,
    #[cfg(feature = "a11y")]
    failed: String,
}

impl Texts {
    fn new(localization: &Localization) -> Self {
        let text = |message| localization.message(message).to_owned();
        Self {
            #[cfg(feature = "a11y")]
            results: text(Message::PaletteResults),
            more: text(Message::PaletteShowMore),
            loading: text(Message::Loading),
            #[cfg(feature = "a11y")]
            failed: text(Message::LoadFailed),
        }
    }
}

/// What one opening of the palette shares between its search box and its list.
struct Session {
    shared: Rc<Shared>,
    query: RwSignal<String>,
    /// For each section, what searches it while the palette is open.
    found: Vec<Option<Box<dyn Live>>>,
    /// The entries listed, and the id of each.
    shown: RefCell<Vec<(u64, Entry)>>,
    /// The highlighted row.
    cursor: Cell<Option<usize>>,
    /// Whether the user moved the highlight since the search text changed.
    moved_by_user: Cell<bool>,
    /// Sections listed beyond their limit.
    expanded: RefCell<sagui_core::map::Set<usize>>,
    /// The section just expanded, whose first new entry takes the highlight.
    reveal: Cell<Option<usize>>,
    /// Counts the moves of the highlight made by the search box.
    moved: RwSignal<u32>,
    /// The entry to run once the palette has closed.
    chosen: RefCell<Option<Rc<Item>>>,
    scroll: ScrollHandle,
    texts: RefCell<Texts>,
    /// What the dialog tells assistive technology about the list.
    summary: RefCell<(usize, Status)>,
}

impl Session {
    fn enabled(&self, row: usize) -> bool {
        match self.shown.borrow().get(row) {
            Some((_, Entry::Item { item, .. })) => item.entry.action.is_enabled(),
            Some(_) => true,
            None => false,
        }
    }

    fn label(&self, row: usize) -> Option<String> {
        Some(match &self.shown.borrow().get(row)?.1 {
            Entry::Item { item, .. } => item.entry.action.label(),
            Entry::More { section, .. } => {
                let title = self.shared.sections[*section].title.as_ref();
                let title = title.map(|title| title.eval()).unwrap_or_default();
                self.texts.borrow().more.replace("{}", &title)
            }
        })
    }

    /// Whether any search is loading, or has failed.
    fn state(&self) -> Status {
        let mut state = Status::Ready;
        for live in self.found.iter().flatten() {
            match live.state() {
                failed @ Status::Failed(_) => return failed,
                Status::Ready | Status::Idle => {}
                loading => state = loading,
            }
        }
        state
    }

    fn expand(&self, section: usize) {
        self.expanded.borrow_mut().insert(section);
        self.reveal.set(Some(section));
        self.moved_by_user.set(true);
        self.moved.update(|n| *n += 1);
    }

    /// Enter on the highlighted row.
    fn enter(&self, cx: &mut Cx<'_>) {
        let Some(row) = self.cursor.get().filter(|&row| self.enabled(row)) else {
            // There is nothing to run: Enter is the retry button.
            if self.shown.borrow().is_empty() && matches!(self.state(), Status::Failed(_)) {
                self.retry();
            }
            return;
        };
        let item = match &self.shown.borrow()[row].1 {
            Entry::More { section, .. } => Err(*section),
            Entry::Item { item, section } => Ok((item.clone(), *section)),
        };
        match item {
            Err(section) => self.expand(section),
            // Not for the text in the box: the user did not ask for it.
            Ok((_, section)) if self.found[section].as_ref().is_some_and(|l| l.stale()) => {
                cx.announce(self.texts.borrow().loading.clone());
            }
            Ok((item, _)) => {
                *self.chosen.borrow_mut() = Some(item);
                cx.choose_popup();
            }
        }
    }

    fn retry(&self) {
        for live in self.found.iter().flatten() {
            live.retry();
        }
    }

    /// Moves the highlight `by` enabled rows, stopping at the ends.
    fn step(&self, by: isize) -> Option<usize> {
        let len = self.shown.borrow().len();
        let mut at = self.cursor.get().filter(|&row| row < len)?;
        let mut next = at;
        let mut left = by.unsigned_abs();
        while left > 0 {
            let Some(row) = next.checked_add_signed(by.signum()).filter(|&r| r < len) else {
                break;
            };
            next = row;
            if self.enabled(row) {
                at = row;
                left -= 1;
            }
        }
        self.cursor.set(Some(at));
        self.moved_by_user.set(true);
        self.moved.update(|n| *n += 1);
        self.scroll.scroll_to_key(at);
        Some(at)
    }
}

struct Model {
    session: Rc<Session>,
    /// What the rows were listed for: the search text, the state of each search
    /// and how many groups are expanded.
    listed: Option<(String, Vec<u64>, usize)>,
    names: Vec<(&'static str, String)>,
    /// The text at the end of each row and its width, by row id.
    ends: RefCell<sagui_core::map::Map<u64, (String, f64)>>,
}

impl Model {
    /// The group, the shortcut and the trailing text of an entry, as written at
    /// the end of its row.
    fn end_text(&self, row: usize) -> String {
        let shown = self.session.shown.borrow();
        let item = match shown.get(row) {
            Some((_, Entry::Item { item, .. })) => item,
            Some((_, Entry::More { hidden, .. })) => return format!("+{hidden}"),
            None => return String::new(),
        };
        let group = item.group.as_ref().map(|g| g.eval());
        let trailing = item.entry.trailing.as_ref().map(TextSource::eval);
        let mut text = String::new();
        for part in [group, self.keys_of(item), trailing].into_iter().flatten() {
            if !text.is_empty() {
                text.push_str("    ");
            }
            text.push_str(&part);
        }
        text
    }

    fn keys_of(&self, item: &Item) -> Option<String> {
        let chord = item.entry.action.key()?;
        Some(localized_keys(&chord_text(chord), &self.names))
    }

    fn end_style(theme: &Theme) -> TextStyle {
        theme.typography.caption
    }

    /// Lists the entries with an id each, which a result keeps when it is found
    /// again.
    fn identify(&self, entries: Vec<Entry>) -> Vec<(u64, Entry)> {
        let mut seen = sagui_core::map::Set::default();
        let identify = |entry: Entry| {
            let mut id = match &entry {
                Entry::Item { item, section } => match (item.command, item.entry.key) {
                    (Some(command), _) => key_id(&(0u8, command)),
                    (None, Some(key)) => key_id(&(1u8, section, key)),
                    (None, None) => {
                        let second = item.entry.description.as_ref().map(TextSource::eval);
                        key_id(&(2u8, section, item.entry.action.label(), second))
                    }
                },
                Entry::More { section, .. } => key_id(&(3u8, section)),
            };
            while !seen.insert(id) {
                id = id.wrapping_add(1);
            }
            (id, entry)
        };
        entries.into_iter().map(identify).collect()
    }
}

impl RowViews for Model {
    fn id(&self, row: usize) -> u64 {
        self.session.shown.borrow()[row].0
    }

    fn mount(&mut self, _: usize, _: &mut TreeLayoutCx<'_>) -> Option<Built> {
        None
    }

    fn find(&self, key: RowKey<'_>) -> Option<usize> {
        key.get::<usize>().copied()
    }
}

impl ListModel for Model {
    fn sync(&mut self) -> Synced {
        let session = &self.session;
        session.moved.get();
        let query = session.query.get();
        let stamps: Vec<u64> = session.found.iter().flatten().map(|l| l.poll()).collect();
        let listed = (query, stamps, session.expanded.borrow().len());
        if self.listed.as_ref() == Some(&listed) {
            return Synced::default();
        }
        let requery = self.listed.as_ref().is_none_or(|last| last.0 != listed.0);
        if requery {
            session.expanded.borrow_mut().clear();
            session.moved_by_user.set(false);
        }
        let before = session.cursor.get();
        // The result the user put the highlight on.
        let kept = before
            .filter(|_| session.moved_by_user.get())
            .and_then(|row| session.shown.borrow().get(row).map(|(id, _)| *id));
        let entries = reactive::untracked(|| {
            let mut entries = session.shared.matching(&listed.0, &session.found);
            if let Some((rows, limit)) = session.shared.limit {
                let expanded = session.expanded.borrow();
                entries = limit(entries, &session.shared.sections, rows, &expanded);
            }
            self.identify(entries)
        });
        // The first entry that the limit kept back.
        let revealed = session.reveal.take().and_then(|section| {
            let of_section = |(_, entry): &(u64, Entry)| {
                matches!(entry, Entry::Item { section: s, .. } if *s == section)
            };
            let (rows, _) = session.shared.limit?;
            let mut rows_of = entries.iter().enumerate().filter(|(_, e)| of_section(e));
            rows_of.nth(rows).map(|(row, _)| row)
        });
        *session.shown.borrow_mut() = entries;
        let len = session.shown.borrow().len();
        let cursor = revealed
            .or_else(|| {
                let shown = session.shown.borrow();
                shown.iter().position(|(id, _)| Some(*id) == kept)
            })
            .filter(|&row| session.enabled(row))
            .or_else(|| (0..len).find(|&row| session.enabled(row)));
        session.cursor.set(cursor);
        if let Some(row) = cursor.filter(|_| requery || cursor != before || revealed.is_some()) {
            session.scroll.scroll_to_key(row);
        }
        self.listed = Some(listed);
        let results = session.shown.borrow();
        let results = results
            .iter()
            .filter(|(_, e)| matches!(e, Entry::Item { .. }));
        *session.summary.borrow_mut() = (results.count(), session.state());
        Synced {
            data: true,
            requery,
            ..Synced::default()
        }
    }

    fn len(&self) -> usize {
        self.session.shown.borrow().len()
    }

    fn status(&self) -> Status {
        match self.session.state() {
            // With entries listed, the loading row goes after them.
            Status::Loading if self.len() > 0 => Status::LoadingMore,
            state => state,
        }
    }

    fn groups(&self) -> Vec<(usize, Rc<str>)> {
        Vec::new()
    }

    fn label(&self, row: usize) -> Option<String> {
        self.session.label(row)
    }

    fn enabled(&self, row: usize) -> bool {
        self.session.enabled(row)
    }

    fn selected(&self, _: usize) -> bool {
        false
    }

    fn multiple(&self) -> bool {
        false
    }

    fn cursor(&self) -> Option<usize> {
        self.session.cursor.get()
    }

    fn set_cursor(&mut self, row: usize) {
        self.session.cursor.set(Some(row));
        self.session.moved_by_user.set(true);
    }

    fn choose(&mut self, _: usize, _: bool, _: bool) {}

    fn activate(&mut self, row: usize) {
        let section = match self.session.shown.borrow().get(row) {
            Some((_, Entry::Item { item, .. })) => {
                *self.session.chosen.borrow_mut() = Some(item.clone());
                return;
            }
            Some((_, Entry::More { section, .. })) => *section,
            None => return,
        };
        self.session.expand(section);
    }

    fn stays_open(&self, row: usize) -> bool {
        matches!(
            self.session.shown.borrow().get(row),
            Some((_, Entry::More { .. }))
        )
    }

    fn has_views(&self) -> bool {
        false
    }

    fn retry(&self) -> Retry {
        let session = self.session.clone();
        RcFn::new(Rc::new(move || session.retry()))
    }

    fn has_descriptions(&self) -> bool {
        self.session.shown.borrow().iter().any(|(_, entry)| {
            matches!(entry, Entry::Item { item, .. } if item.entry.description.is_some())
        })
    }

    fn description(&self, row: usize) -> Option<String> {
        match &self.session.shown.borrow().get(row)?.1 {
            Entry::Item { item, .. } => item.entry.description.as_ref().map(TextSource::eval),
            Entry::More { .. } => None,
        }
    }

    fn mark(&self, text: &str) -> Option<Range<usize>> {
        crate::fold::find(text, &self.listed.as_ref()?.0)
    }

    fn lead(&self, theme: &Theme) -> f64 {
        let icon = |item: &Rc<Item>| {
            let action = item.entry.action;
            action.icon_text().is_some() || action.vector_icon().is_some()
        };
        // Also the commands a search has hidden, so that labels do not move.
        let fixed = self.session.shared.sections.iter().any(
            |section| matches!(&section.entries, Entries::Fixed(items) if items.iter().any(icon)),
        );
        let shown = self.session.shown.borrow();
        let found = shown
            .iter()
            .any(|(_, entry)| matches!(entry, Entry::Item { item, .. } if icon(item)));
        if fixed || found {
            f64::from(theme.metrics.icon_size + 2. * theme.metrics.gap_label)
        } else {
            0.
        }
    }

    fn trail(&self, cx: &TreeLayoutCx<'_>, row: usize) -> f64 {
        let theme = cx.theme();
        let text = self.end_text(row);
        if text.is_empty() {
            return 0.;
        }
        let width = chrome::measure(cx, &text, Self::end_style(theme)).width;
        let id = self.id(row);
        self.ends.borrow_mut().insert(id, (text, width));
        width + f64::from(theme.metrics.gap_label) * 4.
    }

    fn adorn(&self, cx: &mut PaintCx<'_>, row: usize, rect: Rect, enabled: bool) {
        let shown = self.session.shown.borrow();
        let Some((id, entry)) = shown.get(row) else {
            return;
        };
        let theme = *cx.theme();
        let (colors, padding) = (theme.colors, f64::from(theme.row.padding_x));
        let ink = if enabled {
            colors.muted
        } else {
            colors.disabled_text
        };
        if let Entry::Item { item, .. } = entry {
            let side = f64::from(theme.metrics.icon_size);
            let square = Rect::from_origin_size(
                Point::new(rect.x0 + padding, rect.center().y - side * 0.5),
                Size::new(side, side),
            );
            let action = item.entry.action;
            let icon = action.vector_icon().map(ItemIcon::Vector);
            let text = || action.icon_text().map(TextSource::Static);
            if let Some(icon) = icon.or_else(|| text().map(ItemIcon::Text)) {
                icon.paint(cx, square, ink);
            }
        }
        if let Some((text, width)) = self.ends.borrow().get(id) {
            let x = rect.x1 - padding - width;
            let style = Self::end_style(&theme);
            chrome::text(cx, text.clone(), x, rect.center().y, style, ink);
        }
    }

    #[cfg(feature = "a11y")]
    fn keys(&self, row: usize) -> Option<String> {
        match &self.session.shown.borrow().get(row)?.1 {
            Entry::Item { item, .. } => self.keys_of(item),
            Entry::More { .. } => None,
        }
    }

    /// The second line and the trailing text.
    #[cfg(feature = "a11y")]
    fn detail(&self, row: usize) -> Option<String> {
        let shown = self.session.shown.borrow();
        let Entry::Item { item, .. } = &shown.get(row)?.1 else {
            return None;
        };
        let texts = [&item.entry.description, &item.entry.trailing];
        let texts: Vec<_> = texts.into_iter().flatten().map(TextSource::eval).collect();
        (!texts.is_empty()).then(|| texts.join(", "))
    }
}

/// Sits where the palette was declared and opens it.
struct Host {
    shared: Rc<Shared>,
    open: Binding<bool>,
    alive: RwSignal<()>,
    cached_open: bool,
    handle: Option<PopupHandle>,
}

impl Widget for Host {
    fn is_collapsed(&self) -> bool {
        true
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.open.get());
        let changed = next != self.cached_open;
        self.cached_open = next;
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if !self.cached_open {
            tree.close_popup_for(self_id);
            return false;
        }
        if self.handle.is_some_and(|h| tree.is_popup_open(h)) {
            return false;
        }
        let (shared, open, alive) = (self.shared.clone(), self.open.clone(), self.alive);
        // Filled in by the view as it is built, and read when it closes.
        let session: Rc<RefCell<Option<Rc<Session>>>> = Rc::default();
        let content = Content {
            open: open.clone(),
            alive,
            shared: shared.clone(),
            session: session.clone(),
        };
        let options = PopupOptions::new()
            .modal()
            .fill_window()
            .focus(PopupFocus::MoveInside)
            .on_close(move |reason| {
                if alive.is_alive() && open.get() {
                    open.set(false);
                }
                // Run now that focus is back, so the command acts where the user was.
                let chosen = session
                    .borrow()
                    .as_ref()
                    .and_then(|s| s.chosen.borrow_mut().take());
                if let Some(item) = chosen.filter(|_| reason == CloseReason::Chosen)
                    && item.entry.action.invoke()
                    && let Some(command) = item.command
                {
                    shared.ran(command);
                }
            });
        self.handle = Some(tree.show_popup(Some(self_id), Point::ORIGIN, options, content));
        true
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::ZERO)
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

struct Content {
    open: Binding<bool>,
    alive: RwSignal<()>,
    shared: Rc<Shared>,
    session: Rc<RefCell<Option<Rc<Session>>>>,
}

fn localized(tree: &UiTree, message: Message) -> String {
    match tree.language_tag() {
        Some(_) => tree.localization().message(message).to_owned(),
        None => String::new(),
    }
}

impl View for Content {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            crate::dialog::close_with_content(self.open, self.alive);
            let query = signal(String::new());
            let found = self.shared.sections.iter().map(|section| {
                let Entries::Found(open) = &section.entries else {
                    return None;
                };
                Some(open(section.title.clone(), query))
            });
            let texts = tree
                .language_tag()
                .map(|_| Texts::new(tree.localization()))
                .unwrap_or_default();
            let session = Rc::new(Session {
                found: found.collect(),
                shared: self.shared,
                query,
                shown: RefCell::default(),
                cursor: Cell::new(None),
                moved_by_user: Cell::new(false),
                expanded: RefCell::default(),
                reveal: Cell::new(None),
                moved: signal(0),
                chosen: RefCell::default(),
                scroll: scroll_handle(),
                texts: RefCell::new(texts),
                summary: RefCell::new((0, Status::Ready)),
            });
            *self.session.borrow_mut() = Some(session.clone());
            let field = tree.insert_widget(
                SearchBox {
                    editor: search::editor(query),
                    session: session.clone(),
                    placeholder: localized(tree, Message::SearchCommands),
                    text: Rect::ZERO,
                },
                Default::default(),
            );
            let mut picker = Picker::new(MAX_ROWS);
            picker.space = false;
            let style = PaneStyle {
                picker: Some(picker),
                bare: true,
                ..PaneStyle::default()
            };
            let empty = localized(tree, Message::NoCommands);
            let views = StatusViews {
                empty: Some(RcFn::new(Rc::new(move || {
                    use sagui_core::tree::ViewExt;
                    crate::label::label(empty.clone()).caption().boxed()
                }))),
                loading: None,
                failed: None,
            };
            let names = tree
                .language_tag()
                .map(|_| key_names(tree.localization()))
                .unwrap_or_default();
            let scroll = session.scroll;
            let model = Model {
                session: session.clone(),
                listed: None,
                names,
                ends: RefCell::default(),
            };
            let list = ListPane::insert(tree, Box::new(model), style, views, Some(scroll));
            let title = localized(tree, Message::CommandPalette);
            tree.insert_widget(
                Surface {
                    title,
                    session,
                    panel: Rect::ZERO,
                    field: 0.,
                },
                [field, list].into_iter().collect(),
            )
        })
    }
}

/// The search box, which keeps the focus and moves the highlight of the list.
struct SearchBox {
    session: Rc<Session>,
    editor: Box<dyn Editor>,
    placeholder: String,
    text: Rect,
}

impl Widget for SearchBox {
    fn debug_name(&self) -> &'static str {
        "CommandSearch"
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.placeholder = localization.message(Message::SearchCommands).to_owned();
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.editor.update_reactive()
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        self.editor.tick(now)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let height = f64::from(cx.theme().input.height);
        constraints.constrain(Size::new(constraints.max.width, height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let input = cx.theme().input;
        let x = f64::from(input.padding_x);
        let line = f64::from(cx.theme().typography.body.line_height);
        let y = ((bounds.height() - line) * 0.5).max(0.);
        self.text = bounds - Insets::new(x, y, x, y);
        self.editor.layout(cx, self.text);
    }

    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::selection(self.editor.selection_ends(self.text))
    }

    fn text_input_state(&self) -> Option<TextInputState<'_>> {
        self.editor.input_state()
    }

    fn ime_cursor_area(&self, _: Rect) -> Option<Rect> {
        Some(self.editor.caret(self.text))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        chrome::field(cx, bounds, state, false);
        self.editor.paint(cx, self.text, state, &self.placeholder);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, state: NodeFlags) -> Propagation {
        if let Event::KeyDown { key, modifiers } = *event {
            let by = match key {
                Key::Up => Some(-1),
                Key::Down => Some(1),
                Key::PageUp => Some(-(MAX_ROWS as isize)),
                Key::PageDown => Some(MAX_ROWS as isize),
                _ => None,
            };
            if let Some(by) = by.filter(|_| modifiers.is_empty()) {
                if let Some(row) = self.session.step(by)
                    && let Some(label) = self.session.label(row)
                {
                    cx.announce(label);
                }
                return Propagation::Stop;
            }
            if key == Key::Enter {
                self.session.enter(cx);
                return Propagation::Stop;
            }
        }
        self.editor.event(cx, event, self.text, state)
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::SearchInput);
        node.set_label(self.placeholder.clone());
        node.set_value(self.session.query.get_untracked());
        node.add_action(Action::SetValue);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        _: &mut Cx<'_>,
        request: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _: NodeFlags,
    ) {
        use sagui_core::accesskit::{Action, ActionData};
        if request.action == Action::SetValue
            && let Some(ActionData::Value(value)) = &request.data
        {
            self.session.query.set(value.to_string());
        }
    }
}

/// Width of the list under a search box `field` wide: the floating padding it
/// insets its rows by on each side, and the half unit past the box that
/// `ListPane` keeps for the thumb.
fn list_width(theme: &Theme, field: f64) -> f64 {
    field + 2. * f64::from(theme.floating.padding) + 0.5 * f64::from(theme.metrics.gap_label)
}

/// Fills the window: the palette near its top, and a press beside it closes it.
struct Surface {
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    title: String,
    session: Rc<Session>,
    panel: Rect,
    /// Height of the search box.
    field: f64,
}

impl Widget for Surface {
    fn localization_changed(&mut self, localization: &Localization) {
        self.title = localization.message(Message::CommandPalette).to_owned();
        *self.session.texts.borrow_mut() = Texts::new(localization);
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let window = constraints.max;
        let theme = *cx.theme();
        let edge = f64::from(theme.floating.padding) * 2.;
        let control = f64::from(theme.metrics.control_height);
        let width = (control * 17.).min((window.width - 2. * edge).max(0.));
        let top = (control * 2.).min((window.height * 0.15).max(edge));
        let inner = (width - 2. * edge).max(0.);
        let field = cx.measure_child(
            children[0],
            BoxConstraints::loose(Size::new(inner, window.height)),
        );
        let room = (window.height - top - field.height - 3. * edge).max(0.);
        let across = list_width(&theme, inner);
        let list = cx.measure_child(
            children[1],
            BoxConstraints::new(Size::new(across, 0.), Size::new(across, room)),
        );
        self.field = field.height;
        self.panel = Rect::from_origin_size(
            Point::new(((window.width - width) * 0.5).max(0.), top),
            // The list pads itself by half the edge: the other half is here.
            Size::new(width, edge * 1.5 + field.height + list.height),
        );
        window
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let edge = f64::from(theme.floating.padding) * 2.;
        let panel = self.panel + bounds.origin().to_vec2();
        let field = Rect::new(
            panel.x0 + edge,
            panel.y0 + edge,
            panel.x1 - edge,
            panel.y0 + edge + self.field,
        );
        cx.arrange_child(children[0], field);
        // The list insets its rows by the floating padding, to line up with
        // the search box.
        let padding = f64::from(theme.floating.padding);
        let left = field.x0 - padding;
        let list = Rect::new(
            left,
            field.y1,
            left + list_width(&theme, field.width()),
            panel.y1 - padding,
        );
        cx.arrange_child(children[1], list);
        // The panel changes size inside bounds that do not.
        cx.request_paint();
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        chrome::floating(cx, self.panel + bounds.origin().to_vec2());
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if !(self.panel + bounds.origin().to_vec2()).contains(pos) => {
                cx.close_popup();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Dialog);
        node.set_label(self.title.clone());
        node.set_modal();
        Some(node)
    }

    /// How many entries are listed, or that they are on their way: a live
    /// region, so that a change is said.
    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Live, Node, Role};
        let texts = self.session.texts.borrow();
        let summary = self.session.summary.borrow();
        let text = match &summary.1 {
            Status::Failed(message) if message.is_empty() => texts.failed.clone(),
            Status::Failed(message) => message.clone(),
            Status::Loading | Status::LoadingMore => texts.loading.clone(),
            _ => texts.results.replace("{count}", &summary.0.to_string()),
        };
        let mut node = Node::new(Role::Status);
        node.set_live(Live::Polite);
        node.set_label(text);
        vec![sagui_core::tree::SemanticChild::new(
            "results", self.panel, node,
        )]
    }
}
