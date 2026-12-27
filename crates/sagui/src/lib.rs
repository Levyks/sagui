//! Sagui is a retained GUI library for desktop and WebAssembly. You compose views
//! with Rust functions, share state through copyable signals and test the same
//! controls without opening a window.
//!
//! **AI agents:** do not guess the API. Read `docs/ai-agents.md` in this package first
//! (`../docs/ai-agents.md` from this file, or [online][agents]): what to read for each
//! task, and common mistakes. Check every change of an interface in the running
//! application with `sagui-inspect`, by its MCP server or its commands.
//!
//! [agents]: https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/ai-agents.md
//!
#![cfg_attr(feature = "winit", doc = "```no_run")]
#![cfg_attr(not(feature = "winit"), doc = "```ignore")]
//! use sagui::prelude::*;
//!
//! fn counter() -> impl View {
//!     let count = signal(0);
//!     col![
//!         text(move || format!("Count: {}", count.get())).heading(),
//!         button("Increment").primary().on_click(move || count.update(|n| *n += 1)),
//!     ]
//!     .gap(12)
//!     .padding(20)
//! }
//!
//! fn main() {
//!     App::new().title("Counter").size(360, 160).run(counter);
//! }
//! ```
//!
//! Applications import [`prelude`]. Custom controls import [`widget_prelude`].
//!
#![cfg_attr(
    all(docsrs, feature = "derive", not(doctest)),
    doc = "The [guides](guide) start with [a tutorial](guide/getting_started/index.html)."
)]
#![cfg_attr(
    not(all(docsrs, feature = "derive", not(doctest))),
    doc = concat!(
        "The [guides](https://github.com/Levyks/sagui/tree/v",
        env!("CARGO_PKG_VERSION"),
        "/crates/sagui/docs) start with `getting-started.md`. They are also in this package, in `docs`."
    )
)]
//!
//! # Features
//!
//! The default feature `native` draws with Direct2D (then GDI) on Windows, Canvas 2D
//! in the browser and software elsewhere. Enable `headless` for semantic queries,
//! `pixels` for software snapshots and `derive` for optional typed model helpers.

/// The guides: the Markdown files of the `docs` folder of this package.
// Only for the published documentation. The files have many fragments of code,
// so they must not become doctests.
#[cfg(all(docsrs, feature = "derive", not(doctest)))]
pub mod guide {
    sagui_derive::__guides!("docs");
}

pub use sagui_core as core;
pub use sagui_widgets as widgets;

/// Lucide icon constants for [`icon()`](prelude::icon()). See `crates/sagui/docs/icons.md`.
#[cfg(feature = "icons")]
pub use sagui_icons as icons;

/// An [`Icon`](core::render::Icon) from an SVG file of the application, read while
/// compiling: `sagui::icon_svg!("icons/logo.svg")`.
#[cfg(feature = "derive")]
pub use sagui_derive::icon_svg;

#[cfg(all(feature = "winit", not(target_os = "android")))]
pub use sagui_winit as winit;

#[cfg(feature = "wgpu")]
pub use sagui_wgpu as wgpu;

#[cfg(feature = "sw")]
pub use sagui_sw as sw;

#[cfg(feature = "gdi")]
pub use sagui_gdi as gdi;

#[cfg(feature = "d2d")]
pub use sagui_d2d as d2d;

#[cfg(feature = "headless")]
pub use sagui_headless as headless;

mod allocator;
pub use allocator::Allocator;

pub use sagui_core::app::App;

/// Whether this is the first copy of the application that runs for this user's
/// session, for the start of `main`, before anything slow or that must happen once:
///
/// ```no_run
/// // In `main`:
/// if !sagui::is_first_instance("dev.example.notes") {
///     return;
/// }
/// // Then open the database, build the App and run it.
/// ```
///
/// On `false` the running copy has this process's arguments and folder, so there
/// is nothing left to do. `app_id` is the one given to [`App::app_id`]; another one
/// makes the application panic when it starts. Second starts that arrive before
/// [`App`] runs wait for it, then go to
/// `App::single_instance`; without it, the window still comes to the front.
///
/// Always `true` in a browser and on Android. See the desktop guide.
///
/// # Panics
///
/// If `app_id` is not a name such as `dev.example.notes`.
pub fn is_first_instance(app_id: &str) -> bool {
    #[cfg(all(
        feature = "winit",
        not(any(target_arch = "wasm32", target_os = "android"))
    ))]
    return sagui_winit::is_first_instance(app_id);
    #[cfg(not(all(
        feature = "winit",
        not(any(target_arch = "wasm32", target_os = "android"))
    )))]
    {
        let _ = app_id;
        true
    }
}

