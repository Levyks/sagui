//! Services a tree lends to the views it mounts: the UI dispatcher set by the
//! host and the tree's timers.
use crate::localization::Localization;
use crate::reactive::{Memo, ReactiveScope, ReadSignal, RwSignal};
use crate::{platform::UiDispatcher, timer::Timers};
use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};

/// Reads the current date: year, month (1 to 12) and day of the month.
pub type TodaySource = Rc<dyn Fn() -> (i32, u8, u8)>;

/// What a tree offers while one of its views is being built.
#[derive(Clone)]
pub(crate) struct Host {
    pub dispatcher: Option<UiDispatcher>,
    pub timers: Timers,
    pub today: Option<TodaySource>,
    pub system_dark: Option<RwSignal<Option<bool>>>,
    pub locale: Rc<OnDemand<Option<Localization>>>,
    pub window_hidden: Option<Rc<OnDemand<bool>>>,
}

/// A value of a tree that views may follow. The signal is made when the first one
/// asks, so that a program in which none does has no code for it.
pub(crate) struct OnDemand<T: 'static> {
    now: RefCell<T>,
    signal: OnceCell<Signal<T>>,
}

struct Signal<T: 'static> {
    signal: RwSignal<T>,
    set: fn(RwSignal<T>, T),
    _scope: ReactiveScope,
}

impl<T: Clone + 'static> OnDemand<T> {
    pub fn new(now: T) -> Rc<Self> {
        Rc::new(Self {
            now: RefCell::new(now),
            signal: OnceCell::new(),
        })
    }

    pub fn set(&self, value: T) {
        // First, for what the signal wakes.
        self.now.replace(value.clone());
        if let Some(live) = self.signal.get() {
            (live.set)(live.signal, value);
        }
    }

    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.now.borrow())
    }

    fn follow(&self) -> ReadSignal<T> {
        let live = self.signal.get_or_init(|| {
            let mut scope = ReactiveScope::new();
            Signal {
                signal: scope.signal(self.now.borrow().clone()),
                set: |signal, value| signal.set(value),
                _scope: scope,
            }
        });
        live.signal.read_only()
    }
}

/// What a host tells and asks of the application's router. `App::routes`
/// installs one, so an application that does not call it has no such code.
#[doc(hidden)]
pub trait RouteService {
    /// The path the application was started at. Takes the place of the first page.
    fn start(&self, path: &str);
    /// The arguments of the start (`first`) or of a second one.
    fn arguments(&self, args: &[std::ffi::OsString], first: bool);
    /// A link the system opened the application with.
    fn open_url(&self, url: &str);
    /// The pages a history still has after a reload, as in [`moved`](Self::moved).
    fn restore(&self, trail: Vec<(u64, String)>);
    /// The browser moved to another entry of its history, which holds `trail`: the
    /// key and path of each page up to it, the first page first.
    fn moved(&self, trail: Vec<(u64, String)>);
    /// Whether there is a page before, or with `forward` after, this one.
    fn can_move(&self, forward: bool) -> bool;
    /// Tells `told` of every change from now on.
    fn listen(&self, told: Box<dyn Fn(RouteStep)>);
}

/// A change of the current page, for a host that keeps a history of its own.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub enum RouteStep {
    /// A new page: the key and path of each page up to it.
    Push(Vec<(u64, String)>),
    /// Another page instead of the current one.
    Replace(Vec<(u64, String)>),
    /// Back or forward to the page with `key`, which the host has been told of.
    Go { key: u64 },
    /// The path to show beside this one, as in a new tab.
    Open(String),
}

thread_local! {
    static ROUTES: RefCell<Option<Rc<dyn RouteService>>> = const { RefCell::new(None) };
}

/// See [`RouteService`].
#[doc(hidden)]
pub fn install_routes(service: Rc<dyn RouteService>) {
    let old = ROUTES.with(|routes| routes.replace(Some(service)));
    // Dropped outside the borrow: it may own anything.
    drop(old);
}

/// The router of this thread, if the application gave one to `App::routes`.
#[doc(hidden)]
pub fn routes() -> Option<Rc<dyn RouteService>> {
    ROUTES.with(|routes| routes.borrow().clone())
}

thread_local! {
    static PC_SHORTCUTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CURRENT: RefCell<Option<Host>> = const { RefCell::new(None) };
    /// The locale of the tree that mounted a view last, for event handlers.
    static LOCALE: RefCell<Weak<OnDemand<Option<Localization>>>> =
        const { RefCell::new(Weak::new()) };
}

/// Remembers the locale of a new tree, for what is read before its first view, such as
/// the title of a window. One that is in use stays.
pub(crate) fn offer_locale(locale: &Rc<OnDemand<Option<Localization>>>) {
    LOCALE.with_borrow_mut(|known| {
        if known.strong_count() == 0 {
            *known = Rc::downgrade(locale);
        }
    });
}

/// Runs `read` with `locale` as that of the application, which has no tree yet.
pub(crate) fn with_locale<R>(locale: Option<Localization>, read: impl FnOnce() -> R) -> R {
    let locale = OnDemand::new(locale);
    let previous = LOCALE.replace(Rc::downgrade(&locale));
    let result = read();
    LOCALE.set(previous);
    result
}

/// Restores the previous host services when dropped.
pub(crate) struct Entered(Option<Host>);

impl Drop for Entered {
    fn drop(&mut self) {
        let previous = self.0.take();
        let _ = CURRENT.try_with(|current| current.replace(previous));
    }
}

pub(crate) fn enter(host: Host) -> Entered {
    LOCALE.set(Rc::downgrade(&host.locale));
    Entered(CURRENT.with(|current| current.replace(Some(host))))
}

