//! [`load`]: one thing fetched and shown, and [`task`]: something done when asked.

use crate::label::localized_label;
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::{
    geometry::{BoxConstraints, Point, Rect, Size},
    host::{ui_dispatcher, window_hidden},
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    reactive::{
        self, Effect, FxHashSet, Memo, ReadSignal, RwSignal, batch, on_cleanup, signal, untracked,
    },
    render::PaintCx,
    task::{MaybeSend, Task, has_spawner, start},
    timer::{Debounced, debounce},
    tree::{AnyView, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget},
};
use smallvec::SmallVec;
use std::{
    any::Any,
    cell::{Cell, RefCell},
    fmt::Display,
    future::Future,
    rc::Rc,
    time::Duration,
};

/// How long a load on a spawner shows nothing before its loading view, so that
/// an answer that is there at once does not flash one.
const GRACE: Duration = Duration::from_millis(100);

/// Where a [`load`] stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadState {
    /// The first answer is on its way.
    Loading,
    /// There is a value.
    Ready,
    /// There is a value, and a newer one is on its way.
    Refreshing,
    /// The last request failed. [`Load::value`] still has what a refresh could
    /// not replace.
    Failed,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Flight {
    busy: bool,
    /// Asked for with a value on screen, which says that it is busy.
    marked: bool,
    /// Still within the grace of a spawner.
    quiet: bool,
}

/// The error of a request, as it came. Its text is made when it is read, so that one that
/// is worded by a signal, such as the language, changes with it.
#[derive(Clone)]
struct Failure {
    /// `None` where the future panicked.
    error: Option<Rc<dyn Any>>,
    text: fn(&dyn Any) -> String,
    #[cfg(debug_assertions)]
    kind: &'static str,
}

impl Failure {
    fn new<E: Display + 'static>(error: Option<E>) -> Self {
        Self {
            error: error.map(|error| Rc::new(error) as Rc<dyn Any>),
            text: |error| (error.downcast_ref::<E>()).map_or_else(String::new, E::to_string),
            #[cfg(debug_assertions)]
            kind: std::any::type_name::<E>(),
        }
    }

    fn text(&self) -> String {
        let error = self.error.as_deref();
        error.map_or_else(String::new, |error| (self.text)(error))
    }

    fn of<E: 'static>(&self) -> Option<Rc<E>> {
        let found = self.error.clone()?.downcast().ok();
        #[cfg(debug_assertions)]
        if found.is_none() {
            let asked = std::any::type_name::<E>();
            eprintln!(
                "sagui: error_as::<{asked}>() of a request whose error is {}",
                self.kind
            );
        }
        found
    }
}

/// The text of the error in `signal`. The error is taken out first: its text may read
/// other signals.
fn text_of(signal: RwSignal<Option<Failure>>) -> Option<String> {
    signal.get().map(|failure| failure.text())
}

fn clear(signal: RwSignal<Option<Failure>>) {
    if signal.with_untracked(Option::is_some) {
        signal.set(None);
    }
}

type FailedView = RcFn<dyn Fn(String, std::rc::Rc<dyn Fn()>) -> AnyView>;

#[derive(Default, Clone)]
struct Looks {
    loading: Option<RcFn<dyn Fn() -> AnyView>>,
    failed: Option<FailedView>,
}

struct Shared {
    /// Bumped to ask again.
    again: RwSignal<u64>,
    /// Whether the last of those was the timer's.
    timed: Cell<bool>,
    /// The timer of [`Load::every`] has passed and nothing was asked since.
    due: RwSignal<bool>,
    hidden: Option<ReadSignal<bool>>,
    task: RefCell<Option<Task>>,
    /// Views of this load in the tree.
    views: Cell<usize>,
    gone: Cell<bool>,
}