/// How many seconds the user's clock is ahead of UTC at a moment, which is given in
/// seconds since the start of 1970 (UTC). Daylight saving time of that moment is in it.
/// Works on any thread and without a window.
///
/// ```
/// // 2026-12-27 15:30:00 UTC, on the clock of the user.
/// let at = 1_798_385_400;
/// let local = at + i64::from(sagui::utc_offset(at));
/// let (hour, minute) = (local.rem_euclid(86_400) / 3600, local.rem_euclid(3600) / 60);
/// println!("{hour:02}:{minute:02}");
/// ```
///
/// Zero where the system does not say, and in a build without a host, such as one with
/// the feature `headless` alone. A test fixes it with `TestApp::builder().utc_offset(..)`.
pub fn utc_offset(unix_seconds: i64) -> i32 {
    if let Some(fixed) = sagui_core::host::fixed_utc_offset() {
        return fixed;
    }
    #[cfg(all(feature = "winit", not(target_os = "android")))]
    return sagui_winit::utc_offset(unix_seconds).unwrap_or(0);
    #[cfg(all(feature = "android", target_os = "android"))]
    return sagui_android::utc_offset(unix_seconds).unwrap_or(0);
    #[cfg(not(any(
        all(feature = "winit", not(target_os = "android")),
        all(feature = "android", target_os = "android")
    )))]
    {
        let _ = unix_seconds;
        0
    }
}

/// Language packs, formats and the choice of a language, from
/// [`sagui_core::localization`]. See `docs/localization.md`.
pub mod localization {
    pub use sagui_core::localization::*;

    /// The one of `available` that is closest to the languages the user chose in the
    /// system, by [`closest`]. The first is the default, for a user of none of them.
    /// Call it before the application starts.
    ///
    /// ```
    /// use sagui::localization::{for_user, packs};
    /// let locale = for_user([packs::english()]);
    /// assert_eq!(locale.formats().language_tag, "en-US");
    /// ```
    ///
    /// # Panics
    ///
    /// If `available` is empty.
    pub fn for_user(available: impl IntoIterator<Item = Localization>) -> Localization {
        choose(available.into_iter().collect())
    }

    fn choose(mut available: Vec<Localization>) -> Localization {
        let tags: Vec<_> = available
            .iter()
            .map(|locale| locale.formats().language_tag.as_str())
            .collect();
        let at = closest(&crate::system::languages(), &tags).unwrap_or(0);
        assert!(!available.is_empty(), "for_user needs a language to choose");
        available.swap_remove(at)
    }
}
/// Links, sharing, files, permissions and notifications, from
/// [`sagui_core::system`]. See `docs/system.md`.
pub mod system {
    pub use sagui_core::system::*;

    // Each function says which code it needs before it asks, so that an
    // application carries the code of the services it calls and no other.
    fn link_files() {
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        sagui_winit::link_files();
    }

    fn link_share() {
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        sagui_winit::link_share();
    }

    fn link_notifications() {
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        sagui_winit::link_notifications();
    }

    fn link_folder() {
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        sagui_winit::link_folder();
    }

    fn link_open_path() {
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        sagui_winit::link_open_path();
    }

    fn link_reveal_path() {
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        sagui_winit::link_reveal_path();
    }

    fn link_system() {
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        sagui_winit::link_system();
    }

