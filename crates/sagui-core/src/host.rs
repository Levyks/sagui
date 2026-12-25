//! Services a tree lends to the views it mounts: the UI dispatcher set by the
//! host and the tree's timers.
use crate::localization::Localization;
use crate::reactive::{Memo, ReactiveScope, ReadSignal, RwSignal};
use crate::{platform::UiDispatcher, timer::Timers};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Reads the current date: year, month (1 to 12) and day of the month.
pub type TodaySource = Rc<dyn Fn() -> (i32, u8, u8)>;

/// What a tree offers while one of its views is being built.
#[derive(Clone)]
pub(crate) struct Host {
    pub dispatcher: Option<UiDispatcher>,
    pub timers: Timers,
    pub today: Option<TodaySource>,
    pub system_dark: Option<RwSignal<Option<bool>>>,
    pub locale: RwSignal<Option<Localization>>,
    pub window_hidden: Option<RwSignal<bool>>,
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
    /// `by` pages forward, or back if negative, to the page with `key`.
    Go { by: isize, key: u64 },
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
    static LOCALE: Cell<Option<RwSignal<Option<Localization>>>> = const { Cell::new(None) };
}

/// Remembers the locale of a new tree, for what is read before its first view, such as
/// the title of a window. One that is in use stays.
pub(crate) fn offer_locale(locale: RwSignal<Option<Localization>>) {
    if !LOCALE.get().is_some_and(RwSignal::is_alive) {
        LOCALE.set(Some(locale));
    }
}

/// Runs `read` with `locale` as that of the application, which has no tree yet.
pub(crate) fn with_locale<R>(locale: Option<Localization>, read: impl FnOnce() -> R) -> R {
    let mut scope = ReactiveScope::new();
    let previous = LOCALE.replace(Some(scope.signal(locale)));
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
    LOCALE.set(Some(host.locale));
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
    // The proleptic Gregorian calendar in eras of 400 years, starting in March.
    let z = (seconds / 86_400) as i64 + 719_468;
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
        .with(|current| current.borrow().as_ref().map(|host| host.locale))
        .or_else(|| LOCALE.get())
        .filter(|locale| locale.is_alive())
        .map(RwSignal::read_only)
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
            .and_then(|host| host.window_hidden)
            .map(RwSignal::read_only)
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
