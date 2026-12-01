use crate::color::Color;
use crate::geometry::Size;
use crate::id::NodeId;
use crate::reactive::RwSignal;
use crate::style::Theme;
use crate::tree::UiTree;
use std::rc::Rc;
use std::time::Duration;

/// Controls how a system tray icon presents its context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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

/// Platform clipboard abstraction (in-memory in headless tests, OS clipboard on desktop).
pub trait Clipboard {
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, text: &str);
}

/// Simple in-memory clipboard used by default and in headless tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryClipboard {
    text: Option<String>,
}

impl MemoryClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
}

impl Clipboard for MemoryClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.text.clone()
    }

    fn set_text(&mut self, text: &str) {
        self.text = Some(text.to_owned());
    }
}

/// Recursive menu entry for a system tray icon (works in both `TrayMenuMode::Native` and `TrayMenuMode::Rendered`).
#[derive(Clone)]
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

/// Configuration for a system tray icon attached to a `sagui` application.
pub struct TrayIconConfig {
    pub tooltip: String,
    pub menu_mode: TrayMenuMode,
    /// Optional RGBA32 icon `(pixels, width, height)`. Falls back to a built-in `sagui` icon.
    pub icon_rgba: Option<(Vec<u8>, u32, u32)>,
    pub menu_items: Vec<TrayMenuItem>,
    pub on_click: Option<Box<dyn FnMut()>>,
    pub on_double_click: Option<Box<dyn FnMut()>>,
    /// Return `false` to cancel opening the tray menu (matching `Levyks/MewUI`).
    pub on_menu_opening: Option<Box<dyn FnMut() -> bool>>,
}

impl Default for TrayIconConfig {
    fn default() -> Self {
        Self {
            tooltip: "sagui".to_owned(),
            menu_mode: TrayMenuMode::Rendered,
            icon_rgba: None,
            menu_items: Vec::new(),
            on_click: None,
            on_double_click: None,
            on_menu_opening: None,
        }
    }
}

impl TrayIconConfig {
    pub fn new(tooltip: impl Into<String>) -> Self {
        Self {
            tooltip: tooltip.into(),
            ..Self::default()
        }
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

/// Thread-safe handle for posting closures from background threads / async tasks onto the UI thread.
#[derive(Clone)]
pub struct UiDispatcher {
    sender: std::sync::Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>,
}

impl UiDispatcher {
    pub fn new(sender: impl Fn(Box<dyn FnOnce() + Send>) + Send + Sync + 'static) -> Self {
        Self {
            sender: std::sync::Arc::new(sender),
        }
    }

    /// Posts `f` to run on the UI thread (and wakes the event loop).
    pub fn post(&self, f: impl FnOnce() + Send + 'static) {
        (self.sender)(Box::new(f));
    }

    /// Spawns a repeating background timer that invokes `f` on the UI thread every `interval`.
    /// Return `false` from `f` to stop the timer.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn spawn_timer(
        &self,
        interval: web_time::Duration,
        mut f: impl FnMut() -> bool + Send + 'static,
    ) {
        let disp = self.clone();
        std::thread::spawn(move || {
            let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
            let f_cell = std::sync::Arc::new(std::sync::Mutex::new(Some(Box::new(move || f())
                as Box<dyn FnMut() -> bool + Send>)));
            while alive.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(interval);
                let alive_c = alive.clone();
                let f_c = f_cell.clone();
                disp.post(move || {
                    if let Ok(mut guard) = f_c.lock() {
                        if let Some(cb) = guard.as_mut() {
                            if !cb() {
                                alive_c.store(false, std::sync::atomic::Ordering::Relaxed);
                                *guard = None;
                            }
                        }
                    }
                });
            }
        });
    }
}

/// Configuration for launching a `sagui` application window.
pub struct AppConfig {
    pub title: String,
    pub size: Size,
    pub decorations: bool,
    pub resizable: bool,
    pub background: Option<Color>,
    pub theme: Option<RwSignal<Theme>>,
    pub maximized_signal: Option<RwSignal<bool>>,
    pub tray: Option<TrayIconConfig>,
    /// Optional default OS font family name (e.g. `"Inter"`, `"Consolas"`).
    pub font_family: Option<String>,
    /// Optional custom TTF/OTF font bytes (works on desktop `sw`/`wgpu` and WebAssembly).
    pub font_bytes: Option<std::sync::Arc<[u8]>>,
    /// Optional window icon (`rgba`, `width`, `height`).
    pub icon_rgba: Option<(Vec<u8>, u32, u32)>,
    /// Optional OS backdrop material (Windows 11 Mica / Acrylic / Tabbed).
    pub backdrop: crate::style::WindowBackdrop,
    /// Optional callback invoked when the user drops an OS file onto the window.
    pub on_file_drop: Option<Box<dyn FnMut(std::path::PathBuf)>>,
    /// Optional callback invoked once the event loop's thread-safe `UiDispatcher` is ready.
    pub on_dispatcher_ready: Option<Box<dyn FnOnce(UiDispatcher)>>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            title: "sagui".to_owned(),
            size: Size::new(520.0, 360.0),
            decorations: true,
            resizable: true,
            background: None,
            theme: None,
            maximized_signal: None,
            tray: None,
            font_family: None,
            font_bytes: None,
            icon_rgba: None,
            backdrop: crate::style::WindowBackdrop::None,
            on_file_drop: None,
            on_dispatcher_ready: None,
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