    /// The languages the user chose in the system, preferred first, as BCP 47 tags such
    /// as `pt-BR`. Empty where the system does not say. It can be called before the
    /// application starts; see [`for_user`](crate::localization::for_user) to choose
    /// one of your own.
    pub fn languages() -> Vec<String> {
        if let Some(set) = sagui_core::system::host_languages() {
            return set;
        }
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        return sagui_winit::languages();
        #[cfg(all(feature = "android", target_os = "android"))]
        return sagui_android::languages();
        #[cfg(not(any(
            all(feature = "winit", not(target_os = "android")),
            all(feature = "android", target_os = "android")
        )))]
        Vec::new()
    }

    /// [`sagui_core::system::open_url`].
    pub fn open_url(url: &str) -> Result<(), SystemError> {
        link_system();
        sagui_core::system::open_url(url)
    }

    /// [`sagui_core::system::on_notification`].
    pub fn on_notification(tapped: impl FnMut(u32) + 'static) -> Result<(), SystemError> {
        link_notifications();
        sagui_core::system::on_notification(tapped)
    }

    /// [`sagui_core::system::share`].
    pub fn share(share: Share) -> Result<(), SystemError> {
        link_share();
        sagui_core::system::share(share)
    }

    /// [`sagui_core::system::permission`].
    pub fn permission(permission: Permission) -> PermissionState {
        link_notifications();
        sagui_core::system::permission(permission)
    }

    /// [`sagui_core::system::request_permission`].
    pub fn request_permission(
        permission: Permission,
        done: impl FnOnce(PermissionState) + 'static,
    ) -> Result<(), SystemError> {
        link_notifications();
        sagui_core::system::request_permission(permission, done)
    }

    /// [`sagui_core::system::notify`].
    pub fn notify(notification: Notification) -> Result<(), SystemError> {
        link_notifications();
        sagui_core::system::notify(notification)
    }

    /// [`sagui_core::system::cancel_notification`].
    pub fn cancel_notification(id: u32) -> Result<(), SystemError> {
        link_notifications();
        sagui_core::system::cancel_notification(id)
    }

    /// [`sagui_core::system::pick_files`].
    pub fn pick_files(
        picker: FilePicker,
        done: impl FnOnce(Vec<PickedFile>) + 'static,
    ) -> Result<(), SystemError> {
        link_files();
        sagui_core::system::pick_files(picker, done)
    }

    /// [`sagui_core::system::pick_folder`].
    pub fn pick_folder(
        done: impl FnOnce(Option<std::path::PathBuf>) + 'static,
    ) -> Result<(), SystemError> {
        link_folder();
        sagui_core::system::pick_folder(done)
    }

    /// [`sagui_core::system::open_path`].
    pub fn open_path(path: impl AsRef<std::path::Path>) -> Result<(), SystemError> {
        link_open_path();
        sagui_core::system::open_path(path)
    }

    /// [`sagui_core::system::reveal_path`].
    pub fn reveal_path(path: impl AsRef<std::path::Path>) -> Result<(), SystemError> {
        link_reveal_path();
        sagui_core::system::reveal_path(path)
    }

    /// [`sagui_core::system::save_file`].
    pub fn save_file(
        name: &str,
        mime: &str,
        bytes: impl Into<Vec<u8>>,
        done: impl FnOnce(Result<(), SystemError>) + 'static,
    ) -> Result<(), SystemError> {
        link_files();
        sagui_core::system::save_file(name, mime, bytes, done)
    }
}
pub use sagui_widgets::search;
#[doc(hidden)]
pub use sagui_widgets::use_text_tools;

/// Fonts that an application brings with it.
pub trait AppFontExt {
    /// Makes the TTF or OTF file in `bytes` a face of the family `name`, which
    /// `FontFamily::Named(name)`, [`App::ui_font`] and [`App::mono_font`] then
    /// find in every renderer. Call it once for each file: regular, bold and
    /// italic files given one name make one family. `name` need not be the name
    /// inside the file.
    ///
    /// The font is kept until the process ends. The rendering guide says what
    /// each renderer does with weights and variable fonts.
    ///
    /// ```no_run
    /// use sagui::prelude::*;
    ///
    /// # fn main() {
    /// # let (regular, bold) = (Vec::new(), Vec::new());
    /// // Usually `include_bytes!("../fonts/Inter-Regular.ttf").to_vec()`.
    /// let app = App::new()
    ///     .font("Inter", regular)
    ///     .font("Inter", bold)
    ///     .ui_font("Inter");
    /// # }
    /// ```
    fn font(self, name: impl Into<String>, bytes: impl Into<std::sync::Arc<[u8]>>) -> Self;
}

impl AppFontExt for App {
    fn font(self, name: impl Into<String>, bytes: impl Into<std::sync::Arc<[u8]>>) -> Self {
        let (name, bytes) = (name.into(), bytes.into());
        // The host knows which renderers this build has.
        #[cfg(all(feature = "winit", not(target_os = "android")))]
        sagui_winit::register_font(&name, bytes.clone());
        #[cfg(all(feature = "android", target_os = "android"))]
        sagui_android::register_font(&name, &bytes);
        // Renderers used without a host, as for headless pictures.
        #[cfg(all(
            feature = "sw",
            not(all(feature = "winit", not(target_os = "android")))
        ))]
        sagui_sw::bundle_font(&name, bytes.clone());
        #[cfg(all(
            feature = "wgpu",
            not(all(feature = "winit", not(target_os = "android")))
        ))]
        sagui_wgpu::bundle_font(&name, bytes.clone());
        let _ = (name, bytes);
        self
    }
}