/// One value fetched by a future, made by [`load`]. It is `Copy` and belongs to
/// the view that made it, like a signal. Reading it in a view or a memo follows
/// it.
pub struct Load<T: 'static> {
    value: RwSignal<Option<T>>,
    error: RwSignal<Option<Failure>>,
    flight: RwSignal<Flight>,
    looks: RwSignal<Looks>,
    shared: RwSignal<Rc<Shared>>,
}

impl<T> Clone for Load<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Load<T> {}

impl<T> std::fmt::Debug for Load<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Load").finish_non_exhaustive()
    }
}

/// Runs the future that `request` makes and keeps its value or its error.
///
/// Signals read while `request` makes the future are followed, as in a memo: a
/// change asks again, drops the request under way and forgets the old value.
/// Read them before the `async` block. The request stops when the view that
/// made it goes away.
///
/// The future is polled on the UI thread, which needs no runtime and works in the
/// browser. It must not block. `App::spawner` hands it to tokio or another
/// executor; on native targets it has to be `Send` either way. A future that
/// panics counts as failed.
///
/// ```
/// use sagui_widgets::{label, load};
/// use sagui_core::{reactive::signal, tree::View};
/// fn server() -> impl View {
///     let selected = signal(1);
///     let server = load(move || {
///         let id = selected.get();
///         async move { Ok::<_, String>(format!("server {id}")) }
///     });
///     server.view(|name| label(name))
/// }
/// ```
///
/// # Panics
///
/// Outside a mounted view. Also when the request writes a signal that it read,
/// which would ask again for ever.
pub fn load<T, E, Fut>(request: impl Fn() -> Fut + 'static) -> Load<T>
where
    Fut: Future<Output = Result<T, E>> + MaybeSend + 'static,
    T: MaybeSend + 'static,
    E: Display + MaybeSend + 'static,
{
    let dispatcher = ui_dispatcher()
        .expect("load() needs a mounted view in a tree with a dispatcher (UiTree::set_dispatcher)");
    let shared = Rc::new(Shared {
        again: signal(0),
        timed: Cell::new(false),
        due: signal(false),
        hidden: window_hidden(),
        task: RefCell::new(None),
        views: Cell::new(0),
        gone: Cell::new(false),
    });
    let load = Load {
        value: signal(None),
        error: signal(None),
        flight: signal(Flight::default()),
        looks: signal(Looks::default()),
        shared: signal(shared.clone()),
    };
    let Load {
        value,
        error,
        flight,
        ..
    } = load;
    let grace = has_spawner().then(|| {
        debounce(GRACE, move || {
            flight.update(|flight| flight.quiet = false);
        })
    });
    // Before the future is dropped, and before the signals that dropping it may
    // write are gone.
    let ending = shared.clone();
    assert!(
        on_cleanup(move || {
            ending.gone.set(true);
            let task = ending.task.borrow_mut().take();
            drop(task);
        }),
        "create load() while a view is mounted"
    );
    let mut before: Option<(FxHashSet<SignalId>, u64)> = None;
    let mut served = 0;
    Effect::new(move || {
        let again = shared.again.get();
        if shared.gone.get() {
            return;
        }
        let fresh = before
            .as_ref()
            .is_some_and(|(read, at)| reactive::dependencies_changed_since(read, *at));
        let asked = std::mem::replace(&mut served, again) != again;
        let timed = asked && !fresh && shared.timed.get();
        let old = shared.task.borrow_mut().take();
        drop(old);
        // So that reading a memo does not look like a write below.
        reactive::dirty_signals_since(u64::MAX);
        let epoch = reactive::current_epoch();
        let (future, read) = reactive::track_reads(&request);
        reactive::track_again(&read);
        let task = start(&dispatcher, future, move |answer| {
            if !value.is_alive() {
                return;
            }
            batch(|| {
                match answer {
                    Some(Ok(answer)) => {
                        clear(error);
                        value.set(Some(answer));
                    }
                    failed => {
                        if fresh {
                            forget(value);
                        }
                        error.set(Some(Failure::new(failed.and_then(Result::err))));
                    }
                }
                flight.set_if_changed(Flight::default());
            });
        });
        assert!(
            !reactive::dependencies_changed_since(&read, epoch),
            "load(): the request wrote a signal that it reads, so it would load again for \
             ever; read it with get_untracked or write another one"
        );
        before = Some((read, epoch));
        if task.is_none() {
            return;
        }
        *shared.task.borrow_mut() = task;
        batch(|| {
            let has_value = value.with_untracked(Option::is_some) && !fresh;
            if fresh {
                forget(value);
            }
            if fresh || !(has_value || timed) {
                clear(error);
            }
            flight.set_if_changed(Flight {
                busy: true,
                marked: has_value && asked && !timed,
                quiet: grace.is_some(),
            });
            if let Some(grace) = &grace {
                grace.call();
            }
        });
    });
    load
}

fn forget<T: 'static>(value: RwSignal<Option<T>>) {
    if value.with_untracked(Option::is_some) {
        value.set(None);
    }
}

