use crate::color::Color;
use crate::geometry::Size;
use crate::id::NodeId;
use crate::reactive::{self, Binding, IntoReactive, ReactiveProp, RwSignal};
use crate::style::{Theme, ThemeMode, ThemeSource};
use crate::tree::UiTree;
use std::rc::Rc;
use std::time::Duration;

/// Controls how a system tray icon presents its context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TrayMenuMode {
    /// Presents the menu using `sagui`'s own themed popup window.
    #[default]
    Rendered,
    /// Presents the menu using the operating system's native popup menu.
    Native,
}

/// Disambiguates primary single-click vs double-click on a system tray icon.
///
/// Modeled after `Levyks/MewUI`'s `TrayClickDisambiguator`: when a double-click handler is
/// attached, single-click is held back for the system double-click interval so a double-click
/// never raises both `Click` and `DoubleClick`.
#[derive(Debug, Default, Clone)]
pub struct TrayClickDisambiguator {
    pending_single_click: bool,
    suppress_next_release: bool,
}

impl TrayClickDisambiguator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.pending_single_click = false;
        self.suppress_next_release = false;
    }

    /// Returns `true` if the caller should arm the double-click timer to fire a single-click later.
    pub fn on_primary_release(&mut self) -> bool {
        if self.suppress_next_release {
            self.suppress_next_release = false;
            self.pending_single_click = false;
            return false;
        }
        self.pending_single_click = true;
        true
    }

    /// Cancels any pending single-click and suppresses the trailing release of the double-click.
    pub fn on_primary_double_click(&mut self) {
        self.pending_single_click = false;
        self.suppress_next_release = true;
    }

    /// Keyboard activation always fires immediately and resets any pending click timer.
    pub fn on_keyboard_select(&mut self) {
        self.reset();
    }

    /// Returns `true` if a pending single-click should now be raised.
    pub fn on_double_click_time_elapsed(&mut self) -> bool {
        let fire = self.pending_single_click;
        self.pending_single_click = false;
        fire
    }
}

/// Monotonic time source abstracted so headless tests can drive a deterministic virtual clock.
pub trait Clock {
    fn now(&self) -> Duration;
}

/// Platform clipboard abstraction supporting both plain text and multi-format [`crate::event::DataObject`].
pub trait Clipboard {
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, text: &str);

    /// The text for a paste into a text field. A host that can only get it later
    /// returns `None` and has the field paste again when it has it.
    #[doc(hidden)]
    fn paste_text(&mut self) -> Option<String> {
        self.get_text()
    }

    /// The clipboard itself, for what only some can do, such as files: the
    /// caller asks for a type it knows, so that the code for it is linked only
    /// where it is called.
    #[doc(hidden)]
    fn as_any(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }

    fn get_data(&mut self) -> crate::event::DataObject {
        let mut obj = crate::event::DataObject::new();
        if let Some(t) = self.get_text() {
            obj.set_text(t);
        }
        obj
    }

    fn set_data(&mut self, data: &crate::event::DataObject) {
        if let Some(t) = data.get_text() {
            self.set_text(&t);
        }
    }
}

/// Simple in-memory rich clipboard used by default and in headless tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryClipboard {
    data: crate::event::DataObject,
}

impl MemoryClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(&self) -> Option<String> {
        self.data.get_text()
    }
}

impl Clipboard for MemoryClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.data.get_text()
    }

    fn set_text(&mut self, text: &str) {
        self.data.set_text(text);
    }

    fn get_data(&mut self) -> crate::event::DataObject {
        self.data.clone()
    }

    fn set_data(&mut self, data: &crate::event::DataObject) {
        self.data = data.clone();
    }
}

/// Recursive menu entry for a system tray icon (works in both `TrayMenuMode::Native` and `TrayMenuMode::Rendered`).
#[derive(Clone)]
#[non_exhaustive]
pub enum TrayMenuItem {
    Action {
        label: String,
        enabled: bool,
        on_click: Rc<dyn Fn()>,
    },
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<TrayMenuItem>,
    },
    Separator,
}