/// Convenience extension on `App` to run with the default enabled `PlatformHost`.
#[cfg(all(feature = "winit", not(target_os = "android")))]
pub trait AppRunExt {
    fn run<V: sagui_core::tree::View + 'static>(self, build_root: impl FnOnce() -> V + 'static);
    fn run_with_backend<V: sagui_core::tree::View + 'static>(
        self,
        backend: sagui_winit::RenderBackend,
        build_root: impl FnOnce() -> V + 'static,
    );
    fn run_windowless(self);
    /// Opens the main window where and as large as it was closed, maximized if it
    /// was. Needs [`App::app_id`]; see the desktop guide. Nothing in the browser.
    fn remember_window(self) -> Self;
    /// Lets one copy of the application run for a user's session: a second start
    /// hands its arguments and folder to `on_second_start` of the running one,
    /// whose window comes to the front, and ends with code 0.
    ///
    /// It acts when the application runs, after what `main` did before; see
    /// [`is_first_instance`] to ask sooner. Needs
    /// [`App::app_id`]; see the desktop guide. Nothing in the browser.
    fn single_instance(
        self,
        on_second_start: impl FnMut(sagui_core::platform::SecondStart) + 'static,
    ) -> Self;
    /// Adds what a finger needs on a touch screen: handles and a bar with Cut, Copy and
    /// Paste for text, and context menus by holding. In the browser and on Android every
    /// application has it. On the desktop it is asked for, since most screens there have
    /// no touch and the code would only make the program larger. Taps, scrolling and
    /// dragging with a finger work without it.
    fn touch_screen(self) -> Self;
}

#[cfg(all(feature = "winit", not(target_os = "android")))]
impl AppRunExt for App {
    fn run<V: sagui_core::tree::View + 'static>(self, build_root: impl FnOnce() -> V + 'static) {
        #[cfg(target_arch = "wasm32")]
        let this = self.touch_screen();
        #[cfg(not(target_arch = "wasm32"))]
        let this = self;
        this.run_with(sagui_winit::WinitPlatformHost::new(), build_root);
    }

    fn touch_screen(self) -> Self {
        sagui_widgets::use_text_tools();
        self.prepare_tree(sagui_core::tree::UiTree::use_touch_screen)
    }

    fn run_with_backend<V: sagui_core::tree::View + 'static>(
        self,
        backend: sagui_winit::RenderBackend,
        build_root: impl FnOnce() -> V + 'static,
    ) {
        #[cfg(target_arch = "wasm32")]
        let this = self.touch_screen();
        #[cfg(not(target_arch = "wasm32"))]
        let this = self;
        this.run_with(
            sagui_winit::WinitPlatformHost::with_backend(backend),
            build_root,
        );
    }

    fn run_windowless(self) {
        self.run_windowless_with(sagui_winit::WinitPlatformHost::new());
    }

    fn remember_window(self) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        return sagui_winit::remember_window(self);
        #[cfg(target_arch = "wasm32")]
        self
    }

    fn single_instance(
        self,
        on_second_start: impl FnMut(sagui_core::platform::SecondStart) + 'static,
    ) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        return sagui_winit::single_instance(self, on_second_start);
        #[cfg(target_arch = "wasm32")]
        {
            let _ = on_second_start;
            self
        }
    }
}

