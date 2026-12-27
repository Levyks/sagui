//! `select`: a field that opens a list of items, over the shared data engine.
//!
//! What reads an item is in `Typed`, behind `Items`; the rest is compiled once
//! for each key type, and the field and the dropdown pane once. Search, chips, "Select all" and custom items are reached through
//! function pointers set by their builder methods, so a plain select does not
//! link them.

mod actions;
mod chips;
mod choice;
mod field;
pub(crate) mod search;
pub(crate) mod suggest;

pub use choice::Choice;

use crate::engine::{Grouping, Keyed};
use crate::{
    CheckState,
    engine::{Engine, IntoSource, Row, Selection, Status},
    form::{InputOptions, ValidationReply},
    label::{IntoTextSource, TextSource},
    list::{Description, ItemView, ListData, ListModel, ListPane, Mark, PaneStyle, Picker},
    status::StatusViews,
};
use actions::{Action, WithActions};
use field::{Chosen, Link, Model, Open, SelectField};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::{
    id::NodeId,
    localization::Message,
    reactive::{self, Bind, Binding, IntoReactive, RwSignal, ValidationError, signal},
    tree::{AnyView, Cx, TreeLayoutCx, UiTree, View, ViewExt},
};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    hash::Hash,
    marker::PhantomData,
    rc::Rc,
};

/// Rows a dropdown shows before it scrolls.
const MAX_ROWS: usize = 8;

type Slot = Rc<dyn Fn() -> AnyView>;
type FailedSlot = Rc<dyn Fn(String, Rc<dyn Fn()>) -> AnyView>;
type Label<T> = Rc<dyn Fn(&T) -> String>;
type Predicate<T> = Rc<dyn Fn(&T) -> bool>;
type ValueView<T> = Rc<dyn Fn(Row<T>) -> AnyView>;
type Missing<K> = Rc<dyn Fn(&K) -> String>;
type Custom<K> = Rc<dyn Fn(&str) -> Option<K>>;
type Matcher<T> = Rc<dyn Fn(&T, &str) -> bool>;
type MakeMatcher<T> = Box<dyn FnOnce(Label<T>) -> Matcher<T>>;
type MakeCommand<K> = fn(&Rc<Shared<K>>, &UiTree) -> Action;
type Wrap = fn(Box<dyn ListModel>, Option<Action>, Option<Action>) -> Box<dyn ListModel>;

/// The value a select writes: `Option<K>` for one item, `Vec<K>` for several.
/// Sealed.
pub trait SelectValue<K>: Clone + PartialEq + Default + sealed::Sealed + 'static {
    #[doc(hidden)]
    fn keys(&self) -> &[K];
    #[doc(hidden)]
    fn from_keys(keys: Vec<K>) -> Self;
}

mod sealed {
    pub trait Sealed {}
    impl<K> Sealed for Option<K> {}
    impl<K> Sealed for Vec<K> {}
}

impl<K: Clone + PartialEq + 'static> SelectValue<K> for Option<K> {
    fn keys(&self) -> &[K] {
        self.as_slice()
    }
    fn from_keys(keys: Vec<K>) -> Self {
        keys.into_iter().next()
    }
}

impl<K: Clone + PartialEq + 'static> SelectValue<K> for Vec<K> {
    fn keys(&self) -> &[K] {
        self
    }
    fn from_keys(keys: Vec<K>) -> Self {
        keys
    }
}

/// What an [`option`](Select::option) view can ask about its row. Both reads
/// are tracked.
#[derive(Clone)]
pub struct OptionState {
    selected: Rc<dyn Fn() -> bool>,
    query: RwSignal<String>,
}

impl OptionState {
    /// Whether the item is chosen.
    pub fn selected(&self) -> bool {
        (self.selected)()
    }

    /// The search text, empty when there is none.
    pub fn query(&self) -> String {
        self.query.get()
    }
}

type OptionView<T> = Rc<dyn Fn(Row<T>, OptionState) -> AnyView>;

// The code behind the optional parts that read items. Only the builder method
// that asks for a part names it, so a select without it links none of it.

/// Gives the rows of a pane the view of [`Select::option`].
type OptionSetup<T, K> = Rc<
    dyn Fn(
        &Engine<T, K>,
        &mut ListData<K>,
        RwSignal<Vec<K>>,
        RwSignal<String>,
        Option<Predicate<T>>,
    ),