impl<T: 'static> Load<T> {
    /// Where the load stands.
    pub fn state(self) -> LoadState {
        let value = self.value.with(Option::is_some);
        if self.flight.get().busy {
            if value {
                LoadState::Refreshing
            } else {
                LoadState::Loading
            }
        } else if self.error.with(Option::is_some) {
            LoadState::Failed
        } else if value {
            LoadState::Ready
        } else {
            LoadState::Loading
        }
    }

    /// The last value that arrived.
    pub fn value(self) -> Option<T>
    where
        T: Clone,
    {
        self.value.get()
    }

    /// Why the last request failed. It stays while a refresh is on its way, and
    /// is empty where the future panicked. The text is made here: an error worded by
    /// a signal, such as the language in use, is followed too.
    pub fn error(self) -> Option<String> {
        text_of(self.error)
    }

    /// The error itself, of the type that the request gives, to tell errors apart or to
    /// word them where they are shown:
    ///
    /// ```
    /// use sagui_core::tree::View;
    /// use sagui_widgets::{button, label, load, vstack};
    /// #[derive(Debug, PartialEq)]
    /// enum ApiError {
    ///     Offline,
    ///     Denied(String),
    /// }
    /// # impl std::fmt::Display for ApiError {
    /// #     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{self:?}") }
    /// # }
    /// fn server() -> impl View {
    ///     let server = load(|| async { Err::<String, _>(ApiError::Offline) });
    ///     server
    ///         .error_view(move |text, retry| {
    ///             let text = match server.error_as::<ApiError>().as_deref() {
    ///                 Some(ApiError::Offline) => "You are offline".to_owned(),
    ///                 _ => text,
    ///             };
    ///             vstack((label(text), button("Retry").on_click(move || retry())))
    ///         })
    ///         .view(|name| label(name))
    /// }
    /// ```
    ///
    /// `None` without an error, and where the future panicked. Debug builds say on
    /// standard error when `E` is not the type of the request.
    pub fn error_as<E: 'static>(self) -> Option<Rc<E>> {
        self.error.get().and_then(|failure| failure.of())
    }

    /// Whether the first value is on its way.
    pub fn is_loading(self) -> bool {
        self.flight.get().busy && !self.value.with(Option::is_some)
    }

    /// Whether a newer value is on its way while there is one.
    pub fn is_refreshing(self) -> bool {
        self.flight.get().busy && self.value.with(Option::is_some)
    }

    /// Asks again after a failure. A value that is there stays.
    pub fn retry(self) {
        self.ask(false);
    }

    /// Asks again. The value stays until the new one arrives, and also when the
    /// request fails. A request under way is dropped.
    pub fn refresh(self) {
        self.ask(false);
    }

    fn ask(self, timed: bool) {
        if !self.shared.is_alive() {
            return;
        }
        let shared = self.shared.get_untracked();
        shared.timed.set(timed);
        shared.again.update(|again| *again += 1);
    }

    /// The timer's turn: skipped while the request before is under way.
    fn take_due(self) {
        let shared = self.shared.get_untracked();
        shared.due.set(false);
        if !self.flight.get_untracked().busy {
            self.ask(true);
        }
    }

    /// Refreshes again and again, `interval` after the last time. It pauses while
    /// the window is minimised or the page hidden, and while its
    /// [`view`](Self::view) is hidden, and catches up when it is seen again. A
    /// slow request is waited for, never doubled. These refreshes show no busy
    /// mark. Call it where the load is made.
    ///
    /// # Panics
    ///
    /// Outside a mounted view.
    #[inline(never)]
    pub fn every(self, interval: Duration) -> Self {
        let shared = self.shared.get_untracked();
        let (due, hidden) = (shared.due, shared.hidden);
        let again: Rc<RefCell<Option<Debounced>>> = Rc::default();
        let next = again.clone();
        let timer = debounce(interval, move || {
            due.set(true);
            let next = next.borrow().clone();
            if let Some(next) = next {
                next.call();
            }
        });
        timer.call();
        *again.borrow_mut() = Some(timer);
        // With a view, the view takes its turn, so only when it is seen.
        Effect::new(move || {
            if due.get() && !hidden.is_some_and(ReadSignal::get) && shared.views.get() == 0 {
                untracked(|| self.take_due());
            }
        });
        self
    }

    /// What to show while the first value is on its way, in place of the muted
    /// "Loading…".
    #[inline(never)]
    pub fn loading_view<V: View + 'static>(self, make: impl Fn() -> V + 'static) -> Self {
        self.looks
            .update(|looks| looks.loading = Some(RcFn::new(Rc::new(move || make().boxed()))));
        self
    }

    /// What to show for a failure, in place of the message with a Retry button.
    /// `make` gets the message and what Retry does. Above a value that a refresh
    /// could not replace, it is shown with the value below it.
    #[inline(never)]
    pub fn error_view<V: View + 'static>(
        self,
        make: impl Fn(String, std::rc::Rc<dyn Fn()>) -> V + 'static,
    ) -> Self {
        self.looks.update(|looks| {
            looks.failed = Some(RcFn::new(Rc::new(move |message, retry| {
                make(message, retry).boxed()
            })));
        });
        self
    }

    /// Shows the value with `show`, and until then "Loading…" or why it failed
    /// with a Retry button. The view is built again when the value changes, not
    /// when a refresh brings the same one. A mark in the corner says that a
    /// [`refresh`](Self::refresh) is under way.
    pub fn view<V: View + 'static>(self, show: impl Fn(T) -> V + 'static) -> LoadView
    where
        T: Clone + PartialEq,
    {
        let seen = Memo::new(move || self.value.get());
        let shared = self.shared.get_untracked();
        let due = shared.due;
        let flight = self.flight;
        let failure = self.error;
        LoadView {
            modifiers: Default::default(),
            key: BoxFn::new(Box::new(move || {
                let value = seen.with(Option::is_some);
                let error = text_of(failure);
                let flight = flight.get();
                Key {
                    body: if value {
                        Body::Value(seen.revision())
                    } else if error.is_some() {
                        Body::Nothing
                    } else if flight.quiet {
                        Body::Quiet
                    } else {
                        Body::Loading
                    },
                    error,
                    marked: value && flight.marked,
                    due: due.get(),
                }
            })),
            content: BoxFn::new(Box::new(move || {
                let value = self.value.get_untracked().expect("there is a value");
                show(value).boxed()
            })),
            looks: self.looks,
            retry: Rc::new(move || self.retry()),
            take_due: BoxFn::new(Box::new(move || self.take_due())),
            shared,
        }
    }
}

