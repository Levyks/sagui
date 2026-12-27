//! [`router`]: which page an application is on, as a value of its own, with a
//! history to go back and forward in. [`link`] is a link to one of the pages.
//!
//! What only a host needs, such as the browser's address, is in [`routes`], which
//! `App::routes` links.

mod link;
mod path;
mod routes;
mod view;

pub use link::{Link, link};
pub use path::{PathParts, RoutePath};
#[doc(hidden)]
pub use routes::link_routes;
pub use view::RouterView;

use sagui_core::held::{BoxFn, RcFn};
use sagui_core::host::RouteStep;
use sagui_core::reactive::{RwSignal, on_cleanup, signal, untracked};
use sagui_core::tree::View;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A page in the history. Keys tell apart two visits to the same route.
struct Entry<R> {
    key: u64,
    route: R,
}

struct History<R> {
    entries: Vec<Rc<Entry<R>>>,
    index: usize,
}

impl<R> Clone for History<R> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            index: self.index,
        }
    }
}

impl<R> History<R> {
    fn current(&self) -> &Entry<R> {
        &self.entries[self.index]
    }
}

thread_local! {
    /// The last key given to a page. Unique across routers.
    static KEY: Cell<u64> = const { Cell::new(0) };
    /// The page being built, for the guards put up by it.
    static BUILDING: Cell<Option<u64>> = const { Cell::new(None) };
}

fn entry<R>(route: R) -> Rc<Entry<R>> {
    let key = KEY.get() + 1;
    KEY.set(key);
    Rc::new(Entry { key, route })
}

/// How many pages a history holds. Older ones are forgotten.
const LIMIT: usize = 100;

type Allow<R> = RcFn<dyn Fn(Leaving<R>) -> bool>;

struct Guard<R: 'static> {
    id: u64,
    /// The page that put it up, which is the only one it holds.
    page: Option<u64>,
    allow: Allow<R>,
}

/// How routes are written as paths, known after `App::routes`.
struct Paths<R: 'static> {
    write: fn(&R) -> String,
    read: fn(&str) -> Option<R>,
    unknown: BoxFn<dyn Fn(&str) -> R>,
}

/// How a host hears of the changes of page.
type Told = RcFn<dyn Fn(RouteStep)>;

/// What a router keeps that nothing on screen follows.
struct Side<R: 'static> {
    guards: RefCell<Vec<Guard<R>>>,
    last_guard: Cell<u64>,
    /// Counts the questions to guards: only the last one can still be answered.
    asked: Cell<u64>,
    /// The question for which the browser was sent back to the current page.
    rolled_back: Cell<u64>,
    paths: RefCell<Option<Rc<Paths<R>>>>,
    host: RefCell<Option<Told>>,
}

enum Change<R> {
    Go(R),
    Replace(R),
    /// To the page with this key.
    Travel(u64),
    /// To where a host's history has gone; `here` if the host is there already.
    Jump {
        to: History<R>,
        here: bool,
    },
}

impl<R: Clone> Clone for Change<R> {
    fn clone(&self) -> Self {
        match self {
            Self::Go(route) => Self::Go(route.clone()),
            Self::Replace(route) => Self::Replace(route.clone()),
            Self::Travel(key) => Self::Travel(*key),
            Self::Jump { to, here } => Self::Jump {
                to: to.clone(),
                here: *here,
            },
        }
    }
}

/// A change of page that a [guard](Router::guard) is asked about.
pub struct Leaving<R: 'static> {
    router: Router<R>,
    change: Change<R>,
    from: Rc<Entry<R>>,
    to: R,
    ticket: u64,
    guard: u64,
}

impl<R: Clone + 'static> Clone for Leaving<R> {
    fn clone(&self) -> Self {
        Self {
            router: self.router,
            change: self.change.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
            ticket: self.ticket,
            guard: self.guard,
        }
    }
}

impl<R: Clone + PartialEq + 'static> Leaving<R> {
    /// The page being left.
    pub fn from(&self) -> &R {
        &self.from.route
    }

    /// The page it would change to.
    pub fn to(&self) -> &R {
        &self.to
    }

    /// Makes the change after all, for a guard that returned `false`. Does nothing
    /// if the router has changed pages, or asked a guard again, since this one.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::{Leaving, router};
    /// let router = router("editor");
    /// let held = signal(None::<Leaving<&str>>);
    /// router.guard(move |leaving| {
    ///     held.set(Some(leaving)); // Ask the user, then `proceed`.
    ///     false
    /// });
    /// router.go("home");
    /// assert_eq!(router.current(), "editor");
    /// held.get().unwrap().proceed();
    /// assert_eq!(router.current(), "home");
    /// ```
    pub fn proceed(&self) {
        let router = self.router;
        if !router.state.is_alive() {
            return;
        }
        let side = router.side();
        let still = router.history().current().key == self.from.key;
        if side.asked.get() != self.ticket || !still {
            return;
        }
        let mut change = self.change.clone();
        if side.rolled_back.get() == self.ticket
            && let Change::Jump { here, .. } = &mut change
        {
            *here = false;
        }
        router.request(change, self.guard);
    }
}

