//! Items loaded on demand: the public loader contract and the request
//! bookkeeping behind it.
use super::{
    AnyItem, Changed, Items, KeyOf,
    diff::Keys,
    source::{IntoSource, Kind, Source},
};
use sagui_core::held::RcFn;
use sagui_core::{
    host::ui_dispatcher,
    platform::UiDispatcher,
    reactive::{Effect, RwSignal, on_cleanup, signal},
    timer::{Debounced, debounce},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

/// One sorted column. The first entry of [`Query::sort`] is the main order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Sort {
    /// The id of the column sorted by.
    pub column: String,
    /// Whether the order is from the largest value to the smallest.
    pub descending: bool,
}

impl Sort {
    /// From the smallest value of `column` to the largest.
    pub fn new(column: impl Into<String>) -> Self {
        Self {
            column: column.into(),
            descending: false,
        }
    }

    /// From the largest value to the smallest.
    #[inline(never)]
    pub fn descending(mut self) -> Self {
        self.descending = true;
        self
    }
}

/// What a [`remote`] loader is asked for. A test of a loader makes one from
/// [`Query::default`], the first page of 50 rows, and its methods.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Query {
    /// The search text, empty when there is none.
    pub text: String,
    /// The columns to sort by, the main one first; empty for the source's own order.
    pub sort: Vec<Sort>,
    /// Position of the first wanted row. For appended pages this is the number
    /// of rows received so far.
    pub offset: usize,
    /// The page size.
    pub limit: usize,
    /// The cursor passed to [`Reply::page_after`] by the previous page.
    pub cursor: Option<String>,
}

impl Default for Query {
    fn default() -> Self {
        Self {
            text: String::new(),
            sort: Vec::new(),
            offset: 0,
            limit: PAGE_SIZE,
            cursor: None,
        }
    }
}

impl Query {
    /// With this search text.
    #[inline(never)]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// Sorted by `sort` too, after the orders given before.
    #[inline(never)]
    pub fn sort(mut self, sort: Sort) -> Self {
        self.sort.push(sort);
        self
    }

    /// Asking for the rows from `offset` on.
    #[inline(never)]
    pub fn offset(mut self, offset: usize) -> Self {
        self.offset = offset;
        self
    }

    /// Asking for pages of `limit` rows.
    #[inline(never)]
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    /// With the cursor of the page before.
    #[inline(never)]
    pub fn cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }
}

/// How many rows a source asks for at a time, unless told otherwise.
const PAGE_SIZE: usize = 50;

/// `P` is the page: the items as the loader gave them, or without their type.
enum Answer<P> {
    Page {
        items: P,
        more: bool,
        total: Option<usize>,
        cursor: Option<String>,
    },
    Failed(String),
}

type Mailbox<T> = Arc<Mutex<Vec<(u64, Answer<Vec<T>>)>>>;

/// Where one request is answered. Use exactly one of the methods.
///
/// `Reply<T>` is `Send` when `T` is, so it can be moved to a worker thread or an
/// async task and answered there. The answer reaches the widget on the UI thread
/// through the tree's dispatcher, also when it is given right away. An answer to
/// a query that has since changed is ignored. Dropping a reply without answering
/// counts as a failure with an empty message.
///
/// ```compile_fail
/// let reply: sagui_widgets::Reply<std::rc::Rc<u8>> = unimplemented!();
/// std::thread::spawn(move || reply.page(Vec::new(), false));
/// ```
pub struct Reply<T> {
    // Only this part holds items, so it alone decides whether a reply is Send.
    mailbox: Mailbox<T>,
    request: u64,
    receiver: usize,
    dispatcher: UiDispatcher,
    answered: bool,
}

impl<T> Reply<T> {
    /// These rows, and whether there are more after them.
    pub fn page(self, items: Vec<T>, has_more: bool) {
        self.answer(Answer::Page {
            items,
            more: has_more,
            total: None,
            cursor: None,
        });
    }