#[derive(Clone, PartialEq)]
enum Body {
    Nothing,
    Quiet,
    Loading,
    /// The revision of the value shown.
    Value(u64),
}

#[derive(Clone, PartialEq)]
struct Key {
    body: Body,
    error: Option<String>,
    marked: bool,
    due: bool,
}

/// The view made by [`Load::view`].
pub struct LoadView {
    modifiers: sagui_core::tree::Modifiers,
    key: BoxFn<dyn Fn() -> Key>,
    content: BoxFn<dyn Fn() -> AnyView>,
    looks: RwSignal<Looks>,
    retry: std::rc::Rc<dyn Fn()>,
    take_due: BoxFn<dyn Fn()>,
    shared: Rc<Shared>,
}

impl LoadView {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for LoadView {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        self.shared.views.set(self.shared.views.get() + 1);
        let id = tree.insert_widget(
            Loaded {
                view: self,
                key: None,
                body: None,
                error: None,
                phase: 0.0,
                name: String::new(),
                lost: None,
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

struct Loaded {
    view: LoadView,
    key: Option<Key>,
    /// What was built, and what for.
    body: Option<(Body, NodeId)>,
    error: Option<(String, NodeId)>,
    /// Turns of the busy mark.
    phase: f64,
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    name: String,
    /// The focus was on something that was taken away, such as Retry, and
    /// waits for what comes in its place. Whether it showed.
    lost: Option<bool>,
}

impl Drop for Loaded {
    fn drop(&mut self) {
        let views = &self.view.shared.views;
        views.set(views.get() - 1);
    }
}

/// Radius of the busy mark.
const MARK: f64 = 7.0;

impl Loaded {
    fn marked(&self) -> bool {
        self.key.as_ref().is_some_and(|key| key.marked)
    }

    fn mark_rect(&self, bounds: Rect) -> Rect {
        let side = MARK * 2.0 + 4.0;
        Rect::new(bounds.x1 - side, bounds.y0, bounds.x1, bounds.y0 + side)
    }
}

impl Widget for Loaded {
    fn localization_changed(&mut self, localization: &Localization) {
        localization
            .message(Message::Loading)
            .clone_into(&mut self.name);
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (key, read) = reactive::track_reads(|| (self.view.key)());
        let changed = self.key.as_ref() != Some(&key);
        self.key = Some(key);
        (changed, read)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let Some(key) = self.key.clone() else {
            return false;
        };
        let looks = self.view.looks.get_untracked();
        let mut changed = false;
        let focus = tree.focus_now().filter(|_| tree.may_move_focus_in(self_id));
        if self.error.as_ref().map(|(message, _)| message) != key.error.as_ref() {
            changed = true;
            self.error = key.error.map(|message| {
                let retry = self.view.retry.clone();
                let gap = f64::from(tree.theme().metrics.gap_label);
                let shown = message.clone();
                let id = tree.mount(|tree| match &looks.failed {
                    Some(make) => make(shown, retry).build(tree),
                    None => crate::status::default_failed(shown, retry, gap).build(tree),
                });
                (message, id)
            });
        }
        if self.body.as_ref().map(|(body, _)| body) != Some(&key.body) {
            changed = true;
            let gap = f64::from(tree.theme().metrics.gap_label);
            let id = match key.body {
                Body::Nothing | Body::Quiet => None,
                Body::Loading => Some(tree.mount(|tree| match &looks.loading {
                    Some(make) => make().build(tree),
                    None => default_loading(gap).build(tree),
                })),
                Body::Value(_) => Some(tree.mount(|tree| (self.view.content)().build(tree))),
            };
            self.body = id.map(|id| (key.body, id));
        }
        if changed {
            let children = self
                .error
                .iter()
                .map(|(_, id)| *id)
                .chain(self.body.iter().map(|(_, id)| *id))
                .collect();
            tree.replace_children(self_id, children);
        }
        if changed {
            if let Some((_, visible)) = focus
                && tree.focus_now().is_none()
            {
                self.lost = Some(visible);
            }
            // Unless the user has gone elsewhere meanwhile.
            if let Some(visible) = self.lost
                && (tree.focus_now().is_some() || tree.focus_into(self_id, visible))
            {
                self.lost = None;
            }
        }
        changed
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let size = match *children {
            [] => constraints.constrain(Size::ZERO),
            [only] => cx.measure_child(only, constraints),
            [error, body, ..] => {
                let max = constraints.max;
                let min = Size::new(constraints.min.width, 0.0);
                let above = cx.measure_child(error, BoxConstraints::new(min, max));
                let rest = Size::new(max.width, (max.height - above.height).max(0.0));
                let below = cx.measure_child(body, BoxConstraints::new(min, rest));
                constraints.constrain(Size::new(
                    above.width.max(below.width),
                    above.height + below.height,
                ))
            }
        };
        cx.wraps(children);
        size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        match *children {
            [] => {}
            [only] => cx.arrange_child(only, bounds),
            [error, body, ..] => {
                let height = cx
                    .measure_child(
                        error,
                        BoxConstraints::new(Size::new(bounds.width(), 0.0), bounds.size()),
                    )
                    .height
                    .min(bounds.height());
                let at = bounds.y0 + height;
                cx.arrange_child(error, Rect::new(bounds.x0, bounds.y0, bounds.x1, at));
                cx.arrange_child(body, Rect::new(bounds.x0, at, bounds.x1, bounds.y1));
            }
        }
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        let shared = &self.view.shared;
        if shared.due.is_alive()
            && shared.due.get_untracked()
            && !shared.hidden.is_some_and(ReadSignal::get_untracked)
        {
            (self.view.take_due)();
        }
        if !self.marked() {
            return (false, false);
        }
        let next = crate::progress_ring::spinner_phase(now);
        let changed = (next - self.phase).abs() > 1e-3;
        self.phase = next;
        (changed, true)
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        if self.marked() {
            let color = cx.theme().colors.accent;
            let at = self.mark_rect(bounds).center();
            crate::progress_ring::spinner(cx, Point::new(at.x, at.y), MARK, self.phase, color);
        }
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Node, Role};
        if !self.marked() {
            return Vec::new();
        }
        let mut node = Node::new(Role::ProgressIndicator);
        node.set_label(self.name.clone());
        node.set_busy();
        vec![sagui_core::tree::SemanticChild::new(
            "busy",
            self.mark_rect(bounds),
            node,
        )]
    }
}

fn default_loading(gap: f64) -> impl View {
    crate::vstack((localized_label(Message::Loading).muted(),))
        .align(sagui_core::style::Alignment::Center)
        .padding(gap)
}

type Done<T> = Box<dyn FnOnce(Result<T, Failure>)>;

/// What is told of an answer, kept to be called once it is there.
type Then<T> = RefCell<Option<RcFn<dyn Fn(T)>>>;

struct Acting<A, T: 'static> {
    start: BoxFn<dyn Fn(A, Done<T>) -> Option<Task>>,
    succeeded: Then<T>,
    failed: Then<String>,
    task: RefCell<Option<Task>>,
    gone: Cell<bool>,
}

/// Something the user starts, such as a deletion, made by [`task`]. It is `Copy`
/// and belongs to the view that made it, like a signal.
pub struct Action<A: 'static, T: 'static = ()> {
    busy: RwSignal<bool>,
    error: RwSignal<Option<Failure>>,
    acting: RwSignal<Rc<Acting<A, T>>>,
}

impl<A, T> Clone for Action<A, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<A, T> Copy for Action<A, T> {}

impl<A, T> std::fmt::Debug for Action<A, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Action").finish_non_exhaustive()
    }
}