>;
/// Gives the rows of a pane their second line.
type DescribeSetup<T, K> = Rc<dyn Fn(&Engine<T, K>, &mut ListData<K>)>;
/// Mounts the view of [`Select::value_view`].
type ValueSetup<T, K> = Rc<dyn Fn(&Engine<T, K>, &mut TreeLayoutCx<'_>, &K) -> Option<Mounted>>;
/// Whether a row on screen has this text, for [`Select::allow_custom`].
type Labelled<T, K> = fn(&Engine<T, K>, &Label<T>, &str) -> bool;

/// How the items behave, set by the builder.
struct Config<T: 'static, K: 'static> {
    label: Label<T>,
    disabled: Option<Predicate<T>>,
    option: Option<OptionSetup<T, K>>,
    description: Option<DescribeSetup<T, K>>,
    value_view: Option<ValueSetup<T, K>>,
    labelled: Option<Labelled<T, K>>,
    rules: Rules<K>,
}

/// What [`Config`] says that reads no item.
struct Rules<K: 'static> {
    missing: Option<Missing<K>>,
    custom: Option<Custom<K>>,
    max: usize,
    select_all: Option<MakeCommand<K>>,
    create: Option<MakeCommand<K>>,
    wrap: Option<Wrap>,
    mark: Option<Mark>,
    empty: Option<Slot>,
    loading: Option<Slot>,
    failed: Option<FailedSlot>,
}

impl<K: 'static> Default for Rules<K> {
    fn default() -> Self {
        Self {
            missing: None,
            custom: None,
            max: usize::MAX,
            select_all: None,
            create: None,
            wrap: None,
            mark: None,
            empty: None,
            loading: None,
            failed: None,
        }
    }
}

/// What the field, the pane and the command rows share.
struct Shared<K: 'static> {
    items: Box<dyn Items<K>>,
    engine: Keyed<K>,
    /// The chosen keys as the widget sees them, ahead of the application's
    /// value until the field applies them.
    mirror: RwSignal<Vec<K>>,
    query: RwSignal<String>,
    many: bool,
    rules: Rules<K>,
    /// Labels of keys that were chosen, for when their item is gone.
    known: RefCell<FxHashMap<K, String>>,
}

/// What reads the items: the little that is compiled for each item type.
trait Items<K> {
    /// The text of the item with this key, shown or not.
    fn label_of(&self, key: &K) -> Option<String>;
    /// Whether a row on screen has this text, folded.
    fn labelled(&self, wanted: &str) -> bool;
    /// Mounts the value view, with a way to refresh it.
    fn value_view(&self, cx: &mut TreeLayoutCx<'_>, key: &K) -> Option<Mounted>;
    /// The model of a dropdown pane, with what reads items set.
    fn list(
        &self,
        selection: Selection<K>,
        mirror: RwSignal<Vec<K>>,
        query: RwSignal<String>,
    ) -> ListData<K>;
}

/// A mounted value view and how to tell it that its item changed.
type Mounted = (NodeId, Box<dyn Fn()>);

struct Typed<T: 'static, K: 'static> {
    engine: Engine<T, K>,
    label: Label<T>,
    disabled: Option<Predicate<T>>,
    option: Option<OptionSetup<T, K>>,
    description: Option<DescribeSetup<T, K>>,
    value_view: Option<ValueSetup<T, K>>,
    labelled: Option<Labelled<T, K>>,
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Items<K> for Typed<T, K> {
    fn label_of(&self, key: &K) -> Option<String> {
        self.engine
            .with(|rows| rows.item_of(key).map(|item| (self.label)(item)))
    }

    fn labelled(&self, wanted: &str) -> bool {
        self.labelled
            .is_some_and(|labelled| labelled(&self.engine, &self.label, wanted))
    }

    fn value_view(&self, cx: &mut TreeLayoutCx<'_>, key: &K) -> Option<Mounted> {
        (self.value_view.as_ref()?)(&self.engine, cx, key)
    }

    fn list(
        &self,
        selection: Selection<K>,
        mirror: RwSignal<Vec<K>>,
        query: RwSignal<String>,
    ) -> ListData<K> {
        let mut data = ListData::new(&self.engine, Some(selection));
        data.set_label(&self.engine, self.label.clone());
        if let Some(describe) = &self.description {
            describe(&self.engine, &mut data);
        }
        if let Some(option) = &self.option {
            option(
                &self.engine,
                &mut data,
                mirror,
                query,
                self.disabled.clone(),
            );
        }
        data
    }
}

fn option_setup<T: 'static, K: Clone + Eq + Hash + 'static>(
    option: OptionView<T>,
) -> OptionSetup<T, K> {
    Rc::new(move |engine, data, mirror, query, disabled| {
        let option = option.clone();
        let make: ItemView<T, K> = Rc::new(move |row, key: &K| {
            let key = key.clone();
            let state = OptionState {
                selected: Rc::new(move || mirror.with(|keys| keys.contains(&key))),
                query,
            };
            option(row, state)
        });
        data.set_view(engine, make, disabled);
    })
}

fn describe_setup<T: 'static, K: Clone + Eq + Hash + 'static>(
    description: Description<T>,
) -> DescribeSetup<T, K> {
    Rc::new(move |engine, data| data.set_description(engine, description.clone()))
}

fn value_setup<T: 'static, K: Clone + Eq + Hash + 'static>(make: ValueView<T>) -> ValueSetup<T, K> {
    Rc::new(move |engine, cx, key| {
        let mut handle = None;
        let node = cx.mount_child(|| {
            let row = engine.row(key.clone());
            handle = Some(row);
            make(row)
        });
        handle.map(|row| (node, Box::new(move || row.touch()) as Box<dyn Fn()>))
    })
}

fn labelled<T: 'static, K: Clone + Eq + Hash + 'static>(
    engine: &Engine<T, K>,
    label: &Label<T>,
    wanted: &str,
) -> bool {
    engine.with(|rows| {
        (0..rows.len()).any(|row| {
            rows.item(row)
                .is_some_and(|item| crate::fold::fold(&label(item)) == wanted)
        })
    })
}

/// The values behind the field.
struct Values<K: 'static> {
    shared: Rc<Shared<K>>,
    read: Box<dyn Fn() -> Vec<K>>,
    write: Box<dyn Fn(Vec<K>)>,
    /// The application's keys when last seen.
    seen: Vec<K>,
    chosen: Vec<Chosen>,
    revision: u64,
    /// The mounted value view, its key and how to update it.
    view: Option<(K, Mounted)>,
}

impl<K: Clone + Eq + Hash + 'static> Values<K> {
    fn labels(&self) -> Vec<Chosen> {
        let shared = &self.shared;
        self.seen
            .iter()
            .map(|key| {
                let item = shared.items.label_of(key);
                let mut known = shared.known.borrow_mut();
                if let Some(text) = &item {
                    known.insert(key.clone(), text.clone());
                }
                match item.or_else(|| known.get(key).cloned()) {
                    Some(text) => Chosen { text, known: true },
                    None => match &shared.rules.missing {
                        // What the app says to show is as good as a label.
                        Some(missing) => Chosen {
                            text: missing(key),
                            known: true,
                        },
                        None => Chosen {
                            text: "…".to_owned(),
                            known: false,
                        },
                    },
                }
            })
            .collect()
    }
}