/// Which page an application is on. A copy refers to the same router. Made by
/// [`router`].
pub struct Router<R: 'static> {
    state: RwSignal<History<R>>,
    side: RwSignal<Rc<Side<R>>>,
}

impl<R> Clone for Router<R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R> Copy for Router<R> {}

/// A router whose first page is `home`. A route is a value of your own, usually
/// an enum.
///
/// Make it once, outside the views that come and go, and show the current page with
/// [`Router::view`].
///
/// ```
/// use sagui_widgets::{button, label, router};
///
/// #[derive(Clone, PartialEq)]
/// enum Route {
///     Servers,
///     Server(String),
/// }
///
/// let router = router(Route::Servers);
/// let view = router.view(move |route| match route {
///     Route::Servers => label("All servers"),
///     Route::Server(name) => label(name),
/// });
/// router.go(Route::Server("nats-01".into()));
/// router.back();
/// assert!(router.can_go_forward());
/// ```
pub fn router<R: Clone + PartialEq + 'static>(home: R) -> Router<R> {
    Router {
        state: signal(History {
            entries: vec![entry(home)],
            index: 0,
        }),
        side: signal(Rc::new(Side {
            guards: RefCell::default(),
            last_guard: Cell::new(0),
            asked: Cell::new(0),
            rolled_back: Cell::new(0),
            paths: RefCell::default(),
            host: RefCell::default(),
        })),
    }
}