impl TrayMenuItem {
    pub fn action(label: impl Into<String>, on_click: impl Fn() + 'static) -> Self {
        Self::Action {
            label: label.into(),
            enabled: true,
            on_click: Rc::new(on_click),
        }
    }

    pub fn submenu(label: impl Into<String>, items: Vec<TrayMenuItem>) -> Self {
        Self::Submenu {
            label: label.into(),
            enabled: true,
            items,
        }
    }

    pub fn disabled(label: impl Into<String>) -> Self {
        Self::Action {
            label: label.into(),
            enabled: false,
            on_click: Rc::new(|| {}),
        }
    }

    pub fn separator() -> Self {
        Self::Separator
    }
}

/// Shared live tray-menu model factory. Rendered tray menus re-evaluate it while open;
/// OS-native menus use one snapshot because most platforms own their menu structure.
pub type TrayMenuBuilder = Rc<dyn Fn() -> Vec<TrayMenuItem>>;

/// Configuration for a system tray icon attached to a `sagui` application.
pub struct TrayIconConfig {
    pub tooltip: String,
    /// A tooltip given to [`new`](TrayIconConfig::new) as a signal or closure.
    pub tooltip_source: Option<ReactiveProp<String>>,
    /// Optional reactive tooltip signal for dynamic tray tooltip updates.
    pub tooltip_signal: Option<RwSignal<String>>,
    pub menu_mode: TrayMenuMode,
    /// Optional RGBA32 icon `(pixels, width, height)`. Falls back to a built-in `sagui` icon.
    pub icon_rgba: Option<(Vec<u8>, u32, u32)>,
    pub menu_items: Vec<TrayMenuItem>,
    /// Optional dynamic menu builder invoked each time the tray menu opens.
    pub menu_builder: Option<TrayMenuBuilder>,
    pub on_click: Option<Box<dyn FnMut()>>,
    pub on_double_click: Option<Box<dyn FnMut()>>,
    /// Return `false` to cancel opening the tray menu (matching `Levyks/MewUI`).
    pub on_menu_opening: Option<Box<dyn FnMut() -> bool>>,
}

impl Default for TrayIconConfig {
    fn default() -> Self {
        Self {
            tooltip: "sagui".to_owned(),
            tooltip_source: None,
            tooltip_signal: None,
            menu_mode: TrayMenuMode::Rendered,
            icon_rgba: None,
            menu_items: Vec::new(),
            menu_builder: None,
            on_click: None,
            on_double_click: None,
            on_menu_opening: None,
        }
    }
}

impl TrayIconConfig {
    /// An icon with this tooltip. A signal or closure, such as one that reads
    /// the language, changes the tooltip of the icon when it changes.
    ///
    /// ```
    /// use sagui_core::platform::TrayIconConfig;
    /// use sagui_core::reactive::signal;
    /// let jobs = signal(2);
    /// let tray = TrayIconConfig::new(move || format!("{} jobs", jobs.get()));
    /// assert_eq!(tray.tooltip, "2 jobs");
    /// ```
    pub fn new(tooltip: impl IntoReactive<String>) -> Self {
        let (tooltip, tooltip_source) = match tooltip.into_reactive() {
            ReactiveProp::Static(tooltip) => (tooltip, None),
            changing => (reactive::untracked(|| changing.eval()), Some(changing)),
        };
        Self {
            tooltip,
            tooltip_source,
            ..Self::default()
        }
    }

    pub fn tooltip_signal(mut self, sig: RwSignal<String>) -> Self {
        self.tooltip_signal = Some(sig);
        self.tooltip_source = None;
        self
    }

    pub fn menu_builder(mut self, f: impl Fn() -> Vec<TrayMenuItem> + 'static) -> Self {
        self.menu_builder = Some(Rc::new(f));
        self
    }