impl<K: Clone + Eq + Hash + 'static> Model for Values<K> {
    fn sync(&mut self, closed: bool) -> bool {
        let shared = self.shared.clone();
        let app = (self.read)();
        let mirror = shared.mirror.get();
        // A change in the mirror is the user's, one in the value the
        // application's.
        if mirror != self.seen {
            if mirror != app {
                (self.write)(mirror);
            }
        } else if app != self.seen {
            shared.mirror.set(app);
        }
        // The application may refuse or change what was written.
        self.seen = reactive::untracked(|| (self.read)());
        if reactive::untracked(|| shared.mirror.with(|m| *m != self.seen)) {
            shared.mirror.set(self.seen.clone());
        }
        let revision = shared.engine.revision();
        if std::mem::replace(&mut self.revision, revision) != revision {
            // An open dropdown takes the changes itself.
            if closed {
                shared.engine.take_changes();
            }
            if let Some((_, (_, touch))) = &self.view {
                touch();
            }
        }
        let chosen = self.labels();
        let changed = chosen != self.chosen;
        self.chosen = chosen;
        changed
    }

    fn chosen(&self) -> &[Chosen] {
        &self.chosen
    }

    fn remove(&mut self, index: usize) {
        self.shared.mirror.update(|keys| {
            if index < keys.len() {
                keys.remove(index);
            }
        });
    }

    fn clear(&mut self) {
        self.shared.mirror.set(Vec::new());
    }

    fn set_query(&mut self, text: &str) {
        self.shared.engine.set_text(text);
    }

    fn end_search(&mut self) {
        // A remote source is asked again at the next opening, not now.
        if self.shared.engine.is_remote() {
            self.shared.engine.cancel_text();
        } else {
            self.shared.engine.set_text("");
        }
    }

    fn busy(&self) -> bool {
        matches!(
            self.shared.engine.status(),
            Status::Loading | Status::LoadingMore
        )
    }

    fn pane(&self, link: Link, searching: bool) -> Box<dyn FnOnce(&mut UiTree) -> NodeId> {
        let shared = self.shared.clone();
        let text = reactive::untracked(|| link.query.get());
        shared.engine.set_text(&text);
        shared.engine.want(text.is_empty());
        Box::new(move |tree| tree.mount(move |tree| build_pane(tree, shared, link, searching)))
    }

    fn view(&mut self, cx: &mut TreeLayoutCx<'_>) -> Option<NodeId> {
        let key = reactive::untracked(|| self.shared.mirror.with(|m| m.first().cloned()));
        let key = key.filter(|key| self.shared.engine.contains(key));
        let Some(key) = key else {
            self.view = None;
            return None;
        };
        if let Some((shown, (node, _))) = &self.view
            && *shown == key
        {
            return Some(*node);
        }
        let mounted = self.shared.items.value_view(cx, &key);
        let node = mounted.as_ref().map(|(node, _)| *node);
        self.view = mounted.map(|mounted| (key, mounted));
        node
    }
}