    /// These rows, out of `total` matching rows.
    pub fn page_of(self, items: Vec<T>, total: usize) {
        self.answer(Answer::Page {
            items,
            more: false,
            total: Some(total),
            cursor: None,
        });
    }

    /// These rows, and the cursor that asks for the next ones. `None` ends the
    /// list.
    pub fn page_after(self, items: Vec<T>, next_cursor: Option<String>) {
        self.answer(Answer::Page {
            items,
            more: next_cursor.is_some(),
            total: None,
            cursor: next_cursor,
        });
    }

    /// The request failed. The message is shown to the user, and an empty one
    /// is replaced by a general text.
    pub fn fail(self, message: impl Into<String>) {
        self.answer(Answer::Failed(message.into()));
    }

    fn answer(mut self, answer: Answer<Vec<T>>) {
        self.send(answer);
    }

    fn send(&mut self, answer: Answer<Vec<T>>) {
        self.answered = true;
        if let Ok(mut mailbox) = self.mailbox.lock() {
            mailbox.push((self.request, answer));
        }
        let receiver = self.receiver;
        self.dispatcher.post(move || receive(receiver));
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        if !self.answered {
            self.send(Answer::Failed(String::new()));
        }
    }
}

type Receiver = RcFn<dyn Fn()>;
type Loader<T> = RcFn<dyn Fn(Query, Reply<T>)>;

/// A single request outside a [`remote`] source, for one branch of a tree.
/// `done` runs on the UI thread with the items, or with the failure message.
pub(crate) fn request<T: 'static>(
    dispatcher: UiDispatcher,
    done: impl FnOnce(Result<Vec<T>, String>) + 'static,
) -> Reply<T> {
    let receiver = NEXT_RECEIVER.fetch_add(1, Ordering::Relaxed);
    let mailbox = Mailbox::<T>::default();
    let answers = mailbox.clone();
    let done = std::cell::Cell::new(Some(done));
    let accept = move || {
        let answer = answers.lock().ok().and_then(|mut answers| answers.pop());
        let removed = RECEIVERS.with(|r| r.borrow_mut().remove(&receiver));
        drop(removed);
        if let (Some((_, answer)), Some(done)) = (answer, done.take()) {
            done(match answer {
                Answer::Page { items, .. } => Ok(items),
                Answer::Failed(message) => Err(message),
            });
        }
    };
    RECEIVERS.with(|r| r.borrow_mut().insert(receiver, RcFn::new(Rc::new(accept))));
    Reply {
        mailbox,
        request: 0,
        receiver,
        dispatcher,
        answered: false,
    }
}
thread_local! {
    static RECEIVERS: RefCell<sagui_core::map::Map<usize, Receiver>> = RefCell::default();
}
static NEXT_RECEIVER: AtomicUsize = AtomicUsize::new(1);

fn receive(id: usize) {
    let receiver = RECEIVERS.with(|r| r.borrow().get(&id).cloned());
    if let Some(receiver) = receiver {
        receiver();
    }
}

/// Items that are searched, sorted and paged by the application.
///
/// Created by [`remote`]. It is a plain value: pass it where a widget takes
/// items.
pub struct Remote<T: 'static> {
    load: Loader<T>,
    page_size: usize,
    debounce: Duration,
    min_chars: usize,
    preload: bool,
    total_into: Option<RwSignal<Option<usize>>>,
}

impl<T> Clone for Remote<T> {
    fn clone(&self) -> Self {
        Self {
            load: self.load.clone(),
            page_size: self.page_size,
            debounce: self.debounce,
            min_chars: self.min_chars,
            preload: self.preload,
            total_into: self.total_into,
        }
    }
}