impl<R: Clone + PartialEq + 'static> Router<R> {
    /// The route of the page on show. Read in a view, a memo or an effect, it
    /// follows the changes.
    pub fn current(self) -> R {
        self.state.with(|history| history.current().route.clone())
    }

    /// Opens the page of `route`, after the current one. Pages that were ahead,
    /// after a [`back`](Self::back), are forgotten. Going to the current route does
    /// nothing.
    pub fn go(self, route: R) {
        self.request(Change::Go(route), 0);
    }

    /// Opens the page of `route` instead of the current one, which
    /// [`back`](Self::back) will not return to.
    pub fn replace(self, route: R) {
        self.request(Change::Replace(route), 0);
    }

    /// Changes the route of the page on show, which stays as it is: for a tab, a filter
    /// or a selected row that belongs in the address. [`current`](Self::current) and the
    /// address of a browser follow; guards are not asked, as nothing is left. The page is
    /// built with the new route if it ever has to be built again.
    ///
    /// ```
    /// use sagui_widgets::{label, router};
    /// #[derive(Clone, PartialEq)]
    /// enum Route {
    ///     Orders { selected: u32 },
    /// }
    /// let router = router(Route::Orders { selected: 1 });
    /// let view = router.view(move |_| {
    ///     label(move || match router.current() {
    ///         Route::Orders { selected } => format!("Order {selected}"),
    ///     })
    /// });
    /// router.set_current(Route::Orders { selected: 2 });
    /// assert!(!router.can_go_back());
    /// ```
    pub fn set_current(self, route: R) {
        let mut history = self.history();
        let entry = &mut history.entries[history.index];
        if entry.route != route {
            let key = entry.key;
            *entry = Rc::new(Entry { key, route });
            self.state.set(history);
            self.tell_trail(RouteStep::Replace);
        }
    }

    /// To the page before, if there is one.
    pub fn back(self) {
        self.travel(false);
    }

    /// To the page that [`back`](Self::back) left, if there is one.
    pub fn forward(self) {
        self.travel(true);
    }

    /// Whether there is a page before this one. Follows the changes.
    pub fn can_go_back(self) -> bool {
        self.state.with(|history| history.index > 0)
    }

    /// Whether there is a page to go forward to. Follows the changes.
    pub fn can_go_forward(self) -> bool {
        self.state
            .with(|history| history.index + 1 < history.entries.len())
    }

    /// Shows the page of the current route, built by `page`. Pages of the history
    /// stay as they were left, up to [`RouterView::keep`] of them. The history
    /// holds the last 100 pages. Back, Alt+Left,
    /// Alt+Right and the back and forward buttons of a mouse move through them.
    #[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
    pub fn view<V: View>(self, page: impl Fn(R) -> V + 'static) -> RouterView<R> {
        RouterView::new(
            self,
            RcFn::new(Rc::new(move |tree, route| page(route).build(tree))),
        )
    }

    /// Asks `allow` before a page is left. `true` lets it happen. On `false` the
    /// page stays, and [`Leaving::proceed`] makes the change later, after the user
    /// has said so.
    ///
    /// Called while a page of [`view`](Self::view) is built, the guard is for that
    /// page only and goes with it. Called elsewhere, it is asked about every change.
    /// Closing the window or the browser tab does not ask.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::router;
    /// let router = router("editor");
    /// let dirty = signal(true);
    /// router.guard(move |_| !dirty.get());
    /// router.go("home");
    /// assert_eq!(router.current(), "editor");
    /// ```
    pub fn guard(self, allow: impl Fn(Leaving<R>) -> bool + 'static) {
        let side = self.side();
        let id = side.last_guard.get() + 1;
        side.last_guard.set(id);
        let page = BUILDING.get().filter(|key| {
            self.state
                .with_untracked(|history| history.entries.iter().any(|entry| entry.key == *key))
        });
        let allow: Allow<R> = RcFn::new(Rc::new(allow));
        side.guards.borrow_mut().push(Guard { id, page, allow });
        on_cleanup(move || side.guards.borrow_mut().retain(|guard| guard.id != id));
    }

    fn side(self) -> Rc<Side<R>> {
        self.side.get_untracked()
    }

    fn history(self) -> History<R> {
        self.state.get_untracked()
    }

    /// Whether there is a page before, or with `forward` after. Follows nothing.
    fn reaches(self, forward: bool) -> bool {
        self.state.with_untracked(|history| {
            if forward {
                history.index + 1 < history.entries.len()
            } else {
                history.index > 0
            }
        })
    }

    fn travel(self, forward: bool) {
        if !self.reaches(forward) {
            return;
        }
        let history = self.history();
        let index = if forward {
            history.index + 1
        } else {
            history.index - 1
        };
        self.request(Change::Travel(history.entries[index].key), 0);
    }

    /// Asks the guards after `asked`, then makes the change.
    fn request(self, change: Change<R>, asked: u64) {
        let history = self.history();
        let from = history.entries[history.index].clone();
        let to = match &change {
            Change::Go(route) | Change::Replace(route) if *route == from.route => return,
            Change::Go(route) | Change::Replace(route) => route.clone(),
            Change::Travel(key) => match history.entries.iter().find(|entry| entry.key == *key) {
                Some(entry) => entry.route.clone(),
                None => return,
            },
            Change::Jump { to, .. } => to.current().route.clone(),
        };
        let side = self.side();
        let guards: Vec<(u64, Allow<R>)> = side
            .guards
            .borrow()
            .iter()
            .filter(|guard| guard.id > asked && guard.page.is_none_or(|key| key == from.key))
            .map(|guard| (guard.id, guard.allow.clone()))
            .collect();
        for (id, allow) in guards {
            let ticket = side.asked.get() + 1;
            side.asked.set(ticket);
            let leaving = Leaving {
                router: self,
                change: change.clone(),
                from: from.clone(),
                to: to.clone(),
                ticket,
                guard: id,
            };
            let allowed = untracked(|| allow(leaving));
            // It may have gone ahead by itself.
            if self.history().current().key != from.key {
                return;
            }
            if !allowed {
                // The browser has moved already: back to the page that stays.
                if let Change::Jump { here: true, .. } = &change {
                    side.rolled_back.set(ticket);
                    self.tell(RouteStep::Go { key: from.key });
                }
                return;
            }
        }
        self.apply(change);
    }

    fn apply(self, change: Change<R>) {
        let mut history = self.history();
        let step = match change {
            Change::Go(route) => {
                history.entries.truncate(history.index + 1);
                history.entries.push(entry(route));
                history.index += 1;
                if history.entries.len() > LIMIT {
                    history.entries.remove(0);
                    history.index -= 1;
                }
                Step::Push
            }
            Change::Replace(route) => {
                history.entries[history.index] = entry(route);
                Step::Replace
            }
            Change::Travel(key) => {
                let Some(index) = history.entries.iter().position(|entry| entry.key == key) else {
                    return;
                };
                history.index = index;
                Step::Travel
            }
            Change::Jump { to, here } => {
                history = to;
                if here { Step::None } else { Step::Travel }
            }
        };
        let key = history.current().key;
        self.state.set(history);
        match step {
            Step::Push => self.tell_trail(RouteStep::Push),
            Step::Replace => self.tell_trail(RouteStep::Replace),
            Step::Travel => self.tell(RouteStep::Go { key }),
            Step::None => {}
        }
    }

    fn tell(self, step: RouteStep) {
        let host = self.side().host.borrow().clone();
        if let Some(host) = host {
            host(step);
        }
    }

    /// The key and path of each page up to the current one, for a host's history.
    fn tell_trail(self, step: fn(Vec<(u64, String)>) -> RouteStep) {
        let side = self.side();
        let (paths, host) = (side.paths.borrow().clone(), side.host.borrow().clone());
        if let (Some(paths), Some(host)) = (paths, host) {
            let history = self.history();
            let trail = history.entries[..=history.index]
                .iter()
                .map(|entry| (entry.key, (paths.write)(&entry.route)))
                .collect();
            host(step(trail));
        }
    }

    /// Opens the page of `route` beside this one, such as in a new tab. `false`
    /// where there is no such thing.
    fn open_beside(self, route: &R) -> bool {
        let side = self.side();
        let (paths, host) = (side.paths.borrow().clone(), side.host.borrow().clone());
        match (paths, host) {
            (Some(paths), Some(host)) => {
                host(RouteStep::Open((paths.write)(route)));
                true
            }
            _ => false,
        }
    }
}

/// What a host is told after a change.
enum Step {
    Push,
    Replace,
    Travel,
    None,
}

impl<R: 'static> std::fmt::Debug for Router<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Router").finish_non_exhaustive()
    }
}
