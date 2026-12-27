use super::*;
use sagui_core::held::RcFn;
use sagui_core::{
    geometry::{BoxConstraints, Point, Rect, Size},
    id::{NodeId, SignalId},
    platform::UiDispatcher,
    reactive::{Bind, FxHashSet},
    render::{PaintCx, RenderCommand, RenderList},
    tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget},
};
use std::{
    cell::Cell,
    collections::{HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

type Task = Box<dyn FnOnce() + Send>;

/// A host with a queued dispatcher and a manual clock.
struct Host {
    tree: UiTree,
    tasks: Arc<Mutex<VecDeque<Task>>>,
    now: Duration,
}

impl Host {
    fn new() -> Self {
        let tasks = Arc::new(Mutex::new(VecDeque::<Task>::new()));
        let queue = tasks.clone();
        let mut tree = UiTree::new();
        tree.set_dispatcher(UiDispatcher::new(move |task| {
            queue.lock().unwrap().push_back(task)
        }));
        Self {
            tree,
            tasks,
            now: Duration::ZERO,
        }
    }

    /// Builds something inside a mounted view. Mounting again disposes it.
    fn mount<R>(&mut self, build: impl FnOnce() -> R) -> R {
        let mut built = None;
        let root = self.tree.mount(|tree| {
            built = Some(build());
            ().build(tree)
        });
        self.tree.set_root(root);
        self.run();
        built.unwrap()
    }

    fn run(&mut self) {
        loop {
            self.tree.process_reactive_updates();
            let Some(task) = self.tasks.lock().unwrap().pop_front() else {
                break;
            };
            task();
        }
    }

    fn advance(&mut self, ms: u64) {
        self.tree.tick_timers(self.now);
        self.now += Duration::from_millis(ms);
        self.tree.tick_timers(self.now);
        self.run();
    }
}

#[derive(Clone, Debug)]
struct Item {
    id: u32,
    name: String,
}

fn item(id: u32, name: &str) -> Item {
    Item {
        id,
        name: name.to_owned(),
    }
}

fn items(names: &[&str]) -> Vec<Item> {
    names
        .iter()
        .enumerate()
        .map(|(i, name)| item(i as u32 + 1, name))
        .collect()
}

type TestEngine = Engine;

/// A number stands for itself.
fn id(id: u32) -> AnyKey {
    AnyKey(id.into())
}

impl PartialEq<u32> for AnyKey {
    fn eq(&self, other: &u32) -> bool {
        *self == id(*other)
    }
}

impl std::fmt::Debug for AnyKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// [`super::named`] with names of its own.
fn named<T: 'static, K: Clone + Eq + Hash + 'static>(
    key: impl Fn(&T) -> K + 'static,
) -> Rc<dyn KeyOf> {
    super::named(key, &Names::new())
}

/// [`Engine::with`] that gives something back.
trait Look {
    fn look<R>(&self, f: impl FnOnce(Rows<'_>) -> R) -> R;
}

impl Look for Engine {
    fn look<R>(&self, f: impl FnOnce(Rows<'_>) -> R) -> R {
        let (mut f, mut result) = (Some(f), None);
        self.with(&mut |rows| result = f.take().map(|f| f(rows)));
        result.expect("a source reads its items once")
    }
}

fn matcher(f: impl Fn(&Item, &str) -> bool + 'static) -> Matcher {
    RcFn::new(Rc::new(move |item, text| f(typed(item), text)))
}

fn name_of(item: Option<&AnyItem>) -> &str {
    &typed::<Item>(item.unwrap()).name
}

fn engine(host: &mut Host, source: impl IntoSource<Item>) -> TestEngine {
    host.mount(|| {
        let engine = Engine::new(source, named(|item: &Item| item.id), Rules::default());
        engine.start();
        engine
    })
}

fn names(engine: &TestEngine) -> Vec<String> {
    engine.look(|rows| {
        (0..rows.len())
            .map(|row| {
                rows.item(row)
                    .map_or_else(|| "-".to_owned(), |item| typed::<Item>(item).name.clone())
            })
            .collect()
    })
}

/// What a column of a test sorts by.
enum SortBy {
    Value(Read<SortValue>),
    Compare(Compare),
}

struct Columns(Vec<SortBy>);

impl SortColumns for Columns {
    fn value(&self, column: usize, item: &AnyItem) -> SortValue {
        match &self.0[column] {
            SortBy::Value(value) => value(item),
            SortBy::Compare(_) => unreachable!("a comparison has no value"),
        }
    }

    fn comparer(&self, column: usize) -> Option<&Compare> {
        match &self.0[column] {
            SortBy::Value(_) => None,
            SortBy::Compare(by) => Some(by),
        }
    }
}

/// Changes one rule at a time, which widgets have no need for.
trait Change {
    fn change(&self, change: impl FnOnce(&mut Rules));
    fn set_filter(&self, filter: Option<Predicate>) {
        self.change(|rules| rules.filter = filter);
    }
    fn set_disabled(&self, disabled: Option<Predicate>) {
        self.change(|rules| rules.disabled = disabled);
    }
    fn set_group(&self, group: Option<Grouping>) {
        self.change(|rules| rules.group = group);
    }
    fn set_matcher(&self, matcher: Matcher) {
        self.change(|rules| rules.matcher = Some(matcher));
    }
    fn set_sort(&self, by: Vec<(Sort, SortBy)>);
}

impl Change for TestEngine {
    fn change(&self, change: impl FnOnce(&mut Rules)) {
        let mut rules = self.items.rules.borrow_mut();
        change(&mut rules);
        let now = Asked::of(&rules);
        drop(rules);
        {
            let view = &mut self.keyed.core.borrow_mut().view;
            view.asked = now;
            view.matched = None;
        }
        self.forget_matches();
    }

    fn set_sort(&self, by: Vec<(Sort, SortBy)>) {
        let (sorts, columns): (Vec<_>, Vec<_>) = by.into_iter().unzip();
        let sorters = sorts.into_iter().enumerate().map(|(column, sort)| Sorter {
            sort,
            column,
            compares: matches!(columns[column], SortBy::Compare(_)),
        });
        let sorters = sorters.collect();
        self.items.rules.borrow_mut().columns = Some(Rc::new(Columns(columns)));
        self.keyed.set_sort(sorters);
    }
}

fn enabled(engine: &TestEngine, row: usize) -> bool {
    let mut enabled = false;
    engine.with_keys(&mut |rows| enabled = rows.is_enabled(row));
    enabled
}

fn sorter(column: &str, descending: bool, by: SortBy) -> (Sort, SortBy) {
    let sort = Sort {
        column: column.to_owned(),
        descending,
    };
    (sort, by)
}

fn by_name(calls: &Rc<Cell<usize>>) -> SortBy {
    let calls = calls.clone();
    SortBy::Value(reader(move |item: &Item| {
        calls.set(calls.get() + 1);
        SortValue::from_cell(&item.name)
    }))
}

#[test]
fn text_sorts_numbers_first_by_value_then_text_without_case() {
    let mut cells = ["10", " 2 ", "1a", "b", "A", "-1.5", "", "nan", "Ábc", "a b"];
    cells.sort_by(|a, b| SortValue::from_cell(a).compare(&SortValue::from_cell(b)));
    assert_eq!(
        cells,
        ["-1.5", " 2 ", "10", "nan", "", "1a", "A", "a b", "b", "Ábc"]
    );
}

#[test]
fn filter_and_several_sort_columns_change_only_the_order_on_screen() {
    let mut host = Host::new();
    let model = signal(items(&["b10", "a", "b10", "c"]));
    let engine = engine(&mut host, model);
    assert_eq!(names(&engine), ["b10", "a", "b10", "c"]);

    engine.set_sort(vec![sorter(
        "name",
        true,
        SortBy::Compare(comparer(|a: &Item, b: &Item| a.name.cmp(&b.name))),
    )]);
    // Descending keeps equal rows in source order.
    let ids = |engine: &TestEngine| {
        engine.look(|rows| {
            (0..rows.len())
                .map(|r| rows.key(r).unwrap().0 as u32)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(ids(&engine), [4, 1, 3, 2]);

    engine.set_sort(vec![
        sorter("name", false, by_name(&Rc::default())),
        sorter(
            "id",
            true,
            SortBy::Value(reader(|i: &Item| SortValue::Number(i.id.into()))),
        ),
    ]);
    assert_eq!(ids(&engine), [2, 3, 1, 4]);

    let hidden = signal("a".to_owned());
    engine.set_filter(Some(reader(move |i: &Item| i.name != hidden.get())));
    assert_eq!(ids(&engine), [3, 1, 4]);
    engine.look(|rows| {
        assert_eq!(rows.position(id(1)), Some(1));
        assert_eq!(rows.position(id(2)), None, "filtered out");
        assert!(rows.contains(id(2)));
        assert_eq!(name_of(rows.item_of(id(2))), "a");
    });
    // The filter reads a signal, so writing it is enough.
    hidden.set("c".into());
    assert_eq!(ids(&engine), [2, 3, 1]);

    engine.set_sort(Vec::new());
    assert_eq!(ids(&engine), [1, 2, 3]);
    assert_eq!(model.with(|m| m[0].name.clone()), "b10", "model untouched");
}

#[test]
fn search_text_matches_local_items_in_lower_case() {
    let mut host = Host::new();
    let engine = engine(&mut host, signal(items(&["Apple", "Banana", "Apricot"])));
    engine.set_matcher(matcher(|i: &Item, text: &str| {
        i.name.to_lowercase().contains(text)
    }));
    engine.set_text("AP");
    assert_eq!(names(&engine), ["Apple", "Apricot"]);
    engine.set_text("");
    assert_eq!(names(&engine).len(), 3);
}

#[test]
fn a_one_item_update_neither_rekeys_nor_resorts() {
    let mut host = Host::new();
    let model = signal(
        (0..1000)
            .map(|i| item(i, &format!("{i:04}")))
            .collect::<Vec<_>>(),
    );
    let compared = Rc::new(Cell::new(0));
    let filtered = Rc::new(Cell::new(0));
    let engine = engine(&mut host, model);
    let count = compared.clone();
    engine.set_sort(vec![sorter(
        "name",
        false,
        SortBy::Compare(comparer(move |a: &Item, b: &Item| {
            count.set(count.get() + 1);
            a.name.cmp(&b.name)
        })),
    )]);
    let count = filtered.clone();
    engine.set_filter(Some(reader(move |_: &Item| {
        count.set(count.get() + 1);
        true
    })));
    engine.take_changes();

    compared.set(0);
    // Same key, same place in the order.
    model.update(|m| m[500].name = "0500 edited".into());
    assert_eq!(names(&engine)[500], "0500 edited");
    assert_eq!(compared.get(), 999, "one pass to check the order");
    let changed = engine.take_changes();
    assert!(changed.updated, "updated");
    assert!(!changed.moved, "moved");
    assert!(changed.inserted.is_empty() && changed.removed.is_empty());

    // A filter change does not look at the order at all.
    compared.set(0);
    engine.set_filter(Some(reader(|i: &Item| i.id < 10)));
    assert_eq!(names(&engine).len(), 10);
    assert_eq!(compared.get(), 0);
    assert!(!engine.take_changes().updated);

    // A changed sort value moves the row.
    model.update(|m| m[0].name = "0005z".into());
    assert_eq!(names(&engine)[5], "0005z");
    assert!(engine.take_changes().moved);
}

#[test]
fn value_sorting_recomputes_values_but_only_resorts_when_one_differs() {
    let mut host = Host::new();
    let model = signal(items(&["c", "a", "b"]));
    let calls = Rc::new(Cell::new(0));
    let engine = engine(&mut host, model);
    engine.set_sort(vec![sorter("name", false, by_name(&calls))]);
    assert_eq!(names(&engine), ["a", "b", "c"]);
    engine.take_changes();
    calls.set(0);
    let before = engine.revision();
    model.update(|_| {});
    assert!(engine.revision() > before, "content may have changed");
    assert_eq!(calls.get(), 3);
    assert!(!engine.take_changes().moved);
    // Selecting, or anything else outside the engine, costs it nothing.
    calls.set(0);
    let chosen = signal(None::<u32>);
    Selector::new(Selection::Single(single(chosen.bind(), &Names::new()))).set_only(id(2));
    host.run();
    let _ = names(&engine);
    assert_eq!(calls.get(), 0);
}

#[test]
fn changes_list_new_and_gone_keys() {
    let mut host = Host::new();
    let model = signal(items(&["a", "b", "c"]));
    let engine = engine(&mut host, model);
    let first = engine.take_changes();
    assert!(first.inserted.is_empty(), "nothing was mounted yet");
    model.update(|m| {
        m.remove(0);
        m.push(item(9, "z"));
    });
    // Two writes before the widget looks: the net result.
    let _ = names(&engine);
    model.update(|m| m.push(item(10, "y")));
    let changed = engine.take_changes();
    assert_eq!(changed.removed, [1]);
    assert_eq!(changed.inserted, [9, 10]);
    assert!(changed.moved);
}

/// Each row with a key that another one has is found, read and forgotten by a
/// number of its own.
#[test]
fn rows_with_the_same_key_stay_apart() {
    let mut host = Host::new();
    let model = signal(vec![item(1, "a"), item(1, "b"), item(2, "c"), item(1, "d")]);
    let keys = Names::new();
    let key = super::named(|item: &Item| item.id, &keys);
    let engine = host.mount(|| Engine::new(model, key, Rules::default()));
    assert_eq!(names(&engine), ["a", "b", "c", "d"]);
    let rows: Vec<_> = (0..4).map(|row| engine.key(row).unwrap()).collect();
    assert_eq!(rows[0], id(1));
    assert_eq!(rows.iter().collect::<HashSet<_>>().len(), 4);
    for (row, &key) in rows.iter().enumerate() {
        assert_eq!(engine.position(key), Some(row));
        assert_eq!(keys.get(key), Some(model.get()[row].id));
        assert_eq!(engine.shared(key), id(model.get()[row].id));
        assert_eq!(engine.repeated(row), row != 2);
    }
    // They keep their numbers, and one that goes is forgotten.
    model.update(|m| m.retain(|item| item.name != "d"));
    model.update(|m| m.insert(0, item(5, "e")));
    assert_eq!(names(&engine), ["e", "a", "b", "c"]);
    assert_eq!(engine.key(2), Some(rows[1]));
    assert_eq!(engine.take_changes().removed, [rows[3]]);
    model.update(|m| m.truncate(2));
    assert_eq!(names(&engine), ["e", "a"]);
    engine.take_changes();
    engine.take_changes();
    assert!(!engine.repeated(1));
    assert!(engine.items.key.repeats().is_empty(), "nothing is kept");
}

#[test]
fn memo_and_read_only_sources_work() {
    let mut host = Host::new();
    let count = signal(2u32);
    let model = sagui_core::reactive::Memo::new(move || (0..count.get()).collect::<Vec<_>>());
    let engine: Engine = host.mount(|| Engine::new(model, named(|n: &u32| *n), Rules::default()));
    assert_eq!(engine.look(|r| r.len()), 2);
    count.set(5);
    assert_eq!(engine.look(|r| r.len()), 5);
    let read = signal(vec![7u32]).read_only();
    let engine: Engine = host.mount(|| Engine::new(read, named(|n: &u32| *n), Rules::default()));
    assert_eq!(
        engine.look(|r| r.item(0).map(|n| *typed::<u32>(n))),
        Some(7)
    );
}

#[test]
fn groups_gather_rows_in_order_of_first_appearance() {
    let mut host = Host::new();
    let engine = engine(&mut host, signal(items(&["b1", "a1", "b2", "a2"])));
    engine.set_group(Some(Grouping::new(reader(|i: &Item| {
        i.name[..1].to_owned()
    }))));
    assert_eq!(names(&engine), ["b1", "b2", "a1", "a2"]);
    let groups = engine.look(|rows| {
        rows.groups()
            .iter()
            .map(|(row, name)| (*row, name.to_string()))
            .collect::<Vec<_>>()
    });
    assert_eq!(groups, [(0, "b".to_owned()), (2, "a".to_owned())]);
}

#[test]
fn ranges_follow_screen_order_and_skip_disabled_rows() {
    let mut host = Host::new();
    let engine = engine(&mut host, signal(items(&["d", "c", "b", "a"])));
    engine.set_sort(vec![sorter("name", false, by_name(&Rc::default()))]);
    engine.set_disabled(Some(reader(|i: &Item| i.name == "b")));
    let set = signal(HashSet::new());
    let mut selector = Selector::new(Selection::Set(set.bind()));
    // On screen: a(4) b(3) c(2) d(1).
    engine.with_keys(&mut |rows| selector.choose_key(rows, 0, false, false));
    engine.with_keys(&mut |rows| selector.choose_key(rows, 2, false, true));
    assert_eq!(set.get(), HashSet::from([4, 2]));
    // The anchor stays, so another Shift click replaces the range.
    engine.with_keys(&mut |rows| selector.choose_key(rows, 3, false, true));
    assert_eq!(set.get(), HashSet::from([4, 2, 1]));
    engine.with_keys(&mut |rows| selector.choose_key(rows, 2, true, false));
    assert_eq!(set.get(), HashSet::from([4, 1]));
    engine.with_keys(&mut |rows| selector.choose_key(rows, 1, false, false));
    assert_eq!(set.get(), HashSet::from([4, 1]), "disabled");
    engine.with_keys(&mut |rows| selector.choose_key(rows, 3, false, false));
    assert_eq!(set.get(), HashSet::from([1]));
    // Ctrl+Shift adds the range to what is there.
    engine.with_keys(&mut |rows| selector.choose_key(rows, 0, true, false));
    engine.with_keys(&mut |rows| selector.choose_key(rows, 2, true, true));
    assert_eq!(set.get(), HashSet::from([4, 2, 1]));
    selector.clear();
    engine.with_keys(&mut |rows| selector.select_all_keys(rows));
    assert_eq!(set.get(), HashSet::from([4, 2, 1]));
}

#[test]
fn ordered_selection_keeps_the_order_of_choosing_up_to_a_maximum() {
    let mut host = Host::new();
    let engine = engine(&mut host, signal(items(&["a", "b", "c", "d"])));
    let chosen = signal(Vec::<u32>::new());
    let mut selector = Selector::new(Selection::Ordered(chosen.bind()));
    selector.max = 3;
    for row in [2, 0, 3, 1] {
        engine.with_keys(&mut |rows| selector.choose_key(rows, row, true, false));
    }
    assert_eq!(chosen.get(), [3, 1, 4], "full");
    engine.with_keys(&mut |rows| selector.choose_key(rows, 0, true, false));
    assert_eq!(chosen.get(), [3, 4]);
    selector.clear();
    engine.with_keys(&mut |rows| selector.select_all_keys(rows));
    assert_eq!(chosen.get(), [1, 2, 3]);
}

#[test]
fn pruning_drops_deleted_keys_but_not_filtered_ones() {
    let mut host = Host::new();
    let model = signal(items(&["a", "b", "c"]));
    let engine = engine(&mut host, model);
    let single = signal(Some(1u32));
    let set = signal(HashSet::from([1, 2, 3]));
    let one = Selector::new(Selection::Single(super::single(
        single.bind(),
        &Names::new(),
    )));
    let many = Selector::new(Selection::Set(set.bind()));
    engine.set_filter(Some(reader(|i: &Item| i.name != "a")));
    engine.prune(&one);
    engine.prune(&many);
    assert_eq!((single.get(), set.get().len()), (Some(1), 3));
    model.update(|m| {
        m.remove(0);
    });
    engine.prune(&one);
    engine.prune(&many);
    assert_eq!((single.get(), set.get()), (None, HashSet::from([2, 3])));
}

#[test]
fn keys_skip_disabled_rows_and_stop_at_the_ends() {
    let enabled = |row: usize| ![0, 3, 4, 9].contains(&row);
    let go = |from, by| step(from, by, 3, 10, enabled);
    assert_eq!(go(None, Move::Down), Some(1));
    assert_eq!(go(None, Move::Home), Some(1));
    assert_eq!(go(None, Move::End), Some(8));
    assert_eq!(go(Some(2), Move::Down), Some(5));
    assert_eq!(go(Some(5), Move::Up), Some(2));
    assert_eq!(go(Some(1), Move::Up), Some(1));
    assert_eq!(go(Some(8), Move::Down), Some(8));
    assert_eq!(go(Some(1), Move::PageDown), Some(5));
    assert_eq!(go(Some(8), Move::PageUp), Some(5));
    assert_eq!(step(None, Move::Down, 3, 0, |_| true), None);
    assert_eq!(step(None, Move::Down, 3, 4, |_| false), None);
}

#[test]
fn typing_jumps_to_labels_and_forgets_after_a_pause() {
    let mut host = Host::new();
    let search = host.mount(TypeAhead::new);
    let labels = ["Apple", "banana", "Avocado", "Blueberry"];
    let label = |row: usize| Some(labels[row].to_owned());
    assert_eq!(search.push('a', None, 4, label), Some(0));
    // The same letter again moves to the next match.
    assert_eq!(search.push('A', Some(0), 4, label), Some(2));
    host.advance(1000);
    assert_eq!(search.push('b', Some(2), 4, label), Some(3));
    assert_eq!(search.push('l', Some(3), 4, label), Some(3));
    host.advance(1000);
    assert_eq!(search.push('b', Some(0), 4, label), Some(1));
}

/// A remote source that keeps every request for the test to answer.
type Requests = Rc<RefCell<VecDeque<(Query, Reply<Item>)>>>;

#[derive(Clone, Default)]
struct Server {
    requests: Requests,
}

impl Server {
    fn source(&self) -> Remote<Item> {
        let requests = self.requests.clone();
        remote(move |query, reply| requests.borrow_mut().push_back((query, reply)))
    }
    fn take(&self) -> (Query, Reply<Item>) {
        self.requests.borrow_mut().pop_front().expect("a request")
    }
    fn pending(&self) -> usize {
        self.requests.borrow().len()
    }
}

#[test]
fn a_remote_source_loads_pages_and_appends_them() {
    let mut host = Host::new();
    let server = Server::default();
    let engine = engine(&mut host, server.source().page_size(2));
    assert_eq!(engine.status(), Status::Loading);
    let (query, reply) = server.take();
    assert_eq!((query.offset, query.limit, query.text.as_str()), (0, 2, ""));
    reply.page(items(&["a", "b"]), true);
    assert_eq!(engine.status(), Status::Loading, "delivered by the host");
    host.run();
    assert_eq!(engine.status(), Status::Ready);
    assert_eq!(names(&engine), ["a", "b"]);
    assert_eq!((engine.total(), engine.has_more()), (None, true));

    engine.load_more();
    engine.load_more();
    host.run();
    assert_eq!(engine.status(), Status::LoadingMore);
    assert_eq!(server.pending(), 1);
    let (query, reply) = server.take();
    assert_eq!(query.offset, 2);
    // A repeated key updates its row instead of adding one.
    reply.page(vec![item(2, "b2"), item(3, "c")], false);
    host.run();
    assert_eq!(names(&engine), ["a", "b2", "c"]);
    assert_eq!((engine.total(), engine.has_more()), (Some(3), false));
    assert_eq!(engine.take_changes().inserted, [3]);
    engine.load_more();
    assert_eq!(server.pending(), 0);
}

#[test]
fn a_cursor_is_handed_back_for_the_next_page() {
    let mut host = Host::new();
    let server = Server::default();
    let engine = engine(&mut host, server.source());
    let (query, reply) = server.take();
    assert_eq!((query.limit, query.cursor), (50, None));
    reply.page_after(items(&["a"]), Some("next".into()));
    host.run();
    engine.load_more();
    let (query, reply) = server.take();
    assert_eq!(query.cursor.as_deref(), Some("next"));
    reply.page_after(vec![item(2, "b")], None);
    host.run();
    assert!(!engine.has_more());
    assert_eq!(names(&engine), ["a", "b"]);
}

#[test]
fn a_known_total_leaves_placeholders_and_fills_asked_ranges() {
    let mut host = Host::new();
    let server = Server::default();
    let engine = engine(&mut host, server.source().page_size(2));
    server.take().1.page_of(items(&["a", "b"]), 9);
    host.run();
    assert_eq!(engine.total(), Some(9));
    assert_eq!(
        names(&engine),
        ["a", "b", "-", "-", "-", "-", "-", "-", "-"]
    );
    assert!(!enabled(&engine, 5));

    engine.ensure_range(6..9);
    engine.ensure_range(6..9);
    host.run();
    assert_eq!(server.pending(), 2, "each page once");
    let (first, reply_first) = server.take();
    let (last, reply_last) = server.take();
    assert_eq!((first.offset, first.limit), (6, 2));
    assert_eq!(last.offset, 8);
    // Answered out of order.
    reply_last.page_of(vec![item(9, "i")], 9);
    host.run();
    assert_eq!(names(&engine)[8], "i");
    assert_eq!(engine.status(), Status::LoadingMore);
    reply_first.page_of(vec![item(7, "g"), item(8, "h")], 9);
    host.run();
    assert_eq!(names(&engine)[5..], ["-", "g", "h", "i"]);
    assert_eq!(engine.look(|r| r.position(id(8))), Some(7));
    engine.ensure_range(0..2);
    engine.ensure_range(6..9);
    assert_eq!(server.pending(), 0, "already loaded");
}

#[test]
fn a_signal_read_by_the_loader_restarts_and_keeps_the_old_rows_meanwhile() {
    let mut host = Host::new();
    let category = signal("fruit".to_owned());
    let server = Server::default();
    let requests = server.requests.clone();
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    let engine = engine(
        &mut host,
        remote(move |query, reply: Reply<Item>| {
            log.borrow_mut().push(category.get());
            requests.borrow_mut().push_back((query, reply));
        }),
    );
    server.take().1.page(items(&["apple"]), true);
    host.run();
    engine.load_more();
    let (_, stale) = server.take();

    category.set("tool".into());
    host.run();
    assert_eq!(engine.status(), Status::Loading);
    assert_eq!(names(&engine), ["apple"]);
    engine.load_more();
    let (query, reply) = server.take();
    assert_eq!(query.offset, 0);
    assert_eq!(server.pending(), 0);
    // The page of the old category arrives late and is ignored.
    stale.page(vec![item(2, "banana")], false);
    host.run();
    assert_eq!(names(&engine), ["apple"]);
    reply.page(vec![item(10, "saw")], false);
    host.run();
    assert_eq!(names(&engine), ["saw"]);
    let changed = engine.take_changes();
    assert_eq!(changed.removed, [1]);
    assert_eq!(*asked.borrow(), ["fruit", "fruit", "tool"]);
}

#[test]
fn typing_is_debounced_and_older_answers_lose() {
    let mut host = Host::new();
    let server = Server::default();
    let engine = engine(&mut host, server.source().min_chars(2));
    assert_eq!(engine.status(), Status::Idle);
    assert_eq!(server.pending(), 0);
    engine.set_text("a");
    host.advance(1000);
    assert_eq!(server.pending(), 0, "too short");

    engine.set_text("ap");
    host.advance(200);
    engine.set_text("app");
    host.advance(200);
    assert_eq!(server.pending(), 0);
    host.advance(60);
    let (query, old) = server.take();
    assert_eq!(query.text, "app");
    engine.set_text("apr");
    host.advance(250);
    let (_, new) = server.take();
    new.page(items(&["apricot"]), false);
    old.page(items(&["apple"]), false);
    host.run();
    assert_eq!(names(&engine), ["apricot"]);

    // Typed and taken back before the pause: nothing to send.
    engine.set_text("apri");
    engine.set_text("apr");
    host.advance(1000);
    assert_eq!(server.pending(), 0);

    engine.set_text("a");
    host.run();
    assert_eq!((engine.status(), names(&engine).len()), (Status::Idle, 0));
}

#[test]
fn sorting_asks_the_server_again_and_never_sorts_locally() {
    let mut host = Host::new();
    let server = Server::default();
    let engine = engine(&mut host, server.source());
    engine.set_filter(Some(reader(|_: &Item| false)));
    server.take().1.page(items(&["b", "a"]), false);
    host.run();
    engine.set_sort(vec![sorter("name", false, by_name(&Rc::default()))]);
    host.run();
    let (query, reply) = server.take();
    assert_eq!(
        query.sort,
        [Sort {
            column: "name".into(),
            descending: false
        }]
    );
    assert_eq!(names(&engine), ["b", "a"], "not sorted or filtered here");
    let chosen = signal(Some(99u32));
    engine.prune(&Selector::new(Selection::Single(single(
        chosen.bind(),
        &Names::new(),
    ))));
    assert_eq!(chosen.get(), Some(99), "a remote source never prunes");
    reply.page(items(&["z", "y"]), false);
    host.run();
    assert_eq!(names(&engine), ["z", "y"]);
}

#[test]
fn failures_and_dropped_replies_can_be_retried() {
    let mut host = Host::new();
    let server = Server::default();
    let engine = engine(&mut host, server.source().page_size(1));
    drop(server.take().1);
    host.run();
    assert_eq!(engine.status(), Status::Failed(String::new()));
    engine.retry();
    host.run();
    assert_eq!(engine.status(), Status::Loading);
    server.take().1.page(items(&["a"]), true);
    host.run();

    engine.load_more();
    server.take().1.fail("offline");
    host.run();
    assert_eq!(engine.status(), Status::Failed("offline".into()));
    assert_eq!(names(&engine), ["a"]);
    engine.load_more();
    assert_eq!(server.pending(), 0, "waits for retry");
    engine.retry();
    let (query, reply) = server.take();
    assert_eq!(query.offset, 1);
    reply.page(vec![item(2, "b")], false);
    host.run();
    assert_eq!(engine.status(), Status::Ready);
    assert_eq!(names(&engine), ["a", "b"]);
}

#[test]
fn replies_can_be_answered_from_a_thread() {
    fn send<T: Send>() {}
    send::<Reply<Item>>();
    let mut host = Host::new();
    let server = Server::default();
    let engine = engine(&mut host, server.source());
    let (_, reply) = server.take();
    std::thread::spawn(move || reply.page(items(&["w"]), false))
        .join()
        .unwrap();
    assert_eq!(engine.status(), Status::Loading);
    host.run();
    assert_eq!(names(&engine), ["w"]);
}

#[test]
fn items_that_cannot_leave_the_ui_thread_load_too() {
    let mut host = Host::new();
    let engine: Engine = host.mount(|| {
        let engine = Engine::new(
            remote(|_, reply: Reply<Rc<u32>>| reply.page(vec![Rc::new(5)], false)),
            named(|n: &Rc<u32>| **n),
            Rules::default(),
        );
        engine.start();
        engine
    });
    assert_eq!(
        engine.look(|r| r.item(0).map(|n| **typed::<Rc<u32>>(n))),
        Some(5)
    );
}

#[test]
fn a_reply_to_a_removed_widget_does_nothing() {
    let mut host = Host::new();
    let server = Server::default();
    let engine = engine(&mut host, server.source());
    let (_, reply) = server.take();
    drop(engine);
    host.mount(|| {});
    reply.page(items(&["a"]), false);
    host.run();
}

/// The smallest widget on the engine: one line of text per row.
struct Probe {
    engine: TestEngine,
}

impl Widget for Probe {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        sagui_core::reactive::track_reads(|| {
            let _ = self.engine.revision();
            true
        })
    }
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(200., 200.))
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let color = cx.theme().colors.text;
        if self.engine.status() == Status::Loading {
            cx.draw_text("loading".to_owned(), Point::new(0., bounds.y1), 14., color);
        }
        self.engine.look(|rows| {
            for row in 0..rows.len() {
                let text = name_of(rows.item(row)).to_owned();
                cx.draw_text(text, Point::new(0., row as f64 * 20.), 14., color);
            }
        });
    }
}

struct ProbeView<S>(S);

impl<S: IntoSource<Item> + 'static> View for ProbeView<S> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            let engine = Engine::new(self.0, named(|item: &Item| item.id), Rules::default());
            engine.start();
            tree.insert_widget(Probe { engine }, Default::default())
        })
    }
}

fn painted(host: &mut Host) -> Vec<String> {
    host.run();
    host.tree.layout(Size::new(200., 200.));
    let mut list = RenderList::new();
    host.tree.paint(&mut list);
    list.commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::DrawText { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_widget_lists_local_and_remote_items() {
    let mut host = Host::new();
    let model = signal(items(&["local"]));
    let root = host.tree.mount(|tree| ProbeView(model).build(tree));
    host.tree.set_root(root);
    assert_eq!(painted(&mut host), ["local"]);
    model.update(|m| m[0].name = "edited".into());
    assert_eq!(painted(&mut host), ["edited"]);

    let server = Server::default();
    let root = host
        .tree
        .mount(|tree| ProbeView(server.source()).build(tree));
    host.tree.set_root(root);
    assert_eq!(painted(&mut host), ["loading"]);
    server.take().1.page(items(&["remote"]), false);
    assert_eq!(painted(&mut host), ["remote"]);
}

#[test]
fn appending_to_a_sorted_model_places_the_new_row() {
    let mut host = Host::new();
    let model = signal(items(&["b", "d"]));
    let engine = engine(&mut host, model);
    engine.set_sort(vec![sorter("name", false, by_name(&Rc::default()))]);
    model.update(|m| m.push(item(3, "c")));
    assert_eq!(names(&engine), ["b", "c", "d"]);
    model.update(|m| {
        m.remove(0);
        m.push(item(4, "a"));
    });
    assert_eq!(names(&engine), ["a", "c", "d"]);
    model.update(Vec::clear);
    assert!(names(&engine).is_empty());
}

/// Costs at 100,000 rows next to the 0.4 table, which this crate still has:
/// `cargo test -p sagui-widgets --release --lib engine_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark, run by hand in release mode"]
fn engine_bench() {
    use std::time::Instant;
    const N: u32 = 100_000;
    fn time(label: &str, mut run: impl FnMut()) {
        let mut samples: Vec<f64> = (0..7)
            .map(|_| {
                let started = Instant::now();
                run();
                started.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        samples.sort_by(f64::total_cmp);
        println!("{label:<52}{:>9.3} ms", samples[3]);
    }
    let data = || {
        (0..N)
            .map(|i| {
                item(
                    i,
                    &format!("Item {:06}", (u64::from(i) * 48_271) % u64::from(N)),
                )
            })
            .collect::<Vec<_>>()
    };
    let text = |i: &Item| i.name.clone();
    let value = || SortBy::Value(reader(|i: &Item| SortValue::from_cell(&i.name)));
    let compare = || SortBy::Compare(comparer(|a: &Item, b: &Item| a.name.cmp(&b.name)));

    for sorted in [None, Some("text column"), Some("comparator")] {
        println!("\nengine, sort: {}", sorted.unwrap_or("none"));
        let apply = |engine: &TestEngine| match sorted {
            Some("text column") => engine.set_sort(vec![sorter("name", false, value())]),
            Some(_) => engine.set_sort(vec![sorter("name", false, compare())]),
            None => {}
        };
        let mut host = Host::new();
        let model = signal(data());
        time("open", || {
            let engine = engine(&mut host, model);
            apply(&engine);
            engine.revision();
        });
        let engine = engine(&mut host, model);
        apply(&engine);
        let hidden = signal(u32::MAX);
        engine.revision();
        let mut n = 0;
        time("one item changes, same key and sort value", || {
            model.update(|m| m[500].id = 500);
            engine.revision();
        });
        time("one item changes its sort value", || {
            n += 1;
            model.update(|m| m[500].name = format!("Item {n:06}x"));
            engine.revision();
        });
        time("one item changes its key", || {
            n += 1;
            model.update(|m| m[500].id = N + n);
            engine.revision();
        });
        model.update(|m| m[500].id = 500);
        let chosen = signal(None::<u32>);
        let mut selector = Selector::new(Selection::Single(single(chosen.bind(), &Names::new())));
        engine.revision();
        time("select a row in the middle", || {
            engine.with_keys(&mut |rows| selector.choose_key(rows, 50_000, false, false));
            engine.look(|rows| rows.position(id(chosen.get().unwrap())));
        });
        engine.set_filter(Some(reader(move |i: &Item| i.id % 10 != hidden.get() % 10)));
        engine.revision();
        time("filter changes (keeps 90%)", || {
            hidden.update(|h| *h -= 1);
            engine.revision();
        });
        if sorted.is_some() {
            let mut descending = false;
            engine.set_filter(None);
            time("sort direction flips", || {
                descending = !descending;
                let by = if sorted == Some("comparator") {
                    compare()
                } else {
                    value()
                };
                engine.set_sort(vec![sorter("name", descending, by)]);
                engine.revision();
            });
        }
    }

    println!("\nengine, String keys");
    let mut host = Host::new();
    let model = signal(data());
    let strings: Engine =
        host.mount(|| Engine::new(model, named(|i: &Item| i.name.clone()), Rules::default()));
    strings.revision();
    time("one item changes, same key", || {
        model.update(|m| m[500].id = 500);
        strings.revision();
    });

    println!("\nengine, remote with 100,000 rows loaded, page of 50");
    let server = Server::default();
    let remote_engine = engine(&mut host, server.source().page_size(N as usize));
    server.take().1.page(data(), true);
    host.run();
    let mut next = N;
    time("load a page (append)", || {
        remote_engine.load_more();
        let (_, reply) = server.take();
        reply.page((next..next + 50).map(|i| item(i, "new")).collect(), true);
        next += 50;
        host.run();
        remote_engine.revision();
    });
    let sparse = engine(&mut host, server.source());
    server.take().1.page_of(data()[..50].to_vec(), N as usize);
    host.run();
    let mut at = 1000;
    time("load a page (sparse, total 100,000)", || {
        sparse.ensure_range(at..at + 50);
        let (query, reply) = server.take();
        let page = (query.offset..query.offset + query.limit)
            .map(|i| item(i as u32, "new"))
            .collect();
        reply.page_of(page, N as usize);
        host.run();
        sparse.revision();
        at += 1000;
    });

    println!("\n0.4 table, widget included (layout and paint)");
    let mut host = Host::new();
    let model = signal(data());
    let chosen = signal(None::<u32>);
    let hidden = signal(u32::MAX);
    let mut list = RenderList::new();
    let mut frame = |host: &mut Host| {
        host.run();
        host.tree.layout(Size::new(600., 600.));
        host.tree.paint(&mut list);
    };
    let build = |host: &mut Host, filtered: bool| {
        let root = host.tree.mount(|tree| {
            let mut table = crate::table(model, |i: &Item| i.id)
                .columns([crate::Column::computed("Name", text)])
                .selected(chosen);
            if filtered {
                table = table.filter(move |i| i.id % 10 != hidden.get() % 10);
            }
            table.build(tree)
        });
        host.tree.set_root(root);
    };
    time("open", || {
        build(&mut host, false);
        frame(&mut host);
    });
    time("one item changes", || {
        model.update(|m| m[500].id = 500);
        frame(&mut host);
    });
    let mut row = 50_000;
    time("select a row in the middle", || {
        row += 1;
        chosen.set(Some(row));
        frame(&mut host);
    });
    build(&mut host, true);
    frame(&mut host);
    time("filter changes (keeps 90%)", || {
        hidden.update(|h| *h -= 1);
        frame(&mut host);
    });
    build(&mut host, false);
    frame(&mut host);
    time("sort by the text column (header click)", || {
        let pos = Point::new(100., 16.);
        host.tree
            .dispatch_event(&sagui_core::event::Event::PointerDown {
                pos,
                button: sagui_core::event::MouseButton::Left,
                click_count: 1,
                modifiers: Default::default(),
            });
        frame(&mut host);
    });
    time("one item changes while sorted", || {
        model.update(|m| m[500].id = 500);
        frame(&mut host);
    });
}

#[test]
fn a_row_handle_follows_its_item_and_survives_its_removal() {
    let mut host = Host::new();
    let source = sagui_core::reactive::signal(items(&["Ada", "Bob"]));
    let (engine, any, row) = host.mount(|| {
        let engine: TestEngine =
            Engine::new(source, named(|item: &Item| item.id), Rules::default());
        let any = AnyRow::new(engine.reads(id(2)));
        let row: Row<Item> = any.of();
        (engine, any, row)
    });
    let name = || row.with(|item| item.name.clone());
    assert_eq!(name(), "Bob");
    source.update(|items| items.reverse());
    assert_eq!(name(), "Bob");
    source.update(|items| items[0].name = "Eve".into());
    let (read, deps) = sagui_core::reactive::track_reads(name);
    assert_eq!(read, "Eve");
    // Only the handle's own signal: the widget decides when rows read again.
    assert_eq!(deps.len(), 1);
    let before = sagui_core::reactive::current_epoch();
    any.touch();
    assert!(sagui_core::reactive::dependencies_changed_since(
        &deps, before
    ));
    source.update(|items| items.retain(|item| item.id != 2));
    assert_eq!(name(), "");
    assert_eq!(row.try_with(|item| item.id), None);
    drop(engine);
}

#[test]
fn mixed_numbers_and_text_have_no_sort_cycles() {
    let values = ["10", "2", "1a", "02", "NaN", "inf", "", "a", "A", "-0", "0"];
    let compare = |a: &str, b: &str| SortValue::from_cell(a).compare(&SortValue::from_cell(b));
    for a in values {
        for b in values {
            assert_eq!(compare(a, b), compare(b, a).reverse());
            for c in values {
                if !compare(a, b).is_gt() && !compare(b, c).is_gt() {
                    assert!(!compare(a, c).is_gt(), "{a:?} <= {b:?} <= {c:?}");
                }
            }
        }
    }
}

/// Inserts, removals, refills, renames, filtering, searching, sorting and
/// selection in a random order, checked after each step against doing the same
/// to a plain list.
#[test]
fn random_changes_agree_with_a_plain_list() {
    for seed in 1..=40u64 {
        random_changes(seed);
    }
}

fn random_changes(seed: u64) {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut below = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n) as usize
    };
    let mut host = Host::new();
    let model = signal(items(&["b", "a", "d", "ab"]));
    let engine = engine(&mut host, model);
    let chosen = signal(HashSet::<u32>::new());
    let mut selector = Selector::new(Selection::Set(chosen.bind()));
    engine.set_matcher(matcher(|i: &Item, text: &str| i.name.contains(text)));
    engine.set_disabled(Some(reader(|i: &Item| i.name.starts_with('d'))));
    let _ = engine.take_changes();

    let (mut filter, mut text, mut sort) = (false, "", None::<bool>);
    let mut expected_chosen = HashSet::<u32>::new();
    let mut known: HashSet<u32> = (1..=4).collect();
    let mut next = 5u32;
    // A list filled from empty lists nothing as inserted: nothing is mounted.
    let mut emptied = false;
    let name = |n: usize| ["a", "b", "c", "d", "ab", "bc", "da", "cab"][n];
    for step in 0..120 {
        let at = model.with(Vec::len);
        let what = below(11);
        match what {
            0 | 1 => {
                let new = item(next, name(below(8)));
                next += 1;
                let to = below(at as u64 + 1);
                model.update(|m| m.insert(to, new));
            }
            2 if at > 0 => {
                let from = below(at as u64);
                model.update(|m| drop(m.remove(from)));
            }
            // A refill that keeps some items and brings others.
            3 => {
                let mut new: Vec<Item> =
                    model.with(|m| m.iter().filter(|_| below(2) == 0).cloned().collect());
                for _ in 0..below(4) {
                    new.push(item(next, name(below(8))));
                    next += 1;
                }
                if below(2) == 0 {
                    new.reverse();
                }
                model.set(new);
            }
            4 if at > 0 => {
                let (which, to) = (below(at as u64), name(below(8)));
                model.update(|m| m[which].name = to.to_owned());
            }
            5 => {
                filter = !filter;
                engine.set_filter(filter.then(|| reader(|i: &Item| i.name != "a")));
            }
            6 => {
                text = ["", "a", "b", "ab"][below(4)];
                engine.set_text(text);
            }
            7 => {
                sort = [None, Some(false), Some(true)][below(3)];
                engine.set_sort(sort.map_or_else(Vec::new, |descending| {
                    vec![sorter("name", descending, by_name(&Rc::new(Cell::new(0))))]
                }));
            }
            8 | 9 => {
                let rows = engine.look(|rows| rows.len());
                if rows > 0 {
                    let row = below(rows as u64);
                    engine.with_keys(&mut |rows| selector.choose_key(rows, row, what == 8, false));
                    let (id, enabled) = engine
                        .look(|rows| (rows.key(row).unwrap().0 as u32, enabled(&engine, row)));
                    if enabled {
                        if what == 9 {
                            expected_chosen.clear();
                            expected_chosen.insert(id);
                        } else if !expected_chosen.remove(&id) {
                            expected_chosen.insert(id);
                        }
                    }
                }
            }
            _ => {
                engine.with_keys(&mut |rows| selector.select_all_keys(rows));
                expected_chosen.extend(engine.look(|rows| {
                    (0..rows.len())
                        .filter(|&row| enabled(&engine, row))
                        .map(|row| rows.key(row).unwrap().0 as u32)
                        .collect::<Vec<_>>()
                }));
            }
        }
        host.run();
        engine.prune(&selector);

        let source = model.get();
        let mut shown: Vec<&Item> = source
            .iter()
            .filter(|i| (!filter || i.name != "a") && i.name.contains(text))
            .collect();
        if let Some(descending) = sort {
            shown.sort_by(|a, b| {
                let order = a.name.cmp(&b.name);
                if descending { order.reverse() } else { order }
            });
        }
        let at = format!("seed {seed}, step {step}, operation {what}");
        engine.look(|rows| {
            let ids: Vec<u32> = (0..rows.len())
                .map(|r| rows.key(r).unwrap().0 as u32)
                .collect();
            let wanted: Vec<u32> = shown.iter().map(|i| i.id).collect();
            assert_eq!(ids, wanted, "{at}");
            for (row, item) in shown.iter().enumerate() {
                assert_eq!(name_of(rows.item(row)), item.name, "{at}");
                assert_eq!(rows.position(id(item.id)), Some(row), "{at}");
                assert_eq!(enabled(&engine, row), !item.name.starts_with('d'), "{at}");
            }
            for item in &source {
                assert_eq!(name_of(rows.item_of(id(item.id))), item.name, "{at}");
            }
        });
        let now: HashSet<u32> = source.iter().map(|i| i.id).collect();
        emptied |= now.is_empty();
        expected_chosen.retain(|id| now.contains(id));
        assert_eq!(chosen.get(), expected_chosen, "{at}");
        // Now and then, as a widget does: what is new and gone since last time.
        if below(3) == 0 {
            let changed = engine.take_changes();
            let new: HashSet<u32> = changed.inserted.iter().map(|key| key.0 as u32).collect();
            let gone: HashSet<u32> = changed.removed.iter().map(|key| key.0 as u32).collect();
            // At least the net difference: what came and went again in
            // between may be listed too, but never on the wrong side.
            if !emptied {
                assert!(now.difference(&known).all(|id| new.contains(id)), "{at}");
            }
            assert!(new.is_subset(&now), "{at}");
            assert!(known.difference(&now).all(|id| gone.contains(id)), "{at}");
            assert!(gone.is_disjoint(&now), "{at}");
            emptied = now.is_empty();
            known = now;
        }
    }
}

/// One changed item, many of them and a turned order take different ways.
#[test]
fn a_comparison_sorts_like_a_plain_sort_after_any_change() {
    let mut state = 7u32;
    let mut random = move |n: u32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 16) % n
    };
    let mut host = Host::new();
    let name = |n: u32| format!("{n:03}");
    let model = signal(
        (0..200)
            .map(|id| item(id, &name(random(90))))
            .collect::<Vec<_>>(),
    );
    let engine = engine(&mut host, model);
    for step in 0..200 {
        let changes = [0, 1, 2, 7, 15, 16, 17, 40, 200][random(9) as usize];
        let by = |a: &Item, b: &Item| a.name.cmp(&b.name);
        let descending = random(2) == 0;
        engine.set_sort(vec![sorter(
            "name",
            descending,
            SortBy::Compare(comparer(by)),
        )]);
        model.update(|items| {
            for _ in 0..changes {
                let at = random(items.len() as u32) as usize;
                items[at].name = name(random(90));
            }
        });
        let mut expected = model.with(Clone::clone);
        expected.sort_by(|a, b| if descending { by(b, a) } else { by(a, b) });
        let ids: Vec<u32> = expected.iter().map(|item| item.id).collect();
        let shown: Vec<u32> = engine.look(|rows| {
            (0..rows.len())
                .map(|r| rows.key(r).unwrap().0 as u32)
                .collect()
        });
        assert_eq!(shown, ids, "step {step}");
    }
}

/// Keys that are not numbers are kept only as long as something needs them.
#[test]
fn a_key_is_forgotten_once_it_is_gone_and_nothing_holds_it() {
    let mut host = Host::new();
    let source = signal(items(&["a", "b"]));
    let names = Names::new();
    let key = super::named(|item: &Item| item.name.clone(), &names);
    let engine = host.mount(|| {
        let engine = Engine::new(source, key, Rules::default());
        engine.start();
        engine
    });
    let (a, b) = (names.find(&"a".to_owned()), names.find(&"b".to_owned()));
    assert!(a != b);
    assert_eq!(names.get(a).as_deref(), Some("a"));
    let held = Rc::new(Cell::new(true));
    let hold = held.clone();
    engine.hold_keys(RcFn::new(Rc::new(move |key| key == b && hold.get())));

    source.set(Vec::new());
    host.run();
    assert_eq!(engine.take_changes().removed.len(), 2);
    assert!(names.get(a).is_some(), "still asked about");
    engine.take_changes();
    assert!(names.get(a).is_none());
    assert!(names.get(b).is_some());
    held.set(false);
    engine.release(b);
    assert!(names.get(b).is_none());
    source.set(items(&["b"]));
    host.run();
    assert!(engine.contains(b));
    assert_eq!(names.get(b).as_deref(), Some("b"));
}

/// All of them have the same hash.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Clash(u32);

impl Hash for Clash {
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

#[test]
fn keys_with_the_same_hash_stay_apart() {
    let mut host = Host::new();
    let source = signal((0..5u32).collect::<Vec<_>>());
    let names = Names::new();
    let key = super::named(|n: &u32| Clash(*n), &names);
    let engine = host.mount(|| Engine::new(source, key, Rules::default()));
    let rows = |engine: &Engine| -> Vec<u32> {
        (0..engine.len())
            .map(|row| names.get(engine.key(row).unwrap()).unwrap().0)
            .collect()
    };
    assert_eq!(rows(&engine), [0, 1, 2, 3, 4]);
    let last = names.find(&Clash(4));
    source.set(vec![2, 4, 7]);
    host.run();
    engine.take_changes();
    engine.take_changes();
    assert_eq!(rows(&engine), [2, 4, 7]);
    assert!(names.find(&Clash(4)) == last && engine.contains(last));
}