/// Loads items on demand.
///
/// `load` runs on the UI thread and must not block: start the work, move the
/// [`Reply`] into it and return. Signals it reads are tracked, and a change
/// starts again from the first page, as does a new search text or sort. The old
/// rows stay until the first answer arrives. The rows are shown as received,
/// never filtered or sorted locally. Keys must be unique across pages: an item with
/// the key of one that is there takes its place.
///
/// A `list`, `table` or `tree` asks for the first page when it is shown. A
/// `select` and text suggestions wait until their list is first opened, or
/// something is typed in them; see [`preload`](Remote::preload).
///
/// Defaults: pages of 50, a 250 ms delay after the search text changes, and no
/// minimum text length.
pub fn remote<T>(load: impl Fn(Query, Reply<T>) + 'static) -> Remote<T> {
    crate::status::install_default_failed();
    Remote {
        load: RcFn::new(Rc::new(load)),
        page_size: PAGE_SIZE,
        debounce: Duration::from_millis(250),
        min_chars: 0,
        preload: false,
        total_into: None,
    }
}

impl<T> Remote<T> {
    /// Rows asked for at a time (default 50).
    #[inline(never)]
    pub fn page_size(mut self, rows: usize) -> Self {
        self.page_size = rows.max(1);
        self
    }

    /// How long typing must pause before a search is sent (default 250 ms).
    #[inline(never)]
    pub fn debounce(mut self, delay: Duration) -> Self {
        self.debounce = delay;
        self
    }

    /// Asks for the first page as soon as the widget is shown, also in a
    /// `select` or text suggestions, which otherwise wait to be opened. For
    /// short lists: the chosen item then shows its own label from the start.
    #[inline(never)]
    pub fn preload(mut self) -> Self {
        self.preload = true;
        self
    }

    /// Writes into `total` how many rows match the query, for a count beside
    /// the table. It comes from [`page_of`](Reply::page_of) and is `None` before
    /// the first answer and for a source that answers with
    /// [`page`](Reply::page), which says nothing about it. The old number stays
    /// while a new query is on its way.
    #[inline(never)]
    pub fn total_into(mut self, total: RwSignal<Option<usize>>) -> Self {
        self.total_into = Some(total);
        self
    }

    /// Characters needed before anything is loaded (default 0).
    #[inline(never)]
    pub fn min_chars(mut self, chars: usize) -> Self {
        self.min_chars = chars;
        self
    }
}

impl<T: 'static> IntoSource<T> for Remote<T> {
    fn into_source(self) -> Source<T> {
        Source::new(Kind::Remote(Box::new(move || {
            let load = self.load;
            let options = Options {
                page_size: self.page_size,
                debounce: self.debounce,
                min_chars: self.min_chars,
                preload: self.preload,
                total_into: self.total_into,
            };
            // The inbox is all that knows the type of the items.
            let inbox = |dispatcher, receiver| -> Rc<dyn Mail> {
                Rc::new(Inbox {
                    load,
                    dispatcher,
                    receiver,
                    mailbox: Mailbox::default(),
                })
            };
            Box::new(RemoteSource::new(options, Box::new(inbox))) as Box<dyn Driver>
        })))
    }
}

/// What the loading of a source is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Status {
    /// Nothing was asked for, for lack of search text.
    Idle,
    /// Waiting for a first page. Older rows may still be shown.
    Loading,
    LoadingMore,
    Failed(String),
    Ready,
}

/// Accepted rows, waiting to be keyed by the engine.
pub(crate) enum Delivery {
    Clear,
    Page {
        /// The first answer to a new query replaces every row.
        reset: bool,
        offset: usize,
        items: Rc<dyn Items>,
        total: Option<usize>,
        more: bool,
    },
}

/// The engine's view of a remote source. A trait object, so that none of this
/// is linked into an application that only has local items.
pub(crate) trait Driver {
    /// The rows that came, for a widget that places them itself.
    fn drain(&self) -> Vec<Delivery>;
    /// Puts the rows that came where they belong, tracked. Returns whether any
    /// did.
    fn deliver(&self, name: &dyn KeyOf, keys: &mut Keys, changed: &mut Changed) -> bool;
    /// Gives the rows to `f`, by slot.
    fn read(&self, f: &mut dyn FnMut(&dyn Items));
    fn control(&self) -> Rc<dyn Control>;
}

