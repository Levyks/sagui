//! `select`: a field that opens a list of items, over the shared data engine.
//!
//! Only the builder and the value it is bound to name a type. Search, chips, "Select all" and custom items are reached through
//! function pointers set by their builder methods, so a plain select does not
//! link them.

mod actions;
mod chips;
mod choice;
mod field;
pub(crate) mod search;
pub(crate) mod suggest;

pub use choice::Choice;

use crate::repeated::Made;
use crate::{
    CheckState,
    engine::{
        AnyKey, AnyRow, Engine, Grouping, IntoSource, Matcher, Names, Predicate, Read, Row, Rules,
        Selection, Status, mount_row, named, reader, several, typed,
    },
    form::{InputOptions, ValidationReply},
    label::{IntoTextSource, TextSource},
    list::{ListData, ListModel, ListPane, Mark, PaneStyle, Picker, RowView, Rows},
    status::StatusViews,
};
use actions::{Action, WithActions};
use field::{Chosen, Link, Model, Open, SelectField};
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::{
    id::NodeId,
    localization::Message,
    reactive::{self, Bind, Binding, IntoReactive, RwSignal, ValidationError, signal},
    tree::{AnyView, Cx, Modifiers, TreeLayoutCx, UiTree, View, ViewExt},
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

type Slot = RcFn<dyn Fn() -> AnyView>;
type FailedSlot = RcFn<dyn Fn(String, std::rc::Rc<dyn Fn()>) -> AnyView>;
type ValueView = RcFn<dyn Fn(AnyRow) -> AnyView>;
type Missing = RcFn<dyn Fn(AnyKey) -> Option<String>>;
/// Makes the key for a text. Without `true` it only tells what stands for one
/// that was made before.
type Custom = RcFn<dyn Fn(&str, bool) -> Option<AnyKey>>;
type MakeMatcher = Box<dyn FnOnce(Read<String>) -> Matcher>;
type MakeEngine = Box<dyn FnOnce(Rules) -> Engine>;
type MakeCommand = fn(&Rc<Shared>, &UiTree) -> Action;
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
    selected: RcFn<dyn Fn() -> bool>,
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

type OptionView = RcFn<dyn Fn(AnyRow, OptionState) -> AnyView>;
/// Makes the view of [`Select::option`] for the rows of a pane. Only the builder
/// method names it, so a select without one does not link it.
type MakeOption = fn(OptionView, RwSignal<Vec<AnyKey>>, RwSignal<String>) -> RowView;

/// How the items behave, set by the builder.
struct Config {
    label: Read<String>,
    disabled: Option<Predicate>,
    option: Option<(OptionView, MakeOption)>,
    description: Option<Read<Option<String>>>,
    value_view: Option<ValueView>,
    missing: Option<Missing>,
    custom: Option<Custom>,
    max: usize,
    select_all: Option<MakeCommand>,
    create: Option<MakeCommand>,
    wrap: Option<Wrap>,
    mark: Option<Mark>,
    empty: Option<Slot>,
    loading: Option<Slot>,
    failed: Option<FailedSlot>,
}

/// What the field, the pane and the command rows share.
struct Shared {
    engine: Engine,
    /// The chosen keys as the widget sees them, ahead of the application's
    /// value until the field applies them.
    mirror: RwSignal<Vec<AnyKey>>,
    query: RwSignal<String>,
    many: bool,
    config: Box<Config>,
    /// Labels of keys that were chosen, for when their item is gone.
    known: RefCell<sagui_core::map::Map<AnyKey, String>>,
}

/// A mounted value view and how to tell it that its item changed.
type Mounted = (NodeId, BoxFn<dyn Fn()>);

impl Shared {
    /// The text of the item with this key, shown or not.
    fn label_of(&self, key: AnyKey) -> Option<String> {
        let mut label = None;
        self.engine
            .item_of(key, &mut |item| label = Some((self.config.label)(item)));
        label
    }

    /// What the rows of a dropdown pane show.
    fn rows(&self) -> Rows {
        let rules = &self.config;
        Rows {
            label: Some(rules.label.clone()),
            description: rules.description.clone(),
            view: rules
                .option
                .as_ref()
                .map(|(view, make)| make(view.clone(), self.mirror, self.query)),
            disabled: rules.disabled.clone(),
            ..Rows::default()
        }
    }
}

fn make_option(
    option: OptionView,
    mirror: RwSignal<Vec<AnyKey>>,
    query: RwSignal<String>,
) -> RowView {
    RowView::new(RcFn::new(Rc::new(move |row, key: AnyKey| {
        let state = OptionState {
            selected: RcFn::new(Rc::new(move || mirror.with(|keys| keys.contains(&key)))),
            query,
        };
        option(row, state)
    })))
}

/// The values behind the field.
struct Values {
    shared: Rc<Shared>,
    read: BoxFn<dyn Fn() -> Vec<AnyKey>>,
    write: BoxFn<dyn Fn(Vec<AnyKey>)>,
    /// The application's keys when last seen.
    seen: Vec<AnyKey>,
    chosen: Vec<Chosen>,
    revision: u64,
    /// The mounted value view, its key and how to update it.
    view: Option<(AnyKey, Mounted)>,
}

impl Values {
    fn labels(&self) -> Vec<Chosen> {
        let shared = &self.shared;
        self.seen
            .iter()
            .map(|&key| {
                let item = shared.label_of(key);
                let mut known = shared.known.borrow_mut();
                if let Some(text) = &item {
                    known.insert(key, text.clone());
                }
                match item.or_else(|| known.get(&key).cloned()) {
                    Some(text) => Chosen { text, known: true },
                    None => match &shared.config.missing {
                        // What the app says to show is as good as a label.
                        Some(missing) => Chosen {
                            text: missing(key).unwrap_or_default(),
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

impl Model for Values {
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
        let now = reactive::untracked(|| (self.read)());
        let before = std::mem::replace(&mut self.seen, now);
        if reactive::untracked(|| shared.mirror.with(|m| *m != self.seen)) {
            shared.mirror.set(self.seen.clone());
        }
        for key in before {
            shared.engine.release(key);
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
        let key = reactive::untracked(|| self.shared.mirror.with(|m| m.first().copied()));
        let key = key.filter(|&key| self.shared.engine.contains(key));
        let Some(key) = key else {
            self.view = None;
            return None;
        };
        if let Some((shown, (node, _))) = &self.view
            && *shown == key
        {
            return Some(*node);
        }
        let make = self.shared.config.value_view.as_ref()?;
        let mounted = mount_row(cx, self.shared.engine.reads(key), &**make);
        let node = mounted.0;
        self.view = Some((key, mounted));
        Some(node)
    }
}

fn build_pane(tree: &mut UiTree, shared: Rc<Shared>, link: Link, searching: bool) -> NodeId {
    let rules = &shared.config;
    let selection = Selection::Several(several(shared.mirror.bind(), &Names::new()));
    let mut data = ListData::new(shared.engine.clone(), shared.rows(), Some(selection));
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
            shared.mirror.with(|keys| keys.first().copied()),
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
fn offered(shared: &Shared) -> Vec<AnyKey> {
    let mut keys = Vec::new();
    shared
        .engine
        .with_keys(&mut |rows| keys = rows.enabled(0..rows.len()));
    keys
}

fn all_of(shared: &Shared, keys: &[AnyKey]) -> CheckState {
    let chosen: sagui_core::map::Set<AnyKey> = shared.mirror.with(|m| m.iter().copied().collect());
    match keys.iter().filter(|key| chosen.contains(key)).count() {
        0 => CheckState::Unchecked,
        n if n == keys.len() => CheckState::Checked,
        _ => CheckState::Mixed,
    }
}

fn select_all_command(shared: &Rc<Shared>, tree: &UiTree) -> Action {
    let text = localized(tree, Message::SelectAll);
    let (state, run) = (shared.clone(), shared.clone());
    Action {
        text: BoxFn::new(Box::new(move || Some(text.clone()))),
        check: Some(BoxFn::new(Box::new(move || {
            all_of(&state, &offered(&state))
        }))),
        run: BoxFn::new(Box::new(move || {
            let keys = offered(&run);
            let clear = reactive::untracked(|| all_of(&run, &keys)) == CheckState::Checked;
            let max = run.config.max;
            run.mirror.update(|chosen| {
                if clear {
                    let gone: sagui_core::map::Set<AnyKey> = keys.into_iter().collect();
                    chosen.retain(|key| !gone.contains(key));
                } else {
                    let mut have: sagui_core::map::Set<AnyKey> = chosen.iter().copied().collect();
                    for key in keys {
                        if chosen.len() < max && have.insert(key) {
                            chosen.push(key);
                        }
                    }
                }
            });
        })),
    }
}

/// The key "Create" would add, when the text names nothing that exists.
fn creatable(shared: &Shared, text: &str, make: bool) -> Option<AnyKey> {
    if text.is_empty() {
        return None;
    }
    let key = (shared.config.custom.as_ref()?)(text, make)?;
    let wanted = crate::fold::fold(text);
    let mut exists = shared.engine.contains(key);
    shared.engine.with(&mut |rows| {
        exists = exists
            || (0..rows.len()).any(|row| {
                rows.item(row)
                    .is_some_and(|item| crate::fold::fold(&(shared.config.label)(item)) == wanted)
            });
    });
    (!exists && !shared.mirror.with(|m| m.contains(&key))).then_some(key)
}

fn create_command(shared: &Rc<Shared>, tree: &UiTree) -> Action {
    let template = localized(tree, Message::Create);
    let (shown, run) = (shared.clone(), shared.clone());
    Action {
        text: BoxFn::new(Box::new(move || {
            let text = shown.query.get();
            let text = text.trim();
            creatable(&shown, text, false).map(|_| template.replace("{}", text))
        })),
        check: None,
        run: BoxFn::new(Box::new(move || {
            let text = reactive::untracked(|| run.query.get());
            let text = text.trim();
            let Some(key) = reactive::untracked(|| creatable(&run, text, true)) else {
                return;
            };
            run.known.borrow_mut().insert(key, text.to_owned());
            if run.many {
                run.mirror.update(|keys| {
                    if keys.len() < run.config.max {
                        keys.push(key);
                    }
                });
                run.query.set(String::new());
            } else {
                run.mirror.set(vec![key]);
            }
        })),
    }
}

struct Search {
    editor: fn(RwSignal<String>) -> Box<dyn search::Editor>,
    matcher: MakeMatcher,
    /// Whether a longer text only removes matches.
    narrows: bool,
}

fn matcher(label: Read<String>) -> Matcher {
    let finder = std::cell::RefCell::new(crate::fold::Finder::default());
    RcFn::new(Rc::new(move |item, text| {
        finder.borrow_mut().matches(text, [label(item)])
    }))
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
    plain: Box<Plain>,
    value: Box<Value<V>>,
    names: Names<K>,
    item: PhantomData<fn(T) -> T>,
    rules: PhantomData<R>,
}

/// What was said about the value.
struct Value<V: 'static> {
    binding: Option<Binding<V>>,
    options: InputOptions<V>,
}

/// What was said about a select, apart from its value.
#[doc(hidden)]
pub struct Plain {
    modifiers: Modifiers,
    engine: MakeEngine,
    config: Box<Config>,
    filter: Option<Predicate>,
    group: Option<Grouping>,
    placeholder: TextSource,
    style: crate::textbox::InputRestyle,
    clearable: bool,
    search: Option<Search>,
    chips: Option<fn(usize) -> Box<dyn chips::Strip>>,
    chip_rows: usize,
}

// For the modifiers every view has.
impl<T, K, V, R> std::ops::Deref for Select<T, K, V, R> {
    type Target = Plain;

    fn deref(&self) -> &Plain {
        &self.plain
    }
}

impl<T, K, V, R> std::ops::DerefMut for Select<T, K, V, R> {
    fn deref_mut(&mut self) -> &mut Plain {
        &mut self.plain
    }
}

impl Plain {
    #[inline(never)]
    #[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
    fn new(label: Read<String>, engine: MakeEngine) -> Box<Self> {
        Box::new(Self {
            modifiers: Default::default(),
            engine,
            config: Box::new(Config {
                label,
                disabled: None,
                option: None,
                description: None,
                value_view: None,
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
            }),
            filter: None,
            group: None,
            placeholder: TextSource::Static(String::new()),
            style: None,
            clearable: false,
            search: None,
            chips: None,
            chip_rows: 2,
        })
    }
}

/// A field that opens a list of the items of `source`: a `Vec` signal or memo,
/// or a [`remote`](crate::remote) loader. `key` identifies an item, and keys
/// should be unique. Of items with the same key all are listed, and the field shows
/// the first for any of them.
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
#[cfg_attr(debug_assertions, track_caller)]
pub fn select<T: 'static, K: Clone + Eq + Hash + 'static>(
    source: impl IntoSource<T> + 'static,
    key: impl Fn(&T) -> K + 'static,
) -> Select<T, K> {
    let names = Names::new();
    let key = named(key, &names);
    let made = Made::here("select");
    Select {
        plain: Plain::new(
            crate::radio::text_of(std::any::type_name::<T>()),
            Box::new(move |mut rules| {
                rules.made = made;
                Engine::new(source, key, rules)
            }),
        ),
        value: Box::new(Value {
            binding: None,
            options: InputOptions::default(),
        }),
        names,
        item: PhantomData,
        rules: PhantomData,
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
#[cfg_attr(debug_assertions, track_caller)]
pub fn select_of<T: Choice>(source: impl IntoSource<T> + 'static) -> Select<T, T::Key> {
    let mut select = select(source, T::key).format_label(|item| item.label().into_owned());
    select.config.disabled = Some(reader(T::disabled));
    select.config.description = Some(reader(|item: &T| item.description().map(Cow::into_owned)));
    select.group = Some(Grouping::new(reader(|item: &T| {
        item.group().map(Cow::into_owned).unwrap_or_default()
    })));
    select
}

impl<T: 'static, K: Clone + Eq + Hash + 'static, R> Select<T, K, Option<K>, R> {
    /// The chosen key.
    #[inline(never)]
    pub fn selected(mut self, value: impl Bind<Option<K>>) -> Self {
        self.value.binding = Some(value.bind());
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
        let mut old = self.value.options;
        let mut options = InputOptions::default();
        options.label = old.label.take();
        options.hint = old.hint.take();
        options.error = old.error.take();
        let mut plain = self.plain;
        plain.chips = Some(chips::strip);
        Select {
            plain,
            value: Box::new(Value {
                binding: Some(value.bind()),
                options,
            }),
            names: self.names,
            item: PhantomData,
            rules: PhantomData,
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
        self.config.label = reader(f);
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
        self.filter = Some(reader(f));
        self
    }

    /// Items that are listed but cannot be chosen.
    #[inline(never)]
    pub fn disabled_if(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        self.config.disabled = Some(reader(f));
        self
    }

    /// Puts items with the same text under a heading that stays at the top while
    /// they scroll.
    #[inline(never)]
    pub fn group_by<S: Into<String>>(mut self, f: impl Fn(&T) -> S + 'static) -> Self {
        self.group = Some(Grouping::new(reader(move |item| f(item).into())));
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
        let view: OptionView = RcFn::new(Rc::new(move |row, state| f(row.of(), state).boxed()));
        self.config.option = Some((view, make_option));
        self
    }

    /// Shows the chosen item in the closed field with a view of your own. Only
    /// for one item, and only while the item is among the items.
    #[inline(never)]
    pub fn value_view<W: View + 'static>(mut self, f: impl Fn(Row<T>) -> W + 'static) -> Self {
        self.config.value_view = Some(RcFn::new(Rc::new(move |row| f(row.of()).boxed())));
        self
    }

    /// Shown in the dropdown when there is nothing to list, instead of "No
    /// items".
    #[inline(never)]
    pub fn empty<W: View + 'static>(mut self, f: impl Fn() -> W + 'static) -> Self {
        self.config.empty = Some(RcFn::new(Rc::new(move || f().boxed())));
        self
    }

    /// Shown in the dropdown while items load, instead of "Loading…".
    #[inline(never)]
    pub fn loading<W: View + 'static>(mut self, f: impl Fn() -> W + 'static) -> Self {
        self.config.loading = Some(RcFn::new(Rc::new(move || f().boxed())));
        self
    }

    /// Shown in the dropdown when loading failed, with the message (localized
    /// when the loader gave none) and a function that tries again. Enter tries
    /// again too while nothing is listed. Default: the message and a Retry
    /// button.
    #[inline(never)]
    pub fn failed<W: View + 'static>(
        mut self,
        f: impl Fn(String, std::rc::Rc<dyn Fn()>) -> W + 'static,
    ) -> Self {
        self.config.failed = Some(RcFn::new(Rc::new(move |message, retry| {
            f(message, retry).boxed()
        })));
        self
    }

    /// The text for a chosen key whose item has not been seen, such as a value
    /// read from a database before its page is loaded. Default: "…".
    #[inline(never)]
    pub fn missing_label(mut self, f: impl Fn(&K) -> String + 'static) -> Self {
        let names = self.names.clone();
        self.config.missing = Some(RcFn::new(Rc::new(move |key| {
            names.get(key).as_ref().map(&f)
        })));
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
            self.config.mark = Some(crate::fold::find);
        }
        self
    }

    /// [`search`](Self::search) with your own rule for local items. The text is
    /// in lower case.
    #[inline(never)]
    pub fn search_by(mut self, f: impl Fn(&T, &str) -> bool + 'static) -> Self {
        self = self.search();
        if let Some(search) = &mut self.search {
            search.matcher =
                Box::new(move |_| RcFn::new(Rc::new(move |item, text| f(typed(item), text))));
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
        let names = self.names.clone();
        self.config.custom = Some(RcFn::new(Rc::new(move |text, make| {
            let key = f(text)?;
            Some(if make {
                names.keep(&key)
            } else {
                names.find(&key)
            })
        })));
        self.config.create = Some(create_command);
        self.config.wrap = Some(wrap);
        self
    }

    /// The most items that can be chosen with
    /// [`selected_many`](Self::selected_many). The others are disabled then.
    #[inline(never)]
    pub fn max_selected(mut self, items: usize) -> Self {
        self.config.max = items;
        self
    }

    /// With [`selected_many`](Self::selected_many), a first row that chooses or
    /// removes every item the search shows. A remote source only offers the
    /// loaded ones.
    #[inline(never)]
    pub fn select_all(mut self) -> Self {
        self.config.select_all = Some(select_all_command);
        self.config.wrap = Some(wrap);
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
        self.value.options.label = Some(crate::stack::caption(text));
        self
    }

    /// Text under the field.
    #[inline(never)]
    pub fn hint(mut self, text: impl IntoTextSource) -> Self {
        self.value.options.hint = Some(text.into_text_source());
        self
    }

    /// An error from outside, such as from a server.
    #[inline(never)]
    pub fn validation_error(mut self, error: impl IntoReactive<Option<ValidationError>>) -> Self {
        self.value.options.error = Some(error.into_reactive());
        self
    }
}

// Rules and handlers receive the value, so they close the way to changing its type.
impl<T: 'static, K: Clone + Eq + Hash + 'static, V: SelectValue<K>, R> Select<T, K, V, R> {
    /// Rejects an empty value and marks the field as required.
    pub fn required(mut self) -> Select<T, K, V, HasRules> {
        self.value.options.require(|value| value.keys().is_empty());
        self.ruled()
    }

    /// Rejects the values for which `f` returns an error: a `String`, a `&str`,
    /// a locale `Message` or a [`ValidationError`]. Rules run in the order they
    /// are added and the first error is shown.
    pub fn validate<E: Into<ValidationError>>(
        mut self,
        f: impl Fn(&V) -> Result<(), E> + 'static,
    ) -> Select<T, K, V, HasRules> {
        self.value
            .options
            .validator
            .push(BoxFn::new(Box::new(move |value| {
                f(value).map_err(Into::into)
            })));
        self.ruled()
    }

    /// A check that takes time, such as asking a server. See
    /// [`TextBox::validate_async`](crate::TextBox::validate_async).
    pub fn validate_async(
        mut self,
        check: impl Fn(&V, ValidationReply) + 'static,
    ) -> Select<T, K, V, HasRules> {
        self.value.options.check_later(check);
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
        self.value.options.change = Some(BoxFn::new(Box::new(f)));
        self.ruled()
    }

    fn ruled(self) -> Select<T, K, V, HasRules> {
        Select {
            plain: self.plain,
            value: self.value,
            names: self.names,
            item: PhantomData,
            rules: PhantomData,
        }
    }
}

/// What the field gets from the builder.
struct Face {
    placeholder: TextSource,
    style: crate::textbox::InputRestyle,
    clearable: bool,
    chips: Option<Box<dyn chips::Strip>>,
}

#[inline(never)]
fn make_field(
    tree: &mut UiTree,
    values: Box<dyn Model>,
    query: RwSignal<String>,
    editor: Option<Box<dyn search::Editor>>,
    face: Face,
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
        face.chips,
        face.clearable,
        face.placeholder,
    );
    field.invalid = invalid.clone();
    field.style = face.style;
    (field, invalid)
}

/// Makes the engine and what shares it. Call inside the scope that owns it.
#[inline(never)]
fn connect(
    plain: Plain,
    keys: Vec<AnyKey>,
) -> (Rc<Shared>, Option<Box<dyn search::Editor>>, Face, Modifiers) {
    let config = plain.config;
    let query = signal(String::new());
    let search = plain.search.map(|search| {
        let matcher = (search.matcher)(config.label.clone());
        (matcher, (search.editor, search.narrows))
    });
    let (matcher, search) = search.unzip();
    let engine = (plain.engine)(Rules {
        filter: plain.filter,
        disabled: config.disabled.clone(),
        group: plain.group,
        matcher,
        ..Rules::default()
    });
    let editor = search.map(|(editor, narrows)| {
        if narrows {
            engine.set_narrowing();
        }
        editor(query)
    });
    engine.start_lazy();
    let shared = Rc::new(Shared {
        engine,
        mirror: signal(keys),
        query,
        many: plain.chips.is_some(),
        config,
        known: Default::default(),
    });
    // What is chosen may have no item, and still has to be written.
    let holder = Rc::downgrade(&shared);
    shared.engine.hold_keys(RcFn::new(Rc::new(move |key| {
        holder.upgrade().is_some_and(|shared| {
            shared.known.borrow().contains_key(&key)
                || shared.mirror.with_untracked(|keys| keys.contains(&key))
        })
    })));
    let face = Face {
        placeholder: plain.placeholder,
        style: plain.style,
        clearable: plain.clearable,
        chips: plain.chips.map(|strip| strip(plain.chip_rows)),
    };
    (shared, editor, face, plain.modifiers)
}

#[inline(never)]
#[allow(clippy::boxed_local)] // Unboxed here, once.
fn build<K: Clone + Eq + Hash + 'static, V: SelectValue<K>>(
    tree: &mut UiTree,
    plain: Box<Plain>,
    value: Box<Value<V>>,
    names: Names<K>,
) -> NodeId {
    let mut options = value.options;
    let binding = value.binding.unwrap_or_else(|| signal(V::default()).bind());
    let (read, known) = (binding.clone(), names.clone());
    let name = move |key: &K| known.keep(key);
    let read = move || read.with(|value| value.keys().iter().map(&name).collect());
    let keys: Vec<AnyKey> = reactive::untracked(&read);
    let (shared, editor, face, modifiers) = connect(*plain, keys.clone());
    let query = shared.query;
    let write = binding.clone();
    let values = Box::new(Values {
        shared,
        read: BoxFn::new(Box::new(read)),
        write: BoxFn::new(Box::new(move |keys| {
            write.set(V::from_keys(
                keys.iter().filter_map(|&key| names.get(key)).collect(),
            ))
        })),
        seen: keys,
        chosen: Vec::new(),
        revision: 0,
        view: None,
    });
    let (field, invalid) = make_field(tree, values, query, editor, face);
    if options.label.is_some() || options.hint.is_some() {
        options.set_single_line();
    }
    // The field marks itself; no outline around the whole control.
    options.invalid = Some(invalid);
    let id = options.insert(tree, binding, field);
    modifiers.apply(tree, id)
}

impl<T: 'static, K: Clone + Eq + Hash + 'static, V: SelectValue<K>, R: 'static> View
    for Select<T, K, V, R>
{
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(move |tree| build(tree, self.plain, self.value, self.names))
    }
}