fn build_pane<K: Clone + Eq + Hash + 'static>(
    tree: &mut UiTree,
    shared: Rc<Shared<K>>,
    link: Link,
    searching: bool,
) -> NodeId {
    let rules = &shared.rules;
    let selection = Selection::Several(Box::new(shared.mirror.bind()));
    let mut data = shared.items.list(selection, shared.mirror, link.query);
    data.single = !shared.many;
    data.keep_missing = true;
    data.checks = shared.many;
    if shared.many {
        data.selector.max = rules.max;
    }
    data.query = Some(link.query);
    data.mark = rules.mark;
    // It opens at what is chosen, unless opened by typing a search.
    let (first, search) = reactive::untracked(|| {
        (
            shared.mirror.with(|keys| keys.first().cloned()),
            !link.query.with(String::is_empty),
        )
    });
    if search {
        // Seen already, so that the highlight stays on the first match.
        data.followed = first;
    } else {
        data.cursor = first;
    }
    let mut model: Box<dyn ListModel> = Box::new(data);
    if let Some(wrap) = rules.wrap {
        let lead = rules.select_all.map(|make| make(&shared, tree));
        let trail = rules.create.map(|make| make(&shared, tree));
        model = wrap(model, lead, trail);
    }
    insert_pane(
        tree,
        model,
        link,
        searching,
        rules.empty.clone(),
        rules.loading.clone(),
        rules.failed.clone(),
    )
}

#[inline(never)]
fn insert_pane(
    tree: &mut UiTree,
    model: Box<dyn ListModel>,
    link: Link,
    searching: bool,
    empty: Option<Slot>,
    loading: Option<Slot>,
    failed: Option<FailedSlot>,
) -> NodeId {
    let mut picker = Picker::new(MAX_ROWS);
    picker.editing = link.editing;
    picker.space = !searching;
    picker.typed = (!searching).then_some(link.typed);
    let style = PaneStyle {
        picker: Some(picker),
        separators: false,
        bare: false,
        ..PaneStyle::default()
    };
    let views = StatusViews {
        empty,
        loading,
        failed,
    };
    ListPane::insert(tree, model, style, views, None)
}

fn wrap(
    model: Box<dyn ListModel>,
    lead: Option<Action>,
    trail: Option<Action>,
) -> Box<dyn ListModel> {
    Box::new(WithActions::new(model, lead, trail))
}

fn localized(tree: &UiTree, message: Message) -> String {
    match tree.language_tag() {
        Some(_) => tree.localization().message(message).to_owned(),
        None => String::new(),
    }
}

/// The keys of the enabled rows the search shows.
fn offered<K: Clone + Eq + Hash + 'static>(shared: &Shared<K>) -> Vec<K> {
    let mut keys = Vec::new();
    shared.engine.with_keys(&mut |rows| {
        keys = (0..rows.len())
            .filter(|&row| rows.is_enabled(row))
            .filter_map(|row| rows.key(row).cloned())
            .collect();
    });
    keys
}

fn all_of<K: Clone + Eq + Hash + 'static>(shared: &Shared<K>, keys: &[K]) -> CheckState {
    let chosen: FxHashSet<K> = shared.mirror.with(|m| m.iter().cloned().collect());
    match keys.iter().filter(|key| chosen.contains(key)).count() {
        0 => CheckState::Unchecked,
        n if n == keys.len() => CheckState::Checked,
        _ => CheckState::Mixed,
    }
}

fn select_all_command<K: Clone + Eq + Hash + 'static>(
    shared: &Rc<Shared<K>>,
    tree: &UiTree,
) -> Action {
    let text = localized(tree, Message::SelectAll);
    let (state, run) = (shared.clone(), shared.clone());
    Action {
        text: Box::new(move || Some(text.clone())),
        check: Some(Box::new(move || all_of(&state, &offered(&state)))),
        run: Box::new(move || {
            let keys = offered(&run);
            let clear = reactive::untracked(|| all_of(&run, &keys)) == CheckState::Checked;
            let max = run.rules.max;
            run.mirror.update(|chosen| {
                if clear {
                    let gone: FxHashSet<&K> = keys.iter().collect();
                    chosen.retain(|key| !gone.contains(key));
                } else {
                    let mut have: FxHashSet<K> = chosen.iter().cloned().collect();
                    for key in keys {
                        if chosen.len() < max && have.insert(key.clone()) {
                            chosen.push(key);
                        }
                    }
                }
            });
        }),
    }
}

/// The key "Create" would add, when the text names nothing that exists.
fn creatable<K: Clone + Eq + Hash + 'static>(shared: &Shared<K>, text: &str) -> Option<K> {
    if text.is_empty() {
        return None;
    }
    let key = (shared.rules.custom.as_ref()?)(text)?;
    let wanted = crate::fold::fold(text);
    let exists = shared.engine.contains(&key) || shared.items.labelled(&wanted);
    (!exists && !shared.mirror.with(|m| m.contains(&key))).then_some(key)
}

fn create_command<K: Clone + Eq + Hash + 'static>(shared: &Rc<Shared<K>>, tree: &UiTree) -> Action {
    let template = localized(tree, Message::Create);
    let (shown, run) = (shared.clone(), shared.clone());
    Action {
        text: Box::new(move || {
            let text = shown.query.get();
            let text = text.trim();
            creatable(&shown, text).map(|_| template.replace("{}", text))
        }),
        check: None,
        run: Box::new(move || {
            let text = reactive::untracked(|| run.query.get());
            let text = text.trim();
            let Some(key) = reactive::untracked(|| creatable(&run, text)) else {
                return;
            };
            run.known.borrow_mut().insert(key.clone(), text.to_owned());
            if run.many {
                run.mirror.update(|keys| {
                    if keys.len() < run.rules.max {
                        keys.push(key);
                    }
                });
                run.query.set(String::new());
            } else {
                run.mirror.set(vec![key]);
            }
        }),
    }
}