/// Loading, which is the same for every item type.
pub(crate) trait Control {
    /// Starts loading. Call once, inside the scope that owns the widget. When
    /// `lazy`, nothing is asked for until [`want`](Self::want), unless the
    /// source preloads.
    fn start(&self, lazy: bool);
    /// The rows are about to be shown. Text still waiting for a pause is sent
    /// with the first page once it comes, or right away when `now`.
    fn want(&self, now: bool);
    /// Forgets text that was not sent yet.
    fn cancel_text(&self);
    fn set_text(&self, text: &str);
    fn set_sort(&self, sort: Vec<Sort>);
    /// A tracked counter of status and row changes.
    fn version(&self) -> u64;
    fn status(&self) -> Status;
    /// The rows answer the text last given to [`set_text`](Self::set_text):
    /// nothing is waiting for a pause, on its way or failed.
    fn settled(&self) -> bool;
    fn total(&self) -> Option<usize>;
    fn has_more(&self) -> bool;
    fn load_more(&self);
    fn ensure_range(&self, range: std::ops::Range<usize>);
    fn retry(&self);
}

/// The part of a source that knows the type of its items.
trait Mail {
    /// Calls the loader, which may answer right away.
    fn load(&self, query: Query, request: u64);
    /// Takes the answers.
    fn take(&self) -> Vec<(u64, Answer<Rc<dyn Items>>)>;
}

struct Inbox<T: 'static> {
    load: Loader<T>,
    dispatcher: UiDispatcher,
    receiver: usize,
    mailbox: Mailbox<T>,
}

impl<T> Mail for Inbox<T> {
    fn load(&self, query: Query, request: u64) {
        (self.load)(
            query,
            Reply {
                mailbox: self.mailbox.clone(),
                request,
                receiver: self.receiver,
                dispatcher: self.dispatcher.clone(),
                answered: false,
            },
        );
    }

    fn take(&self) -> Vec<(u64, Answer<Rc<dyn Items>>)> {
        let answers = match self.mailbox.lock() {
            Ok(mut mailbox) => std::mem::take(&mut *mailbox),
            Err(_) => return Vec::new(),
        };
        let untyped = |(id, answer)| {
            let answer = match answer {
                Answer::Failed(message) => Answer::Failed(message),
                Answer::Page {
                    items,
                    more,
                    total,
                    cursor,
                } => Answer::Page {
                    items: Rc::new(items) as Rc<dyn Items>,
                    more,
                    total,
                    cursor,
                },
            };
            (id, answer)
        };
        answers.into_iter().map(untyped).collect()
    }
}

/// What was said about a [`Remote`] besides its loader.
struct Options {
    page_size: usize,
    debounce: Duration,
    min_chars: usize,
    preload: bool,
    total_into: Option<RwSignal<Option<usize>>>,
}

#[derive(Clone)]
struct Request {
    offset: usize,
    cursor: Option<String>,
    first: bool,
}

#[derive(Default)]
struct State {
    /// Text as last typed, and as last sent.
    typed: String,
    text: String,
    sort: Vec<Sort>,
    next_id: u64,
    pending: sagui_core::map::Map<u64, Request>,
    failed: Vec<Request>,
    error: String,
    idle: bool,
    /// The rows were asked to be shown, at the start or later.
    wanted: bool,
    /// The loader was reached for the current or an earlier query.
    sent: bool,
    /// A first page is coming once typing pauses.
    due: bool,
    total: Option<usize>,
    more: bool,
    received: usize,
    cursor: Option<String>,
    /// Pages asked for and answered, by page number.
    pages: sagui_core::map::Set<usize>,
}

impl State {
    fn loading_first(&self) -> bool {
        self.pending.values().any(|r| r.first) || self.failed.iter().any(|r| r.first)
    }
}

