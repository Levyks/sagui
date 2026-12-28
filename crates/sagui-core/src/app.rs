//! Platform-agnostic application builder.

use crate::color::Color;
use crate::geometry::Size;
use crate::platform::{AppConfig, PlatformHost, TrayIconConfig, UiDispatcher};
use crate::reactive::{self, Bind, IntoReactive, ReactiveProp, RwSignal};
use crate::style::{IntoThemeSource, ThemeMode, WindowBackdrop};
use crate::tree::View;

/// The type of `in_its_language` below.
type InItsLanguage = fn(&mut AppConfig, Option<&ReactiveProp<String>>);

/// Gives a title that can change to the window's tree. Stored where the title is
/// seen to change, so that other programs have no code for it.
type SetTitle = fn(&mut crate::tree::UiTree, ReactiveProp<String>);

/// Platform-agnostic builder for configuring and running a `sagui` application.
#[derive(Default)]
pub struct App {
    config: AppConfig,
    /// A title of the main window that can change.
    title: Option<ReactiveProp<String>>,
    /// Not in one `Option` with the title: the unused half of its `None` may be
    /// written as a constant, which would link the code into every program.
    set_title: Option<SetTitle>,
    /// Reads such texts again in the language of the application. Set by what
    /// is given one, so that other programs have no code for it.
    in_its_language: Option<InItsLanguage>,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("title", &self.config.title)
            .field("size", &self.config.size)
            .finish_non_exhaustive()
    }
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    /// The title of the main window. A signal or closure, such as one that
    /// reads the language, renames the window when it changes.
    ///
    /// ```
    /// use sagui_core::app::App;
    /// use sagui_core::reactive::signal;
    /// let unread = signal(3);
    /// let app = App::new().title(move || format!("Inbox ({})", unread.get()));
    /// assert_eq!(app.config().title, "Inbox (3)");
    /// ```
    pub fn title(mut self, title: impl IntoReactive<String>) -> Self {
        let (title, changing) = match title.into_reactive() {
            ReactiveProp::Static(title) => (title, None),
            changing => (reactive::untracked(|| changing.eval()), Some(changing)),
        };
        self.config.title = title;
        self.config.title_signal = None;
        if changing.is_some() {
            self.in_its_language = Some(in_its_language);
            self.set_title = Some(crate::tree::UiTree::set_window_title);
        }
        self.title = changing;
        self
    }

    /// Binds the native window title to a reactive string signal.
    pub fn title_signal(mut self, title: RwSignal<String>) -> Self {
        self.config.title = title.get_untracked();
        self.config.title_signal = Some(title.read_only());
        self.title = None;
        self
    }

    pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> Self {
        let (width, height) = (width.into(), height.into());
        self.config.size = Size::new(width, height);
        self
    }

    /// Shows or hides the OS-native title bar & window frame (defaults to `true`).
    ///
    /// Set to `false` to build your own custom title bar with `window_drag_area` and `Cx` window actions;
    /// native edge resizing and Windows 11 rounded corners/shadows remain active automatically.
    pub fn decorations(mut self, decorations: bool) -> Self {
        self.config.decorations = decorations;
        self
    }

    /// Enables or disables window resizing (defaults to `true`).
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.config.resizable = resizable;
        self
    }

    /// Binds a reactive signal that stays in sync with the window's maximized state
    /// (useful for flipping a custom Maximize/Restore button icon).
    pub fn maximized_signal(mut self, signal: impl Bind<bool>) -> Self {
        self.config.maximized_signal = Some(signal.bind());
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.config.background = Some(color);
        self
    }

    /// Sets the theme of every window. Defaults to `Theme::sagui()`.
    ///
    /// - A [`Theme`](crate::style::Theme) follows the system's light/dark
    ///   setting, also while running: `App::theme(Theme::windows())`.
    /// - A theme whose mode was chosen keeps it:
    ///   `App::theme(Theme::sagui().dark())` is dark on a light system.
    /// - A pair follows the system and uses each theme exactly as configured:
    ///   `App::theme((light, dark))`. The title bar follows the system here, so
    ///   the second theme should be a dark one.
    /// - A signal, memo or closure owns the theme: the system does not change
    ///   it, unless [`theme_mode`](Self::theme_mode) is given too.
    ///
    /// The native title bar follows the `dark` flag of the theme in use.
    pub fn theme(mut self, theme: impl IntoThemeSource) -> Self {
        self.config.theme = theme.into_theme_source();
        self
    }

    /// Light, dark or the system's, as a value or a signal that the app can
    /// change while it runs.
    ///
    /// `Light` and `Dark` override the theme, even one whose mode was chosen,
    /// and pick from a pair. `System` follows the operating system, also while
    /// running, except for a theme whose mode was chosen with `.dark()` or
    /// `.light()`. Not calling this is the same as `System`, but for one case: a
    /// signal, memo or closure given to [`theme`](Self::theme) is then used as
    /// is. Where the system does not say what it looks like, `System` leaves
    /// the theme as it was made.
    ///
    /// ```ignore
    /// let mode = signal(ThemeMode::System);
    /// App::new().theme_mode(mode)
    /// ```
    pub fn theme_mode(mut self, mode: impl IntoReactive<ThemeMode>) -> Self {
        self.config.theme_mode = Some(mode.into_reactive());
        self
    }

    /// Whether transitions are skipped, so that every value jumps to where it
    /// is going. Without this the system setting decides, where it can be read
    /// (Windows, macOS and the web).
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.config.reduced_motion = Some(reduced);
        self
    }

    /// Selects the locale for built-in controls when the application starts.
    pub fn localization(mut self, localization: crate::localization::Localization) -> Self {
        self.config.localization = Some(localization);
        self.config.localization_signal = None;
        self
    }

    /// Binds all application windows to a locale that can change while they are open.
    pub fn localization_signal(
        mut self,
        localization: RwSignal<crate::localization::Localization>,
    ) -> Self {
        self.config.localization_signal = Some(localization.read_only());
        self.config.localization = None;
        self
    }

    /// Attaches a system tray icon (requires the `tray` feature on desktop hosts).
    pub fn tray_icon(mut self, tray: TrayIconConfig) -> Self {
        if tray.tooltip_source.is_some() {
            self.in_its_language = Some(in_its_language);
        }
        self.config.tray = Some(tray);
        self
    }

    /// The same as [`ui_font`](Self::ui_font).
    pub fn font_family(self, family: impl Into<String>) -> Self {
        self.ui_font(family)
    }

    /// The family of the interface, which `FontFamily::System` stands for: one
    /// bundled with `App::font`, or one installed on the system. Software and
    /// wgpu cannot find an installed font by name and keep their own.
    ///
    /// The choice is the same for the whole process.
    ///
    /// ```
    /// # use sagui_core::app::App;
    /// let app = App::new().ui_font("Segoe UI Variable Text").mono_font("Cascadia Mono");
    /// ```
    pub fn ui_font(mut self, family: impl Into<String>) -> Self {
        let family = family.into();
        crate::fonts::set_ui_family(&family);
        self.config.font_family = Some(family);
        self
    }

    /// The family of monospace text, which `FontFamily::Monospace` stands for:
    /// code, `.monospace()` labels and the like. It is found as
    /// [`ui_font`](Self::ui_font) is, and is the same for the whole process.
    ///
    /// ```
    /// # use sagui_core::app::App;
    /// let app = App::new().mono_font("Cascadia Mono");
    /// ```
    pub fn mono_font(self, family: impl Into<String>) -> Self {
        crate::fonts::set_mono_family(&family.into());
        self
    }

    /// The name the system knows the application by, which is never shown and must stay
    /// the same from version to version: a domain of yours turned round and a name, as
    /// in `"dev.example.notes"`. Notifications, the place a window is remembered in and
    /// a second start of the application go by it. On Linux it is also the name of the
    /// `.desktop` file, and on Windows it groups windows in the taskbar.
    ///
    /// On Android and in the browser the package and the address play this part, and
    /// this is ignored.
    ///
    /// # Panics
    ///
    /// If it is not made of at least two parts with a dot between them, each of ASCII
    /// letters, digits, `-` and `_`, or is longer than 128 characters.
    pub fn app_id(mut self, id: impl Into<String>) -> Self {
        let id = id.into();
        assert!(
            is_app_id(&id),
            "App::app_id: {id:?} is not like \"dev.example.notes\""
        );
        self.config.identity.get_or_insert_default().app_id = Some(id);
        self
    }

    /// In the browser, appends the canvas to the element with this id instead of
    /// `sagui-root`. The page body takes it if there is no such element. Ignored
    /// elsewhere.
    pub fn mount_id(mut self, id: impl Into<String>) -> Self {
        self.config.mount_id = Some(id.into());
        self
    }

    /// Loads custom TTF/OTF font bytes as the default font (works on desktop `sw`/`wgpu` and WASM).
    pub fn font_bytes(mut self, bytes: impl Into<std::sync::Arc<[u8]>>) -> Self {
        self.config.font_bytes = Some(bytes.into());
        self
    }

    /// Sets the icon of the windows from straight-alpha RGBA8 pixels, on Windows and X11.
    /// Without it, windows on Windows show the icon of the program file.
    pub fn icon_rgba(mut self, rgba: Vec<u8>, width: u32, height: u32) -> Self {
        self.config.icon_rgba = Some((rgba, width, height));
        self
    }

    /// Requests a Windows 11 DWM system backdrop material (Mica / Acrylic / Tabbed).
    pub fn backdrop(mut self, backdrop: WindowBackdrop) -> Self {
        self.config.backdrop = backdrop;
        self
    }

    /// Registers a callback invoked when the user drops a file from the OS onto the window.
    /// On a desktop only: in a browser use `drop_zone`, since files have no path there.
    pub fn on_file_drop(mut self, f: impl FnMut(std::path::PathBuf) + 'static) -> Self {
        self.config.on_file_drop = Some(Box::new(f));
        self
    }

    /// Calls `f` with the name of the render backend in use (`"d2d"`, `"gdi"`,
    /// `"sw"`, `"wgpu"` or `"canvas"`), at start and on each change.
    ///
    /// The second argument says why the backend is not the first of the
    /// fallback order: a backend could not start, or stopped working while the
    /// app ran. It also reports once that every backend failed, and later that
    /// drawing works again.
    ///
    /// The host also writes this to stderr, which nobody sees in a program built
    /// with `windows_subsystem = "windows"`, so use this to log it.
    pub fn on_backend(mut self, f: impl FnMut(&'static str, Option<&str>) + 'static) -> Self {
        self.config.on_backend = Some(Box::new(f));
        self
    }

    /// Runs on the tree of the window before its views are built. For what only some
    /// applications want linked, such as `touch_screen` of the `sagui` crate.
    #[doc(hidden)]
    pub fn prepare_tree(mut self, prepare: fn(&mut crate::tree::UiTree)) -> Self {
        self.config.prepare_tree = Some(prepare);
        self
    }

    /// Provides the thread-safe `UiDispatcher` once the platform event loop is initialized,
    /// allowing background threads and timers to post updates onto the UI thread.
    pub fn on_dispatcher_ready(mut self, f: impl FnOnce(UiDispatcher) + 'static) -> Self {
        self.config.on_dispatcher_ready = Some(Box::new(f));
        self
    }

    /// Runs the futures of [`load`](crate::task) and `task` on another executor,
    /// such as tokio's, instead of polling them on the UI thread. The answers
    /// still arrive on the UI thread. It applies to the thread that calls it, which
    /// is the one that runs the application.
    ///
    /// ```ignore
    /// let handle = runtime.handle().clone();
    /// App::new().spawner(move |future| {
    ///     handle.spawn(future);
    /// })
    /// ```
    #[cfg(not(target_arch = "wasm32"))]
    pub fn spawner(self, spawn: impl Fn(crate::task::BoxFuture) + 'static) -> Self {
        crate::task::set_spawner(spawn);
        self
    }

    pub fn min_size(mut self, width: f64, height: f64) -> Self {
        self.config.min_size = Some(Size::new(width.max(1.0), height.max(1.0)));
        self
    }

    pub fn max_size(mut self, width: f64, height: f64) -> Self {
        self.config.max_size = Some(Size::new(width.max(1.0), height.max(1.0)));
        self
    }

    pub fn startup_location(mut self, loc: crate::platform::WindowStartupLocation) -> Self {
        self.config.startup_location = loc;
        self
    }

    pub fn fullscreen(mut self, fullscreen: bool) -> Self {
        self.config.fullscreen = fullscreen;
        self
    }

    pub fn always_on_top(mut self, on_top: bool) -> Self {
        self.config.always_on_top = on_top;
        self
    }

    /// Close veto callback (equivalent to MewUI's `ClosingDeferral`): return `false` to prevent closing.
    pub fn on_closing(mut self, f: impl FnMut() -> bool + 'static) -> Self {
        self.config.on_closing = Some(Box::new(f));
        self
    }

    /// Opt into the bundled desktop benchmark protocol. Normal apps ignore BENCH_*.
    pub fn benchmark_mode(mut self) -> Self {
        self.config.benchmark = true;
        self
    }

    /// Explicitly attach the parent console and request a clean shutdown on Ctrl+C on Windows.
    pub fn console_shutdown(mut self) -> Self {
        self.config.console_shutdown = true;
        self
    }

    /// For what a host adds to `App` only where it is asked for.
    #[doc(hidden)]
    pub fn configure_host(mut self, configure: impl FnOnce(&mut AppConfig)) -> Self {
        configure(&mut self.config);
        self
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// Runs the application using an explicit `PlatformHost` implementation.
    pub fn run_with<H, V>(self, host: H, build_root: impl FnOnce() -> V + 'static)
    where
        H: PlatformHost,
        V: View + 'static,
    {
        let title = self.title.zip(self.set_title);
        let mut config = self.config;
        if let Some(read) = self.in_its_language {
            read(&mut config, title.as_ref().map(|(title, _)| title));
        }
        host.run(
            config,
            Some(Box::new(move |tree| {
                if let Some((title, set)) = title {
                    set(tree, title);
                }
                tree.mount(|tree| build_root().build(tree))
            })),
        );
    }

    /// Runs the application without a main window (e.g. a system-tray-only utility).
    pub fn run_windowless_with<H: PlatformHost>(self, host: H) {
        let mut config = self.config;
        if let Some(read) = self.in_its_language {
            read(&mut config, self.title.as_ref());
        }
        host.run(config, None);
    }
}

/// It becomes a file name, a D-Bus name and part of a registry key, so nothing else is
/// let in.
#[doc(hidden)]
pub fn is_app_id(id: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    id.len() <= 128 && id.contains('.') && id.split('.').all(part)
}

#[test]
fn an_app_id_is_a_name_that_is_safe_everywhere() {
    for good in ["dev.example.notes", "io.github.some-one.My_App2", "a.b"] {
        assert!(is_app_id(good), "{good}");
    }
    let long = format!("a.{}", "b".repeat(127));
    for bad in [
        "",
        "notes",
        ".notes",
        "dev.",
        "dev..notes",
        "dev.example/notes",
        "dev.ex\\notes",
        "dev.example notes",
        "dev.exämple",
        "../dev.notes",
        long.as_str(),
    ] {
        assert!(!is_app_id(bad), "{bad}");
    }
}

/// The texts of the window and the tray icon were read when they were given, maybe
/// before the language was. The first window shows them in the right one.
fn in_its_language(config: &mut AppConfig, title: Option<&ReactiveProp<String>>) {
    let tooltip = config
        .tray
        .as_ref()
        .and_then(|tray| tray.tooltip_source.clone());
    if title.is_none() && tooltip.is_none() {
        return;
    }
    let locale = match config.localization_signal {
        Some(signal) => Some(signal.get_untracked()),
        None => config.localization.clone(),
    };
    let locale = locale.or_else(crate::localization::Localization::bundled);
    crate::host::with_locale(locale, || {
        reactive::untracked(|| {
            if let Some(title) = title {
                config.title = title.eval();
            }
            if let (Some(tray), Some(tooltip)) = (&mut config.tray, tooltip) {
                tray.tooltip = tooltip.eval();
            }
        });
    });
}