/// Links a [`Router`](prelude::Router) with what is around the application.
pub trait AppRoutesExt {
    /// Makes the pages of `router` reachable from outside: the browser's address,
    /// Back, Forward and reload follow it, a link opens it on Android, and on the
    /// desktop it takes a path from the arguments of a start, also of a second one
    /// with `App::single_instance`. `unknown` gives the route of an address or a
    /// link that no route has; on the desktop such an argument is left alone. See
    /// `docs/navigation.md`.
    ///
    /// ```
    /// use sagui::prelude::*;
    ///
    /// #[derive(Clone, PartialEq)]
    /// enum Route {
    ///     Home,
    ///     Missing(String),
    /// }
    ///
    /// impl RoutePath for Route {
    ///     fn to_path(&self) -> String {
    ///         match self {
    ///             Route::Home => "/".into(),
    ///             Route::Missing(path) => path.clone(),
    ///         }
    ///     }
    ///     fn from_path(path: &str) -> Option<Self> {
    ///         (path == "/").then_some(Route::Home)
    ///     }
    /// }
    ///
    /// let router = router(Route::Home);
    /// let app = App::new().routes(router, |path| Route::Missing(path.to_owned()));
    /// ```
    fn routes<R: sagui_widgets::RoutePath + Clone + PartialEq + 'static>(
        self,
        router: sagui_widgets::Router<R>,
        unknown: impl Fn(&str) -> R + 'static,
    ) -> Self;
}

impl AppRoutesExt for App {
    fn routes<R: sagui_widgets::RoutePath + Clone + PartialEq + 'static>(
        self,
        router: sagui_widgets::Router<R>,
        unknown: impl Fn(&str) -> R + 'static,
    ) -> Self {
        sagui_widgets::link_routes(router, unknown);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if let Some(routes) = sagui_core::host::routes() {
            let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
            routes.arguments(&args, true);
        }
        #[cfg(all(feature = "winit", target_arch = "wasm32"))]
        sagui_winit::link_routes();
        self
    }
}

/// Names the function that starts the application on Android, for a library that
/// also builds for the desktop. Does nothing on other systems.
///
/// ```
/// use sagui::prelude::*;
///
/// sagui::android_main!(run);
///
/// pub fn run() {
///     # let run = |app: App| drop(app);
///     # if false {
///     run(App::new().title("Hello"));
///     # }
/// }
/// ```
#[macro_export]
macro_rules! android_main {
    ($start:path) => {
        #[cfg(target_os = "android")]
        #[unsafe(no_mangle)]
        extern "C" fn sagui_android_main() {
            $crate::__android_start(|| {
                $start();
            });
        }
    };
}

/// What [`android_main!`] calls.
#[cfg(target_os = "android")]
#[doc(hidden)]
pub fn __android_start(run: fn()) {
    #[cfg(feature = "android")]
    sagui_android::start(run);
    #[cfg(not(feature = "android"))]
    run();
}

/// `App::run` on Android, where it hands the application to the view and returns.
#[cfg(all(feature = "android", target_os = "android"))]
pub trait AppRunExt {
    fn run<V: sagui_core::tree::View + 'static>(self, build_root: impl FnOnce() -> V + 'static);
    /// Every application has a touch screen here, so there is nothing to add.
    fn touch_screen(self) -> Self;
    /// Nothing here: a phone has one window, which it places itself.
    fn remember_window(self) -> Self;
    /// Nothing here: the system runs one copy of an application.
    fn single_instance(
        self,
        on_second_start: impl FnMut(sagui_core::platform::SecondStart) + 'static,
    ) -> Self;
}

#[cfg(all(feature = "android", target_os = "android"))]
impl AppRunExt for App {
    fn run<V: sagui_core::tree::View + 'static>(self, build_root: impl FnOnce() -> V + 'static) {
        sagui_widgets::use_text_tools();
        self.run_with(sagui_android::AndroidHost, build_root);
    }

    fn touch_screen(self) -> Self {
        self
    }

    fn remember_window(self) -> Self {
        self
    }

    fn single_instance(self, _: impl FnMut(sagui_core::platform::SecondStart) + 'static) -> Self {
        self
    }
}

/// Files on the clipboard, for [`Cx`](sagui_core::tree::Cx). It is apart from the
/// rest of `Cx` so that only an application that calls it carries the code.
pub trait ClipboardFiles {
    /// Puts files on the clipboard, to be pasted in a file manager, a mail or a
    /// chat. `false` if that could not be done, as in a browser, and for an empty
    /// list.
    fn clipboard_set_files(&mut self, paths: &[std::path::PathBuf]) -> bool;
}

impl ClipboardFiles for sagui_core::tree::Cx<'_> {
    fn clipboard_set_files(&mut self, paths: &[std::path::PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        let Some(clipboard) = self.clipboard_any() else {
            return false;
        };
        #[cfg(feature = "headless")]
        if let Some(done) = sagui_headless::set_files_on(clipboard, paths) {
            return done;
        }
        #[cfg(all(
            feature = "winit",
            not(any(target_arch = "wasm32", target_os = "android"))
        ))]
        if let Some(done) = sagui_winit::set_files_on(clipboard, paths) {
            return done;
        }
        let _ = clipboard;
        false
    }
}