struct Shared {
    mail: Rc<dyn Mail>,
    options: Options,
    deliveries: RefCell<Vec<Delivery>>,
    state: RefCell<State>,
    reload: RwSignal<u64>,
    version: RwSignal<u64>,
}

impl Shared {
    fn changed(&self) {
        if let Some(total) = self.options.total_into {
            let now = self.state.borrow().total;
            total.set_if_changed(now);
        }
        self.version.update(|v| *v += 1);
    }

    /// Registers a request and calls the loader with nothing borrowed, so it may
    /// answer right away.
    fn send(&self, request: Request) {
        let (id, query) = {
            let mut state = self.state.borrow_mut();
            state.next_id += 1;
            let id = state.next_id;
            let query = Query {
                text: state.text.clone(),
                sort: state.sort.clone(),
                offset: request.offset,
                limit: self.options.page_size,
                cursor: request.cursor.clone(),
            };
            state.pending.insert(id, request);
            (id, query)
        };
        self.changed();
        self.mail.load(query, id);
    }

    /// Runs inside the reload effect: whatever `load` reads is a dependency.
    fn first_page(&self) {
        {
            let mut state = self.state.borrow_mut();
            if !state.wanted {
                return;
            }
            state.sent = true;
            state.due = false;
            state.pending.clear();
            state.failed.clear();
            state.pages.clear();
            state.idle = state.text.chars().count() < self.options.min_chars;
            if state.idle {
                *self.deliveries.borrow_mut() = vec![Delivery::Clear];
                state.total = None;
                state.more = false;
            }
        }
        if self.state.borrow().idle {
            self.changed();
        } else {
            self.send(Request {
                offset: 0,
                cursor: None,
                first: true,
            });
        }
    }

    fn accept(&self) {
        let mut any = false;
        for (id, answer) in self.mail.take() {
            let mut state = self.state.borrow_mut();
            // Not pending: it answers a query that is gone.
            let Some(request) = state.pending.remove(&id) else {
                continue;
            };
            any = true;
            match answer {
                Answer::Failed(message) => {
                    state.error = message;
                    state.failed.push(request);
                }
                Answer::Page {
                    items,
                    more,
                    total,
                    cursor,
                } => {
                    if request.first {
                        state.total = None;
                        state.received = 0;
                    }
                    let end = request.offset + items.count();
                    state.received = state.received.max(end);
                    state.pages.insert(request.offset / self.options.page_size);
                    if let Some(total) = total {
                        state.total = Some(total);
                        state.more = state.received < total;
                    } else {
                        state.more = more;
                        // The server says the list ends here after all.
                        if !more && state.total.is_some() {
                            state.total = Some(end);
                        }
                    }
                    state.cursor = cursor;
                    self.deliveries.borrow_mut().push(Delivery::Page {
                        reset: request.first,
                        offset: request.offset,
                        items,
                        total,
                        more,
                    });
                }
            }
        }
        if any {
            self.changed();
        }
    }
}

struct Controller {
    shared: Rc<Shared>,
    /// Applies the typed text once typing pauses.
    typing: Debounced,
}

/// Loaded rows by slot, as places in their page.
#[derive(Default)]
struct Loaded(Vec<Option<(Rc<dyn Items>, u32)>>);

impl Items for Loaded {
    fn count(&self) -> usize {
        self.0.len()
    }
    fn at(&self, slot: usize) -> Option<&AnyItem> {
        let (page, at) = self.0.get(slot)?.as_ref()?;
        page.at(*at as usize)
    }
}

struct RemoteSource {
    control: Rc<Controller>,
    rows: RefCell<Loaded>,
    /// The total is known, so pages land at their offset.
    sparse: Cell<bool>,
}

/// Makes what calls the loader and holds the answers.
type MakeMail = Box<dyn FnOnce(UiDispatcher, usize) -> Rc<dyn Mail>>;