pub(crate) fn timers() -> Option<Timers> {
    CURRENT.with(|current| current.borrow().as_ref().map(|host| host.timers.clone()))
}

/// Where the tree that is mounting the current view reads today's date.
///
/// Call it while a view is built and keep the result; calling that reads the
/// date at that moment. A host or a test replaces it with
/// [`UiTree::set_today_source`](crate::tree::UiTree::set_today_source). The
/// default is the system clock in UTC, which is a day off for part of the day
/// away from Greenwich.
pub fn today_source() -> TodaySource {
    CURRENT
        .with(|current| {
            current
                .borrow()
                .as_ref()
                .and_then(|host| host.today.clone())
        })
        .unwrap_or_else(|| Rc::new(utc_today))
}

fn utc_today() -> (i32, u8, u8) {
    let seconds = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    date_of(seconds as i64)
}

/// The date of a moment, in seconds since the start of 1970. Give it local seconds for
/// the local date.
#[doc(hidden)]
pub fn date_of(seconds: i64) -> (i32, u8, u8) {
    // The proleptic Gregorian calendar in eras of 400 years, starting in March.
    let z = seconds.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = (month_from_march + 2) % 12 + 1;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year as i32, month as u8, day as u8)
}

/// The moment of a date and time, as [`date_of`] takes it.
#[doc(hidden)]
pub fn seconds_of((year, month, day): (i64, i64, i64), (h, m, s): (i64, i64, i64)) -> i64 {
    let year = year - i64::from(month <= 2);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = year.div_euclid(400) * 146_097 + day_of_era - 719_468;
    days * 86_400 + h * 3600 + m * 60 + s
}

thread_local! {
    static OFFSET: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
}

/// Fixes what `sagui::utc_offset` answers on this thread, for a test.
pub fn fix_utc_offset(seconds: Option<i32>) {
    OFFSET.set(seconds);
}

/// See [`fix_utc_offset`].
#[doc(hidden)]
pub fn fixed_utc_offset() -> Option<i32> {
    OFFSET.get()
}

/// Whether the system is set to dark, live. `false` where the system does not
/// say, such as on most Linux desktops, and outside a mount.
///
/// Call it while a view is built. An app that only wants to follow the system
/// needs no code: see [`App::theme_mode`](crate::app::App::theme_mode).
pub fn system_dark() -> Memo<bool> {
    let signal =
        CURRENT.with(|current| current.borrow().as_ref().and_then(|host| host.system_dark));
    Memo::new(move || signal.and_then(|signal| signal.get()) == Some(true))
}

/// The locale of the tree that is mounting the current view, live. Outside a mount,
/// such as in an event handler, it is that of the tree that mounted a view last.
/// `None` before the first view. For crates that translate an application's own text.
pub fn localization() -> Option<ReadSignal<Option<Localization>>> {
    CURRENT
        .with(|current| current.borrow().as_ref().map(|host| host.locale.clone()))
        .or_else(|| LOCALE.with_borrow(Weak::upgrade))
        .map(|locale| locale.follow())
}

/// Whether nothing of the window can be seen: it is minimised, or the browser
/// page or the Android activity is in the background. Live, and `None` outside a
/// mount. A view that polls or animates something of its own can stop then.
///
/// Call it while a view is built.
pub fn window_hidden() -> Option<ReadSignal<bool>> {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .and_then(|host| host.window_hidden.as_ref())
            .map(|hidden| hidden.follow())
    })
}

/// The dispatcher of the tree that is mounting the current view.
///
/// Call it while a view is built, then move the handle into callbacks or worker
/// threads. Returns `None` outside a mount and in a tree whose host set no
/// dispatcher. The desktop, browser and headless hosts all set one.
pub fn ui_dispatcher() -> Option<UiDispatcher> {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .and_then(|host| host.dispatcher.clone())
    })
}

/// Lets text fields on this thread take the shortcuts of a PC on a Mac as well, so that
/// a headless test does the same everywhere.
#[doc(hidden)]
pub fn accept_pc_shortcuts() {
    PC_SHORTCUTS.set(true);
}

/// See [`accept_pc_shortcuts`].
#[doc(hidden)]
pub fn pc_shortcuts() -> bool {
    PC_SHORTCUTS.get()
}

/// Files dragged over the page, from the listeners of `drop_zone` to the tree. Only
/// what a program calls of this is linked.
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub mod page {
    use crate::event::DroppedFiles;
    use crate::geometry::Point;
    use std::any::Any;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    pub enum FileNews {
        Over(Point, DroppedFiles),
        Left,
        Dropped(Point, DroppedFiles),
    }

    thread_local! {
        static CANVAS: RefCell<Option<Rc<dyn Any>>> = const { RefCell::new(None) };
        static NEWS: RefCell<Vec<FileNews>> = const { RefCell::new(Vec::new()) };
        static WANTED: Cell<bool> = const { Cell::new(false) };
    }

    /// The host gives the `HtmlCanvasElement` it draws on.
    pub fn set_canvas(canvas: Rc<dyn Any>) {
        CANVAS.set(Some(canvas));
    }

    pub fn canvas() -> Option<Rc<dyn Any>> {
        CANVAS.with_borrow(Clone::clone)
    }

    /// The host looks at it after the next turn of its loop: wake it.
    pub fn tell(news: FileNews) {
        NEWS.with_borrow_mut(|all| all.push(news));
    }

    pub(crate) fn has_news() -> bool {
        NEWS.with_borrow(|all| !all.is_empty())
    }

    pub(crate) fn take_news() -> Vec<FileNews> {
        NEWS.take()
    }

    pub(crate) fn set_wanted(wanted: bool) {
        WANTED.set(wanted);
    }

    /// Whether something would take the files where they last were.
    pub fn wanted() -> bool {
        WANTED.get()
    }
}