struct Search<T> {
    editor: fn(RwSignal<String>) -> Box<dyn search::Editor>,
    matcher: MakeMatcher<T>,
    /// Whether a longer text only removes matches.
    narrows: bool,
}

fn matcher<T: 'static>(label: Label<T>) -> Matcher<T> {
    let finder = std::cell::RefCell::new(crate::fold::Finder::default());
    Rc::new(move |item, text| finder.borrow_mut().matches(text, [label(item)]))
}

/// The state of a [`Select`] that has no rules yet, so
/// [`selected_many`](Select::selected_many) can still be called.
pub struct NoRules;

/// The state of a [`Select`] after [`validate`](Select::validate),
/// [`required`](Select::required) or [`on_change`](Select::on_change).
pub struct HasRules;

/// Implemented by [`NoRules`] only. Sealed.
#[diagnostic::on_unimplemented(
    message = "call `selected_many` before `validate`, `required` and `on_change`",
    label = "a rule or `on_change` was already added to this select",
    note = "those receive the value, so it has to be a `Vec` from the start"
)]
pub trait BeforeRules: sealed::Sealed {}

impl sealed::Sealed for NoRules {}
impl sealed::Sealed for HasRules {}
impl BeforeRules for NoRules {}

/// A field that opens a list of items. Create with [`select`] or [`select_of`].
///
/// `V` is the value it writes: `Option<K>`, or `Vec<K>` after
/// [`selected_many`](Select::selected_many).
///
/// `R` says whether rules were added, and is only ever named by code that
/// stores a half built select.
pub struct Select<T: 'static, K: 'static, V: 'static = Option<K>, R = NoRules> {
    rules: PhantomData<R>,
    modifiers: sagui_core::tree::Modifiers,
    engine: Box<dyn FnOnce() -> Engine<T, K>>,
    config: Config<T, K>,
    filter: Option<Predicate<T>>,
    group: Option<Grouping<T>>,
    value: Option<Binding<V>>,
    options: InputOptions<V>,
    placeholder: TextSource,
    style: crate::textbox::InputRestyle,
    clearable: bool,
    search: Option<Search<T>>,
    chips: Option<fn(usize) -> Box<dyn chips::Strip>>,
    chip_rows: usize,
}

/// A field that opens a list of the items of `source`: a `Vec` signal or memo,
/// or a [`remote`](crate::remote) loader. `key` identifies an item, and keys
/// must be unique.
///
/// Give it [`label`](Select::label) and [`selected`](Select::selected). The
/// chosen key stays when its item is not among the current items, shown with the
/// label it had, or [`missing_label`](Select::missing_label).
///
/// A [`remote`](crate::remote) source is asked at the first opening or typing,
/// not before, unless it [`preload`](crate::Remote::preload)s. A chosen key
/// shows [`missing_label`](Select::missing_label) until its item arrives.
///
/// Enter, Space, an arrow, Alt+Down or F4 open it, and typing opens it at the
/// item that starts with what was typed. Tab closes it and moves on.
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::select;
/// let countries = signal(vec![(55u32, "Brazil".to_owned())]);
/// let country = signal(None::<u32>);
/// let view = select(countries, |c| c.0)
///     .label(|c| &c.1)
///     .field_label("Country")
///     .search()
///     .selected(country);
/// ```
///
/// # Panics
///
/// When two items of a local source have the same key.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn select<T: 'static, K: Clone + Eq + Hash + 'static>(
    source: impl IntoSource<T> + 'static,
    key: impl Fn(&T) -> K + 'static,
) -> Select<T, K> {
    Select {
        rules: PhantomData,
        modifiers: Default::default(),
        engine: Box::new(move || Engine::new(source, key)),
        config: Config {
            label: crate::radio::own_text(),
            disabled: None,
            option: None,
            description: None,
            value_view: None,
            labelled: None,
            rules: Rules::default(),
        },
        filter: None,
        group: None,
        value: None,
        options: InputOptions::default(),
        placeholder: TextSource::Static(String::new()),
        style: None,
        clearable: false,
        search: None,
        chips: None,
        chip_rows: 2,
    }
}

/// A [`select`] over items that describe themselves, see [`Choice`].
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::select_of;
/// let size = signal(None::<&'static str>);
/// let view = select_of(signal(vec!["Small", "Large"])).selected(size);
/// ```
///
/// # Panics
///
/// When two items of a local source have the same key.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn select_of<T: Choice>(source: impl IntoSource<T> + 'static) -> Select<T, T::Key> {
    let mut select = select(source, T::key).format_label(|item| item.label().into_owned());
    select.config.disabled = Some(Rc::new(T::disabled));
    select.config.description = Some(describe_setup(Rc::new(|item: &T| {
        item.description().map(Cow::into_owned)
    })));
    select.group = Some(Grouping::new(Rc::new(|item: &T| {
        item.group().map(Cow::into_owned).unwrap_or_default()
    })));
    select
}