/// Imports for implementing custom widgets and renderers.
pub mod widget_prelude {
    pub use crate::ClipboardFiles;
    pub use crate::prelude::*;
    pub use sagui_core::{
        event::{Event, Propagation},
        geometry::{BoxConstraints, RoundedRect},
        render::{PaintCx, RenderCommand, RenderList, Renderer, TextMeasurer},
        tree::{NodeFlags, TextInputKind, TextInputState, TreeLayoutCx, UiTree, ViewTuple, Widget},
    };
}

pub mod prelude {
    pub use crate::AppFontExt as _;
    pub use crate::AppRoutesExt as _;
    pub use crate::ClipboardFiles;
    pub use crate::form;
    pub use crate::{column as col, dock, grid, row, stack};
    pub use sagui_core::animation::{
        AnimatedValue, DiscreteKeyframeTrack, Easing, FrameClock, Keyframe, KeyframeTrack, Lerp,
        RevealFrame, RowReveal, Transition,
    };
    pub use sagui_core::app::App;
    pub use sagui_core::channel::{Batch, SendError, UiSender};
    pub use sagui_core::color::{
        Brush, Color, GradientStop, LinearGradient, RadialGradient, StrokeLineCap, StrokeLineJoin,
        StrokeStyle,
    };
    pub use sagui_core::command::{
        CommandId, CommandRouter, InputMap, InputMapMatch, KeyChord, KeySequence, StandardCommands,
    };
    pub use sagui_core::command::{UiAction, action};
    pub use sagui_core::diagnostics::FramePerformanceStats;
    pub use sagui_core::event::{
        DataObject, DragDropEffects, ImeEvent, Key, Modifiers, MouseButton,
    };
    pub use sagui_core::event::{DragData, DragEvent, DropInfo};
    pub use sagui_core::field;
    pub use sagui_core::geometry::{Affine, Insets, Point, Rect, Size};
    pub use sagui_core::host::{system_dark, ui_dispatcher};
    pub use sagui_core::id::NodeId;
    pub use sagui_core::platform::SecondStart;
    pub use sagui_core::platform::{
        DispatcherPriority, PlatformHost, TrayIconConfig, TrayMenuItem, TrayMenuMode, UiDispatcher,
        WindowStartupLocation,
    };
    pub use sagui_core::reactive::{Bind, Binding, FormModel, Store, store};
    pub use sagui_core::reactive::{
        Effect, IntoReactive, Memo, ReactiveProp, ReactiveScope, ReadSignal, RwSignal, Signal,
        SignalSlice, ValidatedSignal, ValidationError, WriteSignal, batch, memo, on_cleanup,
        signal,
    };
    pub use sagui_core::render::{
        BitmapCache, FillRule, Icon, ImageData, ImageFilter, PathGeometry, PathOp,
        RenderPrimitiveStats, apply_image_filter,
    };
    pub use sagui_core::style::{
        Accent, Alignment, BadgeTokens, BarsTokens, ButtonTokens, CheckTokens, Colors,
        ContainerTokens, Density, Dock, FloatingTokens, FontFamily, FontSpec, FontWeight,
        InputTokens, IntoThemeSource, Metrics, MotionTokens, ProgressTokens, RowTokens,
        ScrollbarTokens, SliderTokens, TableTokens, TabsTokens, TextStyle, Theme, ThemeMode,
        ThemeSource, ToastTokens, ToggleTokens, Typography, WindowBackdrop,
    };
    pub use sagui_core::timer::{Debounced, debounce, interval};
    pub use sagui_core::tree::DragSource;
    pub use sagui_core::tree::{
        Align, Anchor, CloseReason, Dismiss, PopupFocus, PopupHandle, PopupOptions, Side,
    };
    pub use sagui_core::tree::{
        AnyView,
        props::{theme_scope, theme_scope_with},
    };
    pub use sagui_core::tree::{
        CursorType, Cx, NodeRef, ReactiveInvalidation, View, ViewExt, WindowCommand, scoped_view,
    };
    #[cfg(feature = "derive")]
    pub use sagui_derive::{Form, Store};
    pub use sagui_widgets::BadgeTone;
    pub use sagui_widgets::NumberValue;
    pub use sagui_widgets::Reorder;
    pub use sagui_widgets::Row;
    pub use sagui_widgets::SelectedKeys;
    pub use sagui_widgets::tabs::{TabStyle, keyed_tabs};
    pub use sagui_widgets::tooltip_view;
    pub use sagui_widgets::{Action, Load, LoadState, load, task};
    pub use sagui_widgets::{Breadcrumbs, Crumb, breadcrumbs, crumb};
    pub use sagui_widgets::{
        CalendarMode, CanvasExt, CanvasItem, ContentTransitionKind, ControlTemplate, DockExt,
        GlyphKind, GridCellExt, GridLength, ImageFit, ImageOrientation, ItemsPresenterMode,
        MenuItem, MessageButton, MessageButtonRole, NavItem, PaneDisplayMode, PopupPlacement,
        PromptIconKind, Run, ScrollBarVisibility, SimpleDate, Stretch, StretchDirection,
        TabPlacement, TextAlignment, TextTrimming, TextWrapping, ToolTipPlacement, WriteableBitmap,
        access_text, adorner_layer, border, busy_indicator, button, button_group, calendar, canvas,
        card, checkbox, color_picker, context_menu, custom_paint, date_picker, decode_bmp,
        dock_panel, drop_down_button, dyn_view, either, expander, file_dialog_view, for_each,
        for_each_keyed, glyph, group_box, hseparator, hsplitter, hsplitter_lengths, hstack,
        image_view, items_control, label, localized_button, markup_text_block, menu_bar,
        message_box_view, multi_line_text_box, nav_factory_item, nav_item, nav_section,
        navigation_view, numeric_up_down, orient_image, password_box, path_shape, popup,
        progress_bar, progress_ring, prompt_icon, radio_button, repeat_button, scroll_viewer,
        segmented, shadow_decorator, shape_ellipse, shape_line, shape_rect, show, slider,
        split_button, tab_control, tab_factory_item, tab_item, text_block, text_box, toast_host,
        toggle_button, toggle_switch, tool_bar, tool_bar_host, tooltip, transition_content,
        uniform_grid, viewbox, vseparator, vsplitter, vsplitter_lengths, vstack, window_drag_area,
        wrap_panel,
    };
    pub use sagui_widgets::{
        CellEditor, Column, Table, TableSelection, TableState, table, table_state,
    };
    pub use sagui_widgets::{CheckBehavior, CheckSet, CheckState, Tree, TreeLoad, TreeRow, tree};
    pub use sagui_widgets::{Choice, OptionState, Select, select, select_of};
    pub use sagui_widgets::{CodeBox, CodeMark, IntoCode, MarkTone, code_box, syntax};
    pub use sagui_widgets::{Detail, DetailView, Details, detail, detail_view, details};
    pub use sagui_widgets::{Dialog, bottom_sheet, dialog};
    pub use sagui_widgets::{DialogButtons, dialog_buttons};
    pub use sagui_widgets::{DropEdge, drop_edge, paint_drop_mark};
    pub use sagui_widgets::{DropZone, drop_zone};
    pub use sagui_widgets::{EmptyState, empty_state};
    pub use sagui_widgets::{
        Form, FormButton, FormField, FormState, field, reset_button, submit_button,
    };
    pub use sagui_widgets::{FormControl, ValidationReply, form_field};
    pub use sagui_widgets::{IconView, icon};
    pub use sagui_widgets::{InfoBar, MasterDetail, MetricCard, StatusDot};
    pub use sagui_widgets::{IntoItemIcon, ItemIcon};
    pub use sagui_widgets::{IntoSource, Query, Remote, Reply, Sort, remote};
    pub use sagui_widgets::{Leaving, PathParts, RoutePath, Router, link, router};
    pub use sagui_widgets::{List, list};
    pub use sagui_widgets::{Pages, page_stack};
    pub use sagui_widgets::{ScrollHandle, scroll_handle};
    pub use sagui_widgets::{Skeleton, skeleton, skeleton_text};
    pub use sagui_widgets::{SwipeAction, swipe_action, swipe_actions};
    pub use sagui_widgets::{TabDrag, TabLink, TabMove, tab_link};
    pub use sagui_widgets::{TextHandle, text_handle};
    pub use sagui_widgets::{ToastId, ToastPlacement, ToastRef, Toasts, toasts};
    pub use sagui_widgets::{VirtualGrid, VirtualList, virtual_grid, virtual_list};
    pub use sagui_widgets::{badge, count_pill, icon_button, radio_group, range_slider};
    pub use sagui_widgets::{
        badge::BadgeStyle,
        button::{ButtonStyle, ButtonVariant},
        checkbox::CheckStyle,
        menu::menu_item,
        progress::ProgressStyle,
        slider::SliderStyle,
        tabs::TabsStyle,
        textbox::InputStyle,
        toggle::ToggleStyle,
    };
    pub use sagui_widgets::{breakpoints, responsive};
    pub use sagui_widgets::{
        dynamic::{switch, when},
        hseparator as separator, hstack as row, numeric_up_down as number_input,
        password_box as password_input, scroll_viewer as scroll, tab_control as tabs,
        tab_item as tab, text_block as text, text_box as text_input, vstack as column,
    };
    pub use sagui_widgets::{info_bar, master_detail, metric_card, status_dot};
    pub use sagui_widgets::{layers as stack, spacer};
    pub use sagui_widgets::{nav_route, nav_routes};
    pub use sagui_widgets::{pull_to_refresh, zoomable};

