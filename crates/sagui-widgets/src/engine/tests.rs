use super::*;

use sagui_core::{
    geometry::{BoxConstraints, Point, Rect, Size},
    id::{NodeId, SignalId},
    platform::UiDispatcher,
    reactive::FxHashSet,
    render::{PaintCx, RenderCommand, RenderList},
    tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget},
};

use std::{
    cell::Cell,
    collections::VecDeque,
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

type TestEngine = Engine<Item, u32>;

fn engine(host: &mut Host, source: impl IntoSource<Item>) -> TestEngine {
    host.mount(|| {
        let engine = Engine::new(source, |item: &Item| item.id);
        engine.start();
        engine
    })
}

fn names(engine: &TestEngine) -> Vec<String> {
    engine.with(|rows| {
        (0..rows.len())
            .map(|row| {
                rows.item(row)
                    .map_or_else(|| "-".to_owned(), |item| item.name.clone())
            })
            .collect()
    })
}

fn sorter(column: &str, descending: bool, by: SortBy<Item>) -> Sorter<Item> {
    Sorter {
        sort: Sort {
            column: column.to_owned(),
            descending,
        },
        by,
    }
}

fn by_name(calls: &Rc<Cell<usize>>) -> SortBy<Item> {
    let calls = calls.clone();
    SortBy::Value(Rc::new(move |item: &Item| {
        calls.set(calls.get() + 1);
        SortValue::from_cell(&item.name)
    }))
}

#[test]
fn text_sort_matches_the_0_4_cell_order() {
    let cells = ["10", " 2 ", "1a", "b", "A", "-1.5", "", "nan", "Ábc", "a b"];
    for a in cells {
        for b in cells {
            assert_eq!(
                SortValue::from_cell(a).compare(&SortValue::from_cell(b)),
                crate::gridview::compare_cells(a, b),
                "{a:?} against {b:?}"
            );
        }
    }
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
        SortBy::Compare(Rc::new(|a: &Item, b: &Item| a.name.cmp(&b.name))),
    )]);
    // Descending keeps equal rows in source order.
    let ids = |engine: &TestEngine| {
        engine.with(|rows| {
            (0..rows.len())
                .map(|r| *rows.key(r).unwrap())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(ids(&engine), [4, 1, 3, 2]);

    engine.set_sort(vec![
        sorter("name", false, by_name(&Rc::default())),
        sorter(
            "id",
            true,
            SortBy::Value(Rc::new(|i: &Item| SortValue::Number(i.id.into()))),
        ),
    ]);
    assert_eq!(ids(&engine), [2, 3, 1, 4]);

    let hidden = signal("a".to_owned());
    engine.set_filter(Some(Rc::new(move |i: &Item| i.name != hidden.get())));
    assert_eq!(ids(&engine), [3, 1, 4]);
    engine.with(|rows| {
        assert_eq!(rows.position(&1), Some(1));
        assert_eq!(rows.position(&2), None, "filtered out");
        assert!(rows.contains(&2));
        assert_eq!(rows.item_of(&2).unwrap().name, "a");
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
    engine.set_matcher(Some(Rc::new(|i: &Item, text: &str| {
        i.name.to_lowercase().contains(text)
    })));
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
        SortBy::Compare(Rc::new(move |a: &Item, b: &Item| {
            count.set(count.get() + 1);
            a.name.cmp(&b.name)
        })),
    )]);
    let count = filtered.clone();
    engine.set_filter(Some(Rc::new(move |_: &Item| {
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
    engine.set_filter(Some(Rc::new(|i: &Item| i.id < 10)));
    assert_eq!(names(&engine).len(), 10);
    assert_eq!(compared.get(), 0);
    assert!(!engine.take_changes().updated);

    // A changed sort value moves the row.
    model.update(|m| m[0].name = "0005z".into());
    assert_eq!(names(&engine)[5], "0005z");
    assert!(engine.take_changes().moved);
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

#[test]
#[should_panic(expected = "duplicate item key at source positions 0 and 1")]
fn duplicate_local_keys_panic() {
    let mut host = Host::new();
    let engine = engine(&mut host, signal(vec![item(1, "a"), item(1, "b")]));
    names(&engine);
}

#[test]
fn memo_and_read_only_sources_work() {
    let mut host = Host::new();
    let count = signal(2u32);
    let model = sagui_core::reactive::Memo::new(move || (0..count.get()).collect::<Vec<_>>());
    let engine: Engine<u32, u32> = host.mount(|| Engine::new(model, |n: &u32| *n));
    assert_eq!(engine.with(|r| r.len()), 2);
    count.set(5);
    assert_eq!(engine.with(|r| r.len()), 5);
    let read = signal(vec![7u32]).read_only();
    let engine: Engine<u32, u32> = host.mount(|| Engine::new(read, |n: &u32| *n));
    assert_eq!(engine.with(|r| r.item(0).copied()), Some(7));
}

#[test]
fn groups_gather_rows_in_order_of_first_appearance() {
    let mut host = Host::new();
    let engine = engine(&mut host, signal(items(&["b1", "a1", "b2", "a2"])));
    engine.set_group(Some(Rc::new(|i: &Item| i.name[..1].to_owned())));
    assert_eq!(names(&engine), ["b1", "b2", "a1", "a2"]);
    let groups = engine.with(|rows| {
        rows.groups()
            .iter()
            .map(|(row, name)| (*row, name.to_string()))
            .collect::<Vec<_>>()
    });
    assert_eq!(groups, [(0, "b".to_owned()), (2, "a".to_owned())]);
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
    assert!(!engine.with(|r| r.is_enabled(5)));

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
    assert_eq!(engine.with(|r| r.position(&8)), Some(7));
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
    let engine: Engine<Rc<u32>, u32> = host.mount(|| {
        let engine = Engine::new(
            remote(|_, reply: Reply<Rc<u32>>| reply.page(vec![Rc::new(5)], false)),
            |n: &Rc<u32>| **n,
        );
        engine.start();
        engine
    });
    assert_eq!(engine.with(|r| r.item(0).map(|n| **n)), Some(5));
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
        let color = cx.theme().text;
        if self.engine.status() == Status::Loading {
            cx.draw_text("loading".to_owned(), Point::new(0., bounds.y1), 14., color);
        }
        self.engine.with(|rows| {
            for row in 0..rows.len() {
                let text = rows.item(row).unwrap().name.clone();
                cx.draw_text(text, Point::new(0., row as f64 * 20.), 14., color);
            }
        });
    }
}

struct ProbeView<S>(S);

impl<S: IntoSource<Item>> View for ProbeView<S> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            let engine = Engine::new(self.0, |item: &Item| item.id);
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