impl<T: 'static, K: Clone + Eq + Hash + 'static, R> Select<T, K, Option<K>, R> {
    /// The chosen key.
    #[inline(never)]
    pub fn selected(mut self, value: impl Bind<Option<K>>) -> Self {
        self.value = Some(value.bind());
        self
    }

    /// Several items, kept in the order they were chosen and shown as chips in
    /// the field. The dropdown stays open while choosing. Backspace highlights
    /// the last chip, then removes it.
    ///
    /// Call it before [`validate`](Self::validate),
    /// [`required`](Self::required) and [`on_change`](Self::on_change), which
    /// then get the `Vec`. The other order does not compile:
    ///
    /// ```compile_fail
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::select_of;
    /// let chosen = signal(Vec::<u32>::new());
    /// let view = select_of(signal(vec![1u32]))
    ///     .required()
    ///     .selected_many(chosen);
    /// ```
    pub fn selected_many(self, value: impl Bind<Vec<K>>) -> Select<T, K, Vec<K>>
    where
        R: BeforeRules,
    {
        // There are no rules or handlers to carry over.
        let old = self.options;
        let mut options = InputOptions::default();
        options.label = old.label;
        options.hint = old.hint;
        options.error = old.error;
        Select {
            rules: PhantomData,
            modifiers: self.modifiers,
            engine: self.engine,
            config: self.config,
            filter: self.filter,
            group: self.group,
            value: Some(value.bind()),
            options,
            placeholder: self.placeholder,
            style: self.style,
            clearable: self.clearable,
            search: self.search,
            chips: Some(chips::strip),
            chip_rows: self.chip_rows,
        }
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static, V: SelectValue<K>, R> Select<T, K, V, R> {
    common_modifiers!();
    common_size!();
    common_width!();
    common_height!();

    /// The text of an item, borrowed from it. Strings need none.
    #[inline(never)]
    pub fn label(self, f: impl Fn(&T) -> &str + 'static) -> Self {
        self.format_label(move |item| f(item).to_owned())
    }

    /// Like [`label`](Self::label) for computed text.
    #[inline(never)]
    pub fn format_label(mut self, f: impl Fn(&T) -> String + 'static) -> Self {
        self.config.label = Rc::new(f);
        self
    }

    /// Shown muted while nothing is chosen.
    #[inline(never)]
    pub fn placeholder(mut self, text: impl IntoTextSource) -> Self {
        self.placeholder = text.into_text_source();
        self
    }

    crate::textbox::input_style_method!(style);

    /// Hides local items the function rejects. Signals it reads are tracked.
    #[inline(never)]
    pub fn filter(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        self.filter = Some(Rc::new(f));
        self
    }

    /// Items that are listed but cannot be chosen.
    #[inline(never)]
    pub fn disabled_if(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        self.config.disabled = Some(Rc::new(f));
        self
    }

    /// Puts items with the same text under a heading that stays at the top while
    /// they scroll.
    #[inline(never)]
    pub fn group_by<S: Into<String>>(mut self, f: impl Fn(&T) -> S + 'static) -> Self {
        self.group = Some(Grouping::new(Rc::new(move |item| f(item).into())));
        self
    }

    /// Shows each item of the dropdown with a view of your own. It gets a
    /// [`Row`] to read the item through and an [`OptionState`]. Keep
    /// [`label`](Self::label) set: it is the item's accessible name, what typing
    /// matches and what the closed field shows.
    #[inline(never)]
    pub fn option<W: View + 'static>(
        mut self,
        f: impl Fn(Row<T>, OptionState) -> W + 'static,
    ) -> Self {
        self.config.option = Some(option_setup(Rc::new(move |row, state| {
            f(row, state).boxed()
        })));
        self
    }

    /// Shows the chosen item in the closed field with a view of your own. Only
    /// for one item, and only while the item is among the items.
    #[inline(never)]
    pub fn value_view<W: View + 'static>(mut self, f: impl Fn(Row<T>) -> W + 'static) -> Self {
        self.config.value_view = Some(value_setup(Rc::new(move |row| f(row).boxed())));
        self
    }