/// Makes an [`Action`] of the future that `work` returns. Nothing runs until
/// [`Action::run`]. Give it to [`Button::action`](crate::button::Button::action),
/// or call `run` yourself. The future runs as that of [`load`] does, and stops
/// when the view that made it goes away.
///
/// ```
/// use sagui_widgets::{button, task};
/// use sagui_core::tree::View;
/// fn delete() -> impl View {
///     let delete = task(|()| async { Ok::<_, String>(()) });
///     button("Delete stream").danger().action(delete)
/// }
/// ```
///
/// # Panics
///
/// Outside a mounted view.
pub fn task<A, T, E, Fut>(work: impl Fn(A) -> Fut + 'static) -> Action<A, T>
where
    A: 'static,
    Fut: Future<Output = Result<T, E>> + MaybeSend + 'static,
    T: MaybeSend + 'static,
    E: Display + MaybeSend + 'static,
{
    let dispatcher = ui_dispatcher()
        .expect("task() needs a mounted view in a tree with a dispatcher (UiTree::set_dispatcher)");
    let acting = Rc::new(Acting {
        start: BoxFn::new(Box::new(move |argument, done: Done<T>| {
            start(&dispatcher, work(argument), move |answer| {
                done(match answer {
                    Some(Ok(value)) => Ok(value),
                    failed => Err(Failure::new(failed.and_then(Result::err))),
                });
            })
        })),
        succeeded: RefCell::new(None),
        failed: RefCell::new(None),
        task: RefCell::new(None),
        gone: Cell::new(false),
    });
    let action = Action {
        busy: signal(false),
        error: signal(None),
        acting: signal(acting.clone()),
    };
    assert!(
        on_cleanup(move || {
            acting.gone.set(true);
            let task = acting.task.borrow_mut().take();
            drop(task);
        }),
        "create task() while a view is mounted"
    );
    action
}

impl<A: 'static, T: 'static> Action<A, T> {
    /// Starts it. Does nothing while it is under way, so it cannot be done twice.
    pub fn run(self, argument: A) {
        if !self.busy.is_alive() || self.busy.get_untracked() {
            return;
        }
        let acting = self.acting.get_untracked();
        if acting.gone.get() {
            return;
        }
        batch(|| {
            self.busy.set(true);
            clear(self.error);
        });
        let (busy, error) = (self.busy, self.error);
        let after = acting.clone();
        let done: Done<T> = Box::new(move |answer| {
            if !busy.is_alive() {
                return;
            }
            match answer {
                Ok(value) => {
                    busy.set(false);
                    let then = after.succeeded.borrow().clone();
                    if let Some(then) = then {
                        then(value);
                    }
                }
                Err(failure) => {
                    batch(|| {
                        busy.set(false);
                        error.set(Some(failure.clone()));
                    });
                    let then = after.failed.borrow().clone();
                    if let Some(then) = then {
                        then(untracked(|| failure.text()));
                    }
                }
            }
        });
        let task = untracked(|| (acting.start)(argument, done));
        // Without one it is over, and `on_success` may have started the next.
        if task.is_some() {
            let old = acting.task.replace(task);
            drop(old);
        }
    }

    /// Whether it is under way.
    pub fn busy(self) -> bool {
        self.busy.get()
    }

    /// Why the last run failed, until the next one. Empty where the future
    /// panicked. The text follows the language as that of [`Load::error`] does.
    pub fn error(self) -> Option<String> {
        text_of(self.error)
    }

    /// The error itself, as [`Load::error_as`] gives it. It is there when
    /// [`on_error`](Self::on_error) runs.
    pub fn error_as<E: 'static>(self) -> Option<Rc<E>> {
        self.error.get().and_then(|failure| failure.of())
    }

    /// Runs on the UI thread with what a successful run returned, to close a
    /// dialog or refresh a list.
    #[inline(never)]
    pub fn on_success(self, then: impl Fn(T) + 'static) -> Self {
        *self.acting.get_untracked().succeeded.borrow_mut() = Some(RcFn::new(Rc::new(then)));
        self
    }

    /// Runs on the UI thread with the message of a failed run, to show a toast.
    #[inline(never)]
    pub fn on_error(self, then: impl Fn(String) + 'static) -> Self {
        *self.acting.get_untracked().failed.borrow_mut() = Some(RcFn::new(Rc::new(then)));
        self
    }
}