impl RemoteSource {
    fn new(options: Options, mail: MakeMail) -> Self {
        let dispatcher = ui_dispatcher()
            .expect("remote() needs a tree whose host set a dispatcher (UiTree::set_dispatcher)");
        let receiver = NEXT_RECEIVER.fetch_add(1, Ordering::Relaxed);
        let control = Controller::new(mail(dispatcher, receiver), receiver, options);
        Self {
            control: Rc::new(control),
            rows: RefCell::default(),
            sparse: Cell::new(false),
        }
    }
}

impl Driver for RemoteSource {
    fn drain(&self) -> Vec<Delivery> {
        std::mem::take(&mut self.control.shared.deliveries.borrow_mut())
    }

    fn deliver(&self, name: &dyn KeyOf, keys: &mut Keys, changed: &mut Changed) -> bool {
        let _ = self.control.version();
        let deliveries = self.drain();
        let rows = &mut self.rows.borrow_mut().0;
        let any = !deliveries.is_empty();
        for delivery in deliveries {
            let Delivery::Page {
                reset,
                offset,
                items,
                total,
                more,
            } = delivery
            else {
                rows.clear();
                let old = std::mem::take(keys);
                keys.note_changes(old, changed);
                continue;
            };
            if reset {
                rows.clear();
            }
            // With a total the list is sparse and pages land where they were asked
            // for. Without one it only grows.
            let sparse = total.is_some() || self.sparse.get() && !reset;
            self.sparse.set(sparse);
            let page = super::Page {
                reset,
                offset,
                len: items.count(),
                total,
                more,
                sparse,
            };
            let key = |i| name.key(items.at(i).expect("a page has all its items"));
            let slots = keys.replace(&page, &key, changed);
            rows.resize_with(keys.slots.len(), || None);
            for (at, slot) in slots.into_iter().enumerate() {
                if let Some(slot) = slot {
                    rows[slot as usize] = Some((items.clone(), at as u32));
                }
            }
        }
        any
    }

    fn read(&self, f: &mut dyn FnMut(&dyn Items)) {
        f(&*self.rows.borrow());
    }

    fn control(&self) -> Rc<dyn Control> {
        self.control.clone()
    }
}

impl Controller {
    fn new(mail: Rc<dyn Mail>, receiver: usize, options: Options) -> Self {
        let delay = options.debounce;
        let shared = Rc::new(Shared {
            mail,
            options,
            deliveries: RefCell::default(),
            state: RefCell::new(State {
                idle: true,
                ..State::default()
            }),
            reload: signal(0),
            version: signal(0),
        });
        let weak = Rc::downgrade(&shared);
        RECEIVERS.with(|r| {
            r.borrow_mut().insert(
                receiver,
                RcFn::new(Rc::new(move || {
                    if let Some(shared) = weak.upgrade() {
                        shared.accept();
                    }
                })),
            )
        });
        on_cleanup(move || {
            let removed = RECEIVERS.try_with(|r| r.borrow_mut().remove(&receiver));
            drop(removed);
        });
        let weak = Rc::downgrade(&shared);
        let typing = debounce(delay, move || {
            if let Some(shared) = weak.upgrade() {
                let mut state = shared.state.borrow_mut();
                state.text = state.typed.clone();
                drop(state);
                shared.reload.update(|n| *n += 1);
            }
        });
        Self { shared, typing }
    }
}

impl Control for Controller {
    fn start(&self, lazy: bool) {
        self.shared.state.borrow_mut().wanted = !lazy || self.shared.options.preload;
        let shared = self.shared.clone();
        Effect::new(move || {
            let _ = shared.reload.get();
            shared.first_page();
        });
    }

    fn want(&self, now: bool) {
        let mut state = self.shared.state.borrow_mut();
        let first = !std::mem::replace(&mut state.wanted, true);
        if state.typed != state.text {
            if now {
                state.text = state.typed.clone();
            } else {
                // The pause under way sends it.
                state.due = state.typed.chars().count() >= self.shared.options.min_chars;
                drop(state);
                self.shared.changed();
                return;
            }
        } else if !first && state.sent {
            return;
        }
        drop(state);
        self.typing.cancel();
        self.shared.reload.update(|n| *n += 1);
    }