    /// Shown in the dropdown when there is nothing to list, instead of "No
    /// items".
    #[inline(never)]
    pub fn empty<W: View + 'static>(mut self, f: impl Fn() -> W + 'static) -> Self {
        self.config.rules.empty = Some(Rc::new(move || f().boxed()));
        self
    }

    /// Shown in the dropdown while items load, instead of "Loading…".
    #[inline(never)]
    pub fn loading<W: View + 'static>(mut self, f: impl Fn() -> W + 'static) -> Self {
        self.config.rules.loading = Some(Rc::new(move || f().boxed()));
        self
    }

    /// Shown in the dropdown when loading failed, with the message (localized
    /// when the loader gave none) and a function that tries again. Enter tries
    /// again too while nothing is listed. Default: the message and a Retry
    /// button.
    #[inline(never)]
    pub fn failed<W: View + 'static>(
        mut self,
        f: impl Fn(String, Rc<dyn Fn()>) -> W + 'static,
    ) -> Self {
        self.config.rules.failed = Some(Rc::new(move |message, retry| f(message, retry).boxed()));
        self
    }

    /// The text for a chosen key whose item has not been seen, such as a value
    /// read from a database before its page is loaded. Default: "…".
    #[inline(never)]
    pub fn missing_label(mut self, f: impl Fn(&K) -> String + 'static) -> Self {
        self.config.rules.missing = Some(Rc::new(f));
        self
    }

    /// Type in the field to search, ignoring case and accents. Local items are
    /// filtered, a remote source gets the text in its query.
    #[inline(never)]
    pub fn search(mut self) -> Self {
        if self.search.is_none() {
            self.search = Some(Search {
                editor: search::editor,
                matcher: Box::new(matcher),
                narrows: true,
            });
            self.config.rules.mark = Some(crate::fold::find);
        }
        self
    }

    /// [`search`](Self::search) with your own rule for local items. The text is
    /// in lower case.
    #[inline(never)]
    pub fn search_by(mut self, f: impl Fn(&T, &str) -> bool + 'static) -> Self {
        self = self.search();
        if let Some(search) = &mut self.search {
            search.matcher = Box::new(move |_| Rc::new(f));
            search.narrows = false;
        }
        self
    }

    /// A button that removes the choice, also on the Delete key.
    #[inline(never)]
    pub fn clearable(mut self) -> Self {
        self.clearable = true;
        self
    }

    /// Offers to make an item from the searched text, as a last row "Create
    /// “text”". The function returns the key for the text, or `None` to refuse
    /// it; add the item to your source from [`on_change`](Self::on_change).
    /// Turns [`search`](Self::search) on.
    #[inline(never)]
    pub fn allow_custom(mut self, f: impl Fn(&str) -> Option<K> + 'static) -> Self {
        self = self.search();
        self.config.rules.custom = Some(Rc::new(f));
        self.config.rules.create = Some(create_command);
        self.config.labelled = Some(labelled::<T, K>);
        self.config.rules.wrap = Some(wrap);
        self
    }

    /// The most items that can be chosen with
    /// [`selected_many`](Self::selected_many). The others are disabled then.
    #[inline(never)]
    pub fn max_selected(mut self, items: usize) -> Self {
        self.config.rules.max = items;
        self
    }

    /// With [`selected_many`](Self::selected_many), a first row that chooses or
    /// removes every item the search shows. A remote source only offers the
    /// loaded ones.
    #[inline(never)]
    pub fn select_all(mut self) -> Self {
        self.config.rules.select_all = Some(select_all_command);
        self.config.rules.wrap = Some(wrap);
        self
    }

    /// How many rows of chips the field grows to before it shows "+3"
    /// (default 2).
    #[inline(never)]
    pub fn max_chip_rows(mut self, rows: usize) -> Self {
        self.chip_rows = rows;
        self
    }

    /// The caption of the control. ([`label`](Self::label) names the items.)
    #[inline(never)]
    pub fn field_label(mut self, text: impl IntoTextSource) -> Self {
        self.options.label = Some(crate::stack::caption(text));
        self
    }

    /// Text under the field.
    #[inline(never)]
    pub fn hint(mut self, text: impl IntoTextSource) -> Self {
        self.options.hint = Some(text.into_text_source());
        self
    }

    /// An error from outside, such as from a server.
    #[inline(never)]
    pub fn validation_error(mut self, error: impl IntoReactive<Option<ValidationError>>) -> Self {
        self.options.error = Some(error.into_reactive());
        self
    }
}

// Rules and handlers receive the value, so they close the way to changing its type.
impl<T: 'static, K: Clone + Eq + Hash + 'static, V: SelectValue<K>, R> Select<T, K, V, R> {
    /// Rejects an empty value and marks the field as required.
    pub fn required(mut self) -> Select<T, K, V, HasRules> {
        self.options.require(|value| value.keys().is_empty());
        self.ruled()
    }

    /// Rejects the values for which `f` returns an error: a `String`, a `&str`,
    /// a locale `Message` or a [`ValidationError`]. Rules run in the order they
    /// are added and the first error is shown.
    pub fn validate<E: Into<ValidationError>>(
        mut self,
        f: impl Fn(&V) -> Result<(), E> + 'static,
    ) -> Select<T, K, V, HasRules> {
        self.options
            .validator
            .push(Box::new(move |value| f(value).map_err(Into::into)));
        self.ruled()
    }

    /// A check that takes time, such as asking a server. See
    /// [`TextBox::validate_async`](crate::TextBox::validate_async).
    pub fn validate_async(
        mut self,
        check: impl Fn(&V, ValidationReply) + 'static,
    ) -> Select<T, K, V, HasRules> {
        self.options.check_later(check);
        self.ruled()
    }