    #[cfg(feature = "devtools")]
    pub use sagui_widgets::{DevToolsOverlay, dev_tools_overlay};

    #[cfg(any(
        all(feature = "winit", not(target_os = "android")),
        all(feature = "android", target_os = "android")
    ))]
    pub use crate::AppRunExt as _;
    pub use crate::system;
    pub use sagui_core::platform::BackendCallback;
    #[cfg(feature = "chrono")]
    pub use sagui_widgets::InvalidDateTime;
    pub use sagui_widgets::ScrollBehavior;
    pub use sagui_widgets::search;
    pub use sagui_widgets::{CommandPalette, PaletteItem, command_palette, palette_item};
    pub use sagui_widgets::{DateRangePicker, date_range_picker};
    pub use sagui_widgets::{DateValue, SimpleTime};
    pub use sagui_widgets::{TimeInput, time_input};
    #[cfg(all(feature = "winit", not(target_os = "android")))]
    pub use sagui_winit::RenderBackend;
    #[cfg(all(
        feature = "winit",
        feature = "dialogs",
        not(any(target_arch = "wasm32", target_os = "android"))
    ))]
    pub use sagui_winit::dialogs::{FileDialog, MessageBox};
}

pub use sagui_widgets::grid::grid;

#[doc(hidden)]
#[macro_export]
macro_rules! __children {
    ($($v:expr),* $(,)?) => {{
        let children = $crate::core::tree::Children;
        $(let children=$crate::core::tree::Append(children,$v);)*
        children
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __one {
    ($_:expr) => {
        ()
    };
}

/// Children without the chain of types that [`__children!`] makes, and without
/// a stack array that creates one unwind state per element.
#[doc(hidden)]
#[macro_export]
macro_rules! __views {
    () => {
        $crate::core::tree::ViewList(::std::vec::Vec::new())
    };
    ($($v:expr),+ $(,)?) => {{
        const __LEN: usize = <[()]>::len(&[$($crate::__one!($v)),+]);
        let mut __children = $crate::core::tree::new_children(__LEN);
        $($crate::core::tree::push_child(&mut __children, $crate::core::tree::View::into_child($v));)+
        $crate::core::tree::ViewList(__children)
    }};
}

#[macro_export]
macro_rules! row {
    ($($v:expr),* $(,)?) => { $crate::widgets::hstack($crate::__views![$($v),*]) };
}

#[macro_export]
macro_rules! column {
    ($($v:expr),* $(,)?) => { $crate::widgets::vstack($crate::__views![$($v),*]) };
}

#[macro_export]
macro_rules! grid {
    ($($v:expr),* $(,)?) => { $crate::widgets::grid($crate::__children![$($v),*]) };
}

#[macro_export]
macro_rules! dock {
    ($($v:expr),* $(,)?) => { $crate::widgets::dock_panel($crate::__children![$($v),*]) };
}

#[macro_export]
macro_rules! stack {
    ($($v:expr),* $(,)?) => { $crate::widgets::layers($crate::__views![$($v),*]) };
}

pub use sagui_widgets::form::form;
#[macro_export]
macro_rules! form {
    ($($v:expr),* $(,)?) => { $crate::widgets::form($crate::__views![$($v),*]) };
}