    pub fn menu_mode(mut self, mode: TrayMenuMode) -> Self {
        self.menu_mode = mode;
        self
    }

    pub fn icon_rgba(mut self, rgba: Vec<u8>, width: u32, height: u32) -> Self {
        self.icon_rgba = Some((rgba, width, height));
        self
    }

    pub fn menu(mut self, items: Vec<TrayMenuItem>) -> Self {
        self.menu_items = items;
        self
    }

    pub fn on_click(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }

    pub fn on_double_click(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_double_click = Some(Box::new(f));
        self
    }

    pub fn on_menu_opening(mut self, f: impl FnMut() -> bool + 'static) -> Self {
        self.on_menu_opening = Some(Box::new(f));
        self
    }
}

/// Priority level for work posted to [`UiDispatcher`] (equivalent to MewUI's `DispatcherPriority`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub enum DispatcherPriority {
    Background = 0,
    #[default]
    Normal = 1,
    High = 2,
}

/// Coalescing key for [`UiDispatcher::post_merged`] so bursty updates collapse into one callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DispatcherMergeKey(pub u64);

/// Initial screen placement for a top-level window (equivalent to MewUI's `WindowStartupLocation`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub enum WindowStartupLocation {
    #[default]
    Default,
    CenterScreen,
    Manual(crate::geometry::Point),
}

/// A closure posted to the UI thread.
type UiTask = Box<dyn FnOnce() + Send>;

/// Thread-safe handle for posting closures from background threads / async tasks onto the UI thread.
#[derive(Clone)]
pub struct UiDispatcher {
    shutdown: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    sender: std::sync::Arc<dyn Fn(UiTask) + Send + Sync>,
    pending_merge_keys: std::sync::Arc<std::sync::Mutex<rustc_hash::FxHashSet<DispatcherMergeKey>>>,
}

impl UiDispatcher {
    pub fn new(sender: impl Fn(Box<dyn FnOnce() + Send>) + Send + Sync + 'static) -> Self {
        Self {
            sender: std::sync::Arc::new(sender),
            shutdown: None,
            pending_merge_keys: std::sync::Arc::new(std::sync::Mutex::new(
                rustc_hash::FxHashSet::default(),
            )),
        }
    }

    /// Connect a host-specific clean shutdown request.
    pub fn with_shutdown(mut self, callback: impl Fn() + Send + Sync + 'static) -> Self {
        self.shutdown = Some(std::sync::Arc::new(callback));
        self
    }
    /// Request orderly host teardown, including native tray resources.
    pub fn request_shutdown(&self) -> bool {
        if let Some(close) = &self.shutdown {
            close();
            true
        } else {
            false
        }
    }

    /// Posts `f` to run on the UI thread (and wakes the event loop).
    pub fn post(&self, f: impl FnOnce() + Send + 'static) {
        (self.sender)(Box::new(f));
    }

    /// Posts `f` with an explicit [`DispatcherPriority`].
    pub fn post_with_priority(
        &self,
        _priority: DispatcherPriority,
        f: impl FnOnce() + Send + 'static,
    ) {
        self.post(f);
    }

    /// Posts `f` coalesced under `key`: if another callback with the same `key` is already queued
    /// and has not yet executed, the duplicate is dropped.
    pub fn post_merged(&self, key: DispatcherMergeKey, f: impl FnOnce() + Send + 'static) {
        let should_post = self
            .pending_merge_keys
            .lock()
            .map(|mut set| set.insert(key))
            .unwrap_or(true);
        if !should_post {
            return;
        }
        let keys = self.pending_merge_keys.clone();
        self.post(move || {
            if let Ok(mut set) = keys.lock() {
                set.remove(&key);
            }
            f();
        });
    }