    /// Called when the user changes the value.
    pub fn on_change(self, mut f: impl FnMut(V) + 'static) -> Select<T, K, V, HasRules> {
        self.on_change_with(move |value, _| f(value))
    }

    /// [`on_change`](Self::on_change) with the event context.
    pub fn on_change_with(
        mut self,
        f: impl FnMut(V, &mut Cx<'_>) + 'static,
    ) -> Select<T, K, V, HasRules> {
        self.options.change = Some(Box::new(f));
        self.ruled()
    }

    fn ruled(self) -> Select<T, K, V, HasRules> {
        Select {
            rules: PhantomData,
            modifiers: self.modifiers,
            engine: self.engine,
            config: self.config,
            filter: self.filter,
            group: self.group,
            value: self.value,
            options: self.options,
            placeholder: self.placeholder,
            style: self.style,
            clearable: self.clearable,
            search: self.search,
            chips: self.chips,
            chip_rows: self.chip_rows,
        }
    }
}

struct FieldProps {
    modifiers: sagui_core::tree::Modifiers,
    placeholder: TextSource,
    style: crate::textbox::InputRestyle,
    clearable: bool,
    chips: Option<fn(usize) -> Box<dyn chips::Strip>>,
    chip_rows: usize,
}

#[inline(never)]
fn make_field(
    tree: &mut UiTree,
    values: Box<dyn Model>,
    query: RwSignal<String>,
    editor: Option<Box<dyn search::Editor>>,
    props: &mut FieldProps,
) -> (SelectField, Rc<Cell<bool>>) {
    let link = Link {
        query,
        editing: Rc::default(),
        typed: signal((0, ' ')),
    };
    let invalid = Rc::new(Cell::new(false));
    let mut field = SelectField::new(
        tree,
        values,
        link,
        Open::new(),
        editor,
        props.chips.map(|strip| strip(props.chip_rows)),
        props.clearable,
        std::mem::replace(&mut props.placeholder, TextSource::Static(String::new())),
    );
    field.invalid = invalid.clone();
    field.style = props.style.take();
    (field, invalid)
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn finish_select<K: Clone + Eq + Hash + 'static, V: SelectValue<K>>(
    tree: &mut UiTree,
    engine: Keyed<K>,
    items: Box<dyn Items<K>>,
    rules: Rules<K>,
    query: RwSignal<String>,
    editor: Option<Box<dyn search::Editor>>,
    value: Option<Binding<V>>,
    mut options: InputOptions<V>,
    mut props: FieldProps,
) -> NodeId {
    let binding = value.unwrap_or_else(|| signal(V::default()).bind());
    let keys = reactive::untracked(|| binding.get().keys().to_vec());
    let many = props.chips.is_some();
    let shared = Rc::new(Shared {
        engine,
        items,
        mirror: signal(keys.clone()),
        query,
        many,
        rules,
        known: Default::default(),
    });
    let (read, write) = (binding.clone(), binding.clone());
    let values = Box::new(Values {
        shared,
        read: Box::new(move || read.with(|value| value.keys().to_vec())),
        write: Box::new(move |keys| write.set(V::from_keys(keys))),
        seen: keys,
        chosen: Vec::new(),
        revision: 0,
        view: None,
    });
    let (field, invalid) = make_field(tree, values, query, editor, &mut props);
    if options.label.is_some() || options.hint.is_some() {
        options.set_single_line();
    }
    // The field marks itself; no outline around the whole control.
    options.invalid = Some(invalid);
    let id = options.insert(tree, binding, field);
    props.modifiers.apply(tree, id)
}

impl<T: 'static, K: Clone + Eq + Hash + 'static, V: SelectValue<K>, R: 'static> View
    for Select<T, K, V, R>
{
    fn build(self, tree: &mut UiTree) -> NodeId {
        let make = move |tree: &mut UiTree| {
            let engine = (self.engine)();
            engine.set_filter(self.filter);
            engine.set_disabled(self.config.disabled.clone());
            engine.set_group(self.group);
            let query = signal(String::new());
            let mut editor = None;
            if let Some(search) = self.search {
                engine.set_matcher(Some((search.matcher)(self.config.label.clone())));
                if search.narrows {
                    engine.set_narrowing();
                }
                editor = Some((search.editor)(query));
            }
            engine.start_lazy();
            let config = self.config;
            let keyed = Keyed::clone(&engine);
            let items: Box<dyn Items<K>> = Box::new(Typed {
                engine,
                label: config.label,
                disabled: config.disabled,
                option: config.option,
                description: config.description,
                value_view: config.value_view,
                labelled: config.labelled,
            });
            let props = FieldProps {
                modifiers: self.modifiers,
                placeholder: self.placeholder,
                style: self.style,
                clearable: self.clearable,
                chips: self.chips,
                chip_rows: self.chip_rows,
            };
            finish_select(
                tree,
                keyed,
                items,
                config.rules,
                query,
                editor,
                self.value,
                self.options,
                props,
            )
        };
        crate::mount_out_of_line(tree, Box::new(make))
    }
}