    fn cancel_text(&self) {
        let mut state = self.shared.state.borrow_mut();
        state.typed = state.text.clone();
        let due = std::mem::take(&mut state.due);
        drop(state);
        self.typing.cancel();
        if due {
            self.shared.changed();
        }
    }

    fn set_text(&self, text: &str) {
        let mut state = self.shared.state.borrow_mut();
        if state.typed == text {
            return;
        }
        state.typed = text.to_owned();
        // Clearing below the minimum does not wait for typing to stop.
        let short = text.chars().count() < self.shared.options.min_chars;
        if short || self.shared.options.debounce.is_zero() {
            let unchanged = state.text == text;
            state.text = text.to_owned();
            drop(state);
            self.typing.cancel();
            if !unchanged {
                self.shared.reload.update(|n| *n += 1);
            }
        } else if state.text == text && !state.idle {
            // Back to what was sent: nothing new to ask.
            drop(state);
            self.typing.cancel();
        } else {
            drop(state);
            self.typing.call();
        }
    }

    /// Sorting is a click, not typing: it is sent at once, with the latest text.
    fn set_sort(&self, sort: Vec<Sort>) {
        {
            let mut state = self.shared.state.borrow_mut();
            if state.sort == sort {
                return;
            }
            state.sort = sort;
            state.text = state.typed.clone();
        }
        self.typing.cancel();
        self.shared.reload.update(|n| *n += 1);
    }

    fn version(&self) -> u64 {
        self.shared.version.get()
    }

    fn status(&self) -> Status {
        let state = self.shared.state.borrow();
        if !state.failed.is_empty() {
            Status::Failed(state.error.clone())
        } else if state.due {
            Status::Loading
        } else if state.idle {
            Status::Idle
        } else if state.loading_first() {
            Status::Loading
        } else if !state.pending.is_empty() {
            Status::LoadingMore
        } else {
            Status::Ready
        }
    }

    fn settled(&self) -> bool {
        let state = self.shared.state.borrow();
        state.typed == state.text && !state.due && !state.loading_first()
    }

    fn total(&self) -> Option<usize> {
        self.shared.state.borrow().total
    }

    fn has_more(&self) -> bool {
        self.shared.state.borrow().more
    }

    fn load_more(&self) {
        let request = {
            let state = self.shared.state.borrow();
            if !state.more || state.idle || !state.pending.is_empty() || !state.failed.is_empty() {
                return;
            }
            Request {
                offset: state.received,
                cursor: state.cursor.clone(),
                first: false,
            }
        };
        // Signals read here belong to the first page's effect, not the caller.
        sagui_core::reactive::untracked(|| self.shared.send(request));
    }

    fn ensure_range(&self, range: std::ops::Range<usize>) {
        let size = self.shared.options.page_size;
        let (total, received) = {
            let state = self.shared.state.borrow();
            if state.idle || state.loading_first() || !state.failed.is_empty() {
                return;
            }
            (state.total, state.received)
        };
        let Some(total) = total else {
            // Without a total the list only grows at the end.
            if range.end >= received {
                self.load_more();
            }
            return;
        };
        for page in range.start / size..range.end.min(total).div_ceil(size) {
            let offset = page * size;
            let wanted = {
                let state = self.shared.state.borrow();
                !state.pages.contains(&page) && !state.pending.values().any(|r| r.offset == offset)
            };
            if wanted {
                let request = Request {
                    offset,
                    cursor: None,
                    first: false,
                };
                sagui_core::reactive::untracked(|| self.shared.send(request));
            }
        }
    }

    fn retry(&self) {
        let failed = std::mem::take(&mut self.shared.state.borrow_mut().failed);
        if failed.iter().any(|r| r.first) {
            self.shared.reload.update(|n| *n += 1);
            return;
        }
        for request in failed {
            sagui_core::reactive::untracked(|| self.shared.send(request));
        }
    }
}