    /// Post at most one outstanding timer callback. The mounting scope
    /// cancels the worker on disposal. Returning false stops the timer.
    ///
    /// # Panics
    ///
    /// When `interval` is zero.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn spawn_timer(
        &self,
        interval: web_time::Duration,
        callback: impl FnMut() -> bool + Send + 'static,
    ) -> TimerHandle {
        use std::sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        };
        assert!(!interval.is_zero(), "expected a non-zero timer interval");
        let dispatcher = self.clone();
        let alive = Arc::new(AtomicBool::new(true));
        let running = alive.clone();
        let (cancel, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let callback = Arc::new(Mutex::new(callback));
            while running.load(Ordering::Acquire)
                && matches!(
                    wait.recv_timeout(interval),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                )
            {
                let cb = callback.clone();
                let active = running.clone();
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                dispatcher.post(move || {
                    if active.load(Ordering::Acquire) && !(cb.lock().unwrap())() {
                        active.store(false, Ordering::Release);
                    }
                    let _ = tx.send(());
                });
                // A closed event loop drops the queued closure and disconnects rx.
                while running.load(Ordering::Acquire) {
                    match rx.recv_timeout(web_time::Duration::from_millis(100)) {
                        Ok(()) => break,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                            running.store(false, Ordering::Release);
                            return;
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            }
            running.store(false, Ordering::Release);
        });
        let timer = TimerHandle { alive, cancel };
        let scoped = timer.clone();
        crate::reactive::on_cleanup(move || scoped.cancel());
        timer
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub struct TimerHandle {
    alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
    cancel: std::sync::mpsc::Sender<()>,
}
#[cfg(not(target_arch = "wasm32"))]
impl TimerHandle {
    pub fn cancel(&self) {
        if self.alive.swap(false, std::sync::atomic::Ordering::AcqRel) {
            let _ = self.cancel.send(());
        }
    }
    pub fn is_running(&self) -> bool {
        self.alive.load(std::sync::atomic::Ordering::Acquire)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn disposing_owner_cancels_queued_timer_callback() {
    use crate::reactive::ReactiveScope;
    use std::time::Duration;
    let (tx, rx) = std::sync::mpsc::channel();
    let dispatcher = UiDispatcher::new(move |task| tx.send(task).unwrap());
    let mut owner = ReactiveScope::new();
    let timer = owner.run(|| {
        dispatcher.spawn_timer(Duration::from_millis(1), || panic!("disposed callback ran"))
    });
    let queued = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    drop(owner);
    assert!(!timer.is_running());
    queued();
}

/// Configuration for launching a `sagui` application window.
/// See [`App::on_backend`](crate::app::App::on_backend).
pub type BackendCallback = Box<dyn FnMut(&'static str, Option<&str>)>;

/// See [`App::app_id`](crate::app::App::app_id).
#[doc(hidden)]
#[derive(Default)]
pub struct Identity {
    pub app_id: Option<String>,
    /// What parts of a host that are linked only where they are asked for, such as
    /// `App::remember_window`, leave for it. Only the host knows its type.
    pub extension: Option<Box<dyn std::any::Any>>,
}

/// What a second start of the application was started with, for
/// `App::single_instance`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SecondStart {
    /// The arguments, without the name of the program.
    pub args: Vec<std::ffi::OsString>,
    /// The folder it was started in, which relative paths in the arguments are from.
    pub cwd: std::path::PathBuf,
}

impl SecondStart {
    #[doc(hidden)]
    pub fn new(args: Vec<std::ffi::OsString>, cwd: std::path::PathBuf) -> Self {
        Self { args, cwd }
    }
}

pub struct AppConfig {
    pub benchmark: bool,
    pub console_shutdown: bool,
    pub title: String,
    pub title_signal: Option<crate::reactive::ReadSignal<String>>,
    pub size: Size,
    pub decorations: bool,
    pub resizable: bool,
    pub background: Option<Color>,
    /// The theme of every window.
    pub theme: ThemeSource,
    /// Light, dark or the system's, `None` if the app did not say. See
    /// [`App::theme_mode`](crate::app::App::theme_mode).
    pub theme_mode: Option<crate::reactive::ReactiveProp<ThemeMode>>,
    /// `None` follows the system's reduced-motion setting.
    pub reduced_motion: Option<bool>,
    pub localization: Option<crate::localization::Localization>,
    pub localization_signal: Option<crate::reactive::ReadSignal<crate::localization::Localization>>,
    pub maximized_signal: Option<Binding<bool>>,
    pub tray: Option<TrayIconConfig>,
    /// Optional default OS font family name (e.g. `"Inter"`, `"Consolas"`).
    pub font_family: Option<String>,
    /// Optional custom TTF/OTF font bytes (works on desktop `sw`/`wgpu` and WebAssembly).
    pub font_bytes: Option<std::sync::Arc<[u8]>>,
    /// What `App::app_id` and what goes by it leave for the host.
    #[doc(hidden)]
    pub identity: Option<Box<Identity>>,
    /// See [`App::mount_id`](crate::app::App::mount_id).
    pub mount_id: Option<String>,
    /// Optional window icon (`rgba`, `width`, `height`).
    pub icon_rgba: Option<(Vec<u8>, u32, u32)>,
    /// Optional OS backdrop material (Windows 11 Mica / Acrylic / Tabbed).
    pub backdrop: crate::style::WindowBackdrop,
    /// Optional callback invoked when the user drops an OS file onto the window.
    pub on_file_drop: Option<Box<dyn FnMut(std::path::PathBuf)>>,
    /// See [`App::on_backend`](crate::app::App::on_backend).
    pub on_backend: Option<BackendCallback>,
    /// See [`App::prepare_tree`](crate::app::App::prepare_tree).
    pub prepare_tree: Option<fn(&mut crate::tree::UiTree)>,
    /// Optional callback invoked once the event loop's thread-safe `UiDispatcher` is ready.
    pub on_dispatcher_ready: Option<Box<dyn FnOnce(UiDispatcher)>>,
    /// Optional minimum window size constraint in logical DIPs.
    pub min_size: Option<Size>,
    /// Optional maximum window size constraint in logical DIPs.
    pub max_size: Option<Size>,
    /// Initial window placement on screen.
    pub startup_location: WindowStartupLocation,
    /// Launches window in borderless fullscreen mode.
    pub fullscreen: bool,
    /// Keeps window above normal top-level windows.
    pub always_on_top: bool,
    /// Close veto / deferral callback: return `false` to cancel window closing.
    pub on_closing: Option<Box<dyn FnMut() -> bool>>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            benchmark: false,
            console_shutdown: false,
            title: "sagui".to_owned(),
            title_signal: None,
            size: Size::new(520.0, 360.0),
            decorations: true,
            resizable: true,
            background: None,
            theme: ThemeSource::Fixed(Theme::sagui()),
            theme_mode: None,
            reduced_motion: None,
            localization: None,
            localization_signal: None,
            maximized_signal: None,
            tray: None,
            font_family: None,
            font_bytes: None,
            identity: None,
            mount_id: None,
            icon_rgba: None,
            backdrop: crate::style::WindowBackdrop::None,
            on_file_drop: None,
            on_backend: None,
            prepare_tree: None,
            on_dispatcher_ready: None,
            min_size: None,
            max_size: None,
            startup_location: WindowStartupLocation::Default,
            fullscreen: false,
            always_on_top: false,
            on_closing: None,
        }
    }
}

/// Boxed root-view builder passed into a `PlatformHost`.
pub type RootBuilder = Box<dyn FnOnce(&mut UiTree) -> NodeId>;

/// Platform host abstraction implemented by `sagui-winit`, custom native hosts, or headless runners.
pub trait PlatformHost {
    /// Runs the application event loop with a main window built by `build_root` (or windowless if `None`).
    fn run(self, config: AppConfig, build_root: Option<RootBuilder>);
}
