//! Cross-platform desktop and WebAssembly platform host for `sagui` via `winit`.
// A build without a renderer for its target, such as `canvas` alone on a desktop,
// still compiles, so that tests run there. Most of the host is then never reached.
#![cfg_attr(not(has_renderer), allow(unused, unreachable_code))]

#[cfg(not(any(
    feature = "native",
    feature = "sw",
    feature = "gdi",
    feature = "d2d",
    feature = "canvas",
    feature = "wgpu",
    // `sagui-webview` alone, which leaves the choice to the application.
    feature = "for-webview",
)))]
compile_error!(
    "sagui's windows need a renderer: enable the `native` feature, on by default, for the best \
     ones of the target, or name one of `sw`, `gdi`, `d2d`, `canvas` and `wgpu`"
);

#[cfg(feature = "a11y")]
mod access;
pub mod backend;
/// The renderers to try for an app which named `backend`.
///
/// Only that one, except where `WGPU_BACKEND` asks `wgpu` for OpenGL alone on
/// Windows, which is not built: `wgpu` says so and the other renderers follow.
#[cfg(all(windows, has_wgpu))]
fn chosen_chain(backend: RenderBackend, wgpu_backend: Option<&str>) -> Vec<RenderBackend> {
    let mut chain = vec![backend];
    if backend == RenderBackend::Wgpu
        && wgpu_backend.is_some_and(|asked| {
            ["gl", "gles", "opengl"]
                .iter()
                .any(|gl| asked.trim().eq_ignore_ascii_case(gl))
        })
    {
        let others = RenderBackend::fallback_chain();
        chain.extend(others.into_iter().filter(|&other| other != backend));
    }
    chain
}

#[cfg(not(all(windows, has_wgpu)))]
fn chosen_chain(backend: RenderBackend, _: Option<&str>) -> Vec<RenderBackend> {
    vec![backend]
}

/// Hands a font file to every renderer of this build, under the name `name`.
/// What `App::font` of the `sagui` crate calls.
#[doc(hidden)]
pub fn register_font(name: &str, bytes: std::sync::Arc<[u8]>) {
    #[cfg(has_canvas)]
    renderers::canvas::register_font(name, &bytes);
    #[cfg(has_d2d)]
    renderers::d2d::register_font(name, &bytes);
    #[cfg(has_gdi)]
    renderers::gdi::register_font(name, &bytes);
    #[cfg(has_sw)]
    renderers::sw::bundle_font(name, bytes.clone());
    #[cfg(has_wgpu)]
    sagui_wgpu::bundle_font(name, bytes.clone());
    let _ = (name, bytes);
}

#[cfg(test)]
mod chain_tests;
#[cfg(x11)]
mod dbus;
/// The renderer crates of this build, each from its own feature or from `native`.
mod renderers {
    #[cfg(all(has_canvas, feature = "canvas"))]
    pub(crate) use sagui_canvas as canvas;
    #[cfg(all(has_d2d, feature = "d2d"))]
    pub(crate) use sagui_d2d as d2d;
    #[cfg(all(has_gdi, feature = "gdi"))]
    pub(crate) use sagui_gdi as gdi;
    #[cfg(all(has_canvas, not(feature = "canvas")))]
    pub(crate) use sagui_native::canvas;
    #[cfg(all(has_d2d, not(feature = "d2d")))]
    pub(crate) use sagui_native::d2d;
    #[cfg(all(has_gdi, not(feature = "gdi")))]
    pub(crate) use sagui_native::gdi;
    #[cfg(all(has_sw, not(feature = "sw")))]
    pub(crate) use sagui_native::sw;
    #[cfg(feature = "sw")]
    pub(crate) use sagui_sw as sw;
}
#[cfg(all(has_sw, target_arch = "wasm32"))]
mod canvas;
#[cfg(all(feature = "dialogs", not(target_arch = "wasm32")))]
pub mod dialogs;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod extra;
mod files;
#[cfg(all(test, windows, has_sw))]
mod hidden_windows;
mod identity;
mod input;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod instance;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod memory;
#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub use input::set_files_on;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
#[doc(hidden)]
pub use instance::{is_first_instance, single_instance};
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
#[doc(hidden)]
pub use memory::remember_window;
#[cfg(all(x11, feature = "gtk-loop"))]
#[doc(hidden)]
pub mod gtk_loop;
#[cfg(all(feature = "inspect", debug_assertions))]
mod inspect;
#[cfg(all(feature = "inspect", debug_assertions, target_arch = "wasm32"))]
mod inspect_page;
mod languages;
#[cfg(any(target_arch = "wasm32", test))]
mod mirror;
#[cfg(windows)]
mod modal;
mod motion;
#[cfg(target_arch = "wasm32")]
mod page_share;
#[cfg(target_arch = "wasm32")]
mod web_history;
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub use web_history::link_routes;
#[cfg(x11)]
mod portal;
mod recovery;
mod secondary;
#[doc(hidden)]
pub mod sys;
#[cfg(not(target_arch = "wasm32"))]
mod system;
#[cfg(target_arch = "wasm32")]
mod text_agent;
mod today;
#[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
pub mod tray;
#[cfg(target_arch = "wasm32")]
mod web_clipboard;
#[cfg(target_arch = "wasm32")]
mod web_panic;
#[cfg(target_arch = "wasm32")]
mod web_system;
#[cfg(windows)]
mod win32;
#[cfg(x11)]
mod x11;

pub use backend::RenderBackend;
pub use languages::languages;

use backend::{RenderFrameTimings, WindowRenderer};
#[cfg(not(target_arch = "wasm32"))]
use input::OsClipboard;
use input::{
    logical_point, map_ime, map_key, map_modifiers, map_mouse_button, map_touch_phase,
    resize_cursor, resize_direction_at, typed_text, update_ime_area, wheel_lines,
};
#[cfg(all(windows, any(feature = "tray", test)))]
use win32::apply_win11_rounded_corners;
#[cfg(windows)]
use win32::{apply_win11_backdrop, apply_win11_corner_preference, install_win32_ctrl_c_handler};

use crate::sys::application::ApplicationHandler;
use crate::sys::dpi::LogicalSize;
#[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
use crate::sys::dpi::PhysicalPosition;
use crate::sys::event::{ElementState, WindowEvent};
use crate::sys::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
#[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
use crate::sys::window::WindowLevel;
use crate::sys::window::{CursorIcon, Icon, Window, WindowId};
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
use extra::Moment;
use recovery::Slot;
use sagui_core::color::Color;
#[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
use sagui_core::event::Key;
use sagui_core::event::{ClickTracker, Event, Modifiers, MouseButton};
use sagui_core::geometry::{Point, Rect, Size};
use sagui_core::platform::Identity;
use sagui_core::platform::{AppConfig, PlatformHost, RootBuilder, TrayIconConfig, UiDispatcher};
use sagui_core::reactive::{Binding, ReadSignal};
use sagui_core::render::RenderList;
use sagui_core::style::WindowBackdrop;
use sagui_core::touch::TouchGesture;
#[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
use sagui_core::tree::ExternalPopupRequest;
use sagui_core::tree::{UiTree, WindowCommand};
use secondary::SecondaryWindow;
use std::cell::Cell;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use web_time::{Duration, Instant};

#[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
use tray::{LiveTray, TrayHostAction, TrayUserEvent};

#[cfg(not(all(feature = "tray", not(target_arch = "wasm32"))))]
pub enum TrayUserEvent {
    #[cfg(feature = "a11y")]
    AccessKit(crate::access::Event),
    Dispatch(Box<dyn FnOnce() + Send>),
    ReactiveWake,
    Shutdown,
}

#[cfg(not(all(feature = "tray", not(target_arch = "wasm32"))))]
impl std::fmt::Debug for TrayUserEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "a11y")]
            Self::AccessKit(ev) => f.debug_tuple("AccessKit").field(ev).finish(),
            Self::Dispatch(_) => f.write_str("Dispatch(<fn>)"),
            Self::ReactiveWake => f.write_str("ReactiveWake"),
            Self::Shutdown => f.write_str("Shutdown"),
        }
    }
}

#[cfg(all(
    feature = "a11y",
    not(all(feature = "tray", not(target_arch = "wasm32")))
))]
impl From<crate::access::Event> for TrayUserEvent {
    fn from(event: crate::access::Event) -> Self {
        Self::AccessKit(event)
    }
}

// What `sagui::system` calls before a service, so that only the code of the
// services an application calls is linked into it. A program that uses
// `sagui_core::system` without `sagui` calls these itself.

thread_local! {
    /// What the services need, until the first of them is called. Never dropped if none
    /// is, which saves every other application the code to do so when a thread ends.
    static SYSTEM: std::cell::Cell<Option<std::mem::ManuallyDrop<UiDispatcher>>> =
        const { std::cell::Cell::new(None) };
}

/// Makes the services answer at all, and `open_url` work. The others here do it too.
#[doc(hidden)]
pub fn link_system() {
    if let Some(dispatcher) = SYSTEM.take().map(std::mem::ManuallyDrop::into_inner) {
        #[cfg(not(target_arch = "wasm32"))]
        system::install(dispatcher);
        #[cfg(target_arch = "wasm32")]
        web_system::install(dispatcher);
    }
}

/// Makes `pick_files` and `save_file` work.
#[doc(hidden)]
pub fn link_files() {
    link_system();
    #[cfg(not(target_arch = "wasm32"))]
    system::link_files();
    #[cfg(target_arch = "wasm32")]
    web_system::link_files();
}

/// Makes `share` work, where there is a share sheet: in a browser and on
/// Windows.
#[doc(hidden)]
pub fn link_share() {
    link_system();
    #[cfg(not(target_arch = "wasm32"))]
    system::link_share();
    #[cfg(target_arch = "wasm32")]
    web_system::link_share();
}

/// Makes notifications and their permission work, where there are any: in a
/// browser, on Windows and on Linux.
#[doc(hidden)]
pub fn link_notifications() {
    link_system();
    #[cfg(not(target_arch = "wasm32"))]
    system::link_notifications();
    #[cfg(target_arch = "wasm32")]
    web_system::link_notifications();
}

/// Makes `pick_folder` work, on a desktop.
#[doc(hidden)]
pub fn link_folder() {
    link_system();
    #[cfg(not(target_arch = "wasm32"))]
    system::link_folder();
}

/// Makes `open_path` work, on a desktop.
#[doc(hidden)]
pub fn link_open_path() {
    link_system();
    #[cfg(not(target_arch = "wasm32"))]
    system::link_open_path();
}

/// Makes `reveal_path` work, on a desktop.
#[doc(hidden)]
pub fn link_reveal_path() {
    link_system();
    #[cfg(not(target_arch = "wasm32"))]
    system::link_reveal_path();
}

/// `PlatformHost` backed by `winit` (Windows, macOS, Linux X11/Wayland, and WebAssembly).
#[derive(Debug, Clone, Copy)]
pub struct WinitPlatformHost {
    backend: Option<RenderBackend>,
}

impl Default for WinitPlatformHost {
    fn default() -> Self {
        Self::new()
    }
}

impl WinitPlatformHost {
    pub fn new() -> Self {
        Self { backend: None }
    }

    pub fn with_backend(backend: RenderBackend) -> Self {
        Self {
            backend: Some(backend),
        }
    }
}

impl PlatformHost for WinitPlatformHost {
    fn run(self, config: AppConfig, build_root: Option<RootBuilder>) {
        #[cfg(target_arch = "wasm32")]
        web_panic::report();
        if let Some(id) = config.identity.as_ref().and_then(|i| i.app_id.as_ref()) {
            identity::name_process(id);
        }
        // What notifications are shown under.
        #[cfg(any(windows, x11))]
        identity::keep_title(&config.title);
        let backend_chain = match self.backend {
            // Explicit selection is strict: exactly this backend, no fallback.
            Some(backend) => chosen_chain(backend, std::env::var("WGPU_BACKEND").ok().as_deref()),
            None => {
                let chain = RenderBackend::fallback_chain();
                assert!(
                    !chain.is_empty(),
                    "sagui has no renderer for this target in this build: enable the `native` \
                     feature, which picks the best ones (`canvas` alone draws in the browser \
                     only, `gdi` and `d2d` on Windows only)"
                );
                chain
            }
        };

        let event_loop = EventLoop::<TrayUserEvent>::with_user_event()
            .build()
            .unwrap_or_else(|error| panic!("create the event loop: {error}"));
        event_loop.set_control_flow(ControlFlow::Wait);
        let proxy = event_loop.create_proxy();
        #[cfg(windows)]
        if config.console_shutdown {
            install_win32_ctrl_c_handler(proxy.clone());
        }

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut handler = WinitAppHandler::new(config, build_root, backend_chain, proxy);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        handler.start_extra();

        // An error here is the display going away, a compositor or a server
        // that stopped: nothing is left to draw on, and it is no bug to panic
        // about. The application's code after `run` still gets to run.
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = event_loop.run_app(&mut handler) {
            eprintln!("sagui: the window system ended the application: {error}");
        }

        #[cfg(target_arch = "wasm32")]
        {
            use crate::sys::platform::web::EventLoopExtWebSys;
            event_loop.spawn_app(handler);
        }
    }
}

/// Only a tray build (or host tests) ever opens tray popup windows. Gating them
/// lets every non-tray application drop the popup window state and handlers.
#[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
struct TrayPopupWindow {
    schedule: FrameSchedule,
    window: Arc<Window>,
    renderer: WindowRenderer,
    tree: UiTree,
    render_list: RenderList,
    cursor_pos: Point,
    touch: TouchGesture,
    focused: bool,
    #[cfg(feature = "a11y")]
    a11y_adapter: crate::access::Adapter,
}

pub(crate) struct WinitAppHandler {
    /// The app's choice, over the system setting.
    reduced_motion: Option<bool>,
    #[cfg(test)]
    hidden: bool,
    /// What the main window's title bar was last told: `None` leaves it to the OS.
    title_theme: Option<crate::sys::window::Theme>,
    /// The theme went back to following the system, which may have changed.
    read_system_theme: bool,
    pub(crate) backend_chain: Vec<RenderBackend>,
    pub(crate) resolved_backend: Option<RenderBackend>,
    pub(crate) font_family: Option<String>,
    pub(crate) font_bytes: Option<Arc<[u8]>>,
    #[cfg(target_arch = "wasm32")]
    mount_id: Option<String>,
    /// `App::app_id`, and what was asked for by it.
    identity: Option<Box<Identity>>,
    title: String,
    title_signal: Option<ReadSignal<String>>,
    /// What the main window's pointer was last told to look like.
    cursor_shown: CursorIcon,
    initial_size: Size,
    decorations: bool,
    resizable: bool,
    background: Option<Color>,
    pub(crate) icon_rgba: Option<(Vec<u8>, u32, u32)>,
    #[cfg_attr(not(windows), allow(dead_code))]
    backdrop: WindowBackdrop,
    #[cfg(not(target_arch = "wasm32"))]
    on_file_drop: Option<Box<dyn FnMut(PathBuf)>>,
    on_backend: Option<sagui_core::platform::BackendCallback>,
    /// Set while no backend of the fallback order can draw.
    all_failed: bool,
    on_dispatcher_ready: Option<Box<dyn FnOnce(UiDispatcher)>>,
    dispatcher: UiDispatcher,
    min_size: Option<Size>,
    max_size: Option<Size>,
    startup_location: sagui_core::platform::WindowStartupLocation,
    fullscreen: bool,
    always_on_top: bool,
    on_closing: Option<Box<dyn FnMut() -> bool>>,
    maximized_signal: Option<Binding<bool>>,
    build_root: Option<RootBuilder>,
    initialized: bool,
    pending_tray: Option<TrayIconConfig>,
    #[cfg(any(x11, feature = "a11y", feature = "tray", target_arch = "wasm32"))]
    proxy: EventLoopProxy<TrayUserEvent>,
    wake_pending: Rc<Cell<bool>>,
    _write_observer: sagui_core::reactive::SignalObserver,
    #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
    live_tray: Option<LiveTray>,
    #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
    tray_popups: Vec<TrayPopupWindow>,
    pub(crate) secondary_windows: Vec<SecondaryWindow>,
    #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
    pending_popup_focus_check: bool,
    pub(crate) tree: UiTree,
    render_list: RenderList,
    pub(crate) window: Option<Arc<Window>>,
    renderer: Option<WindowRenderer>,
    #[cfg(feature = "a11y")]
    a11y_adapter: Option<crate::access::Adapter>,
    pub(crate) start_time: Instant,
    schedule: FrameSchedule,
    bench_out: Option<String>,
    bench_stress: bool,
    bench_first_frame_ms: Option<f64>,
    bench_stress_start: Option<Instant>,
    bench_stress_frames: u64,
    bench_done: bool,
    bench_profile: bool,
    bench_phase_totals_us: [f64; 7],
    bench_phase_frames: u64,
    cursor_pos: Point,
    clicks: ClickTracker,
    ime_area: Option<Rect>,
    touch: TouchGesture,
    pub(crate) modifiers: Modifiers,
    #[cfg(target_arch = "wasm32")]
    text_agent: Option<text_agent::TextAgent>,
    #[cfg(target_arch = "wasm32")]
    page_share: Option<page_share::PageShare>,
    #[cfg(all(feature = "inspect", debug_assertions))]
    inspector: Option<inspect::Inspector>,
}

#[cfg(feature = "a11y")]
fn handle_auxiliary_a11y_event(
    adapter: &mut crate::access::Adapter,
    tree: &mut UiTree,
    title: &str,
    event: crate::access::WindowEvent,
) -> bool {
    match event {
        crate::access::WindowEvent::InitialTreeRequested => {
            tree.process_reactive_updates();
            adapter.update_if_active(|| tree.build_accessibility_update(title));
            false
        }
        crate::access::WindowEvent::ActionRequested(request) => {
            tree.handle_accessibility_action(&request);
            true
        }
        crate::access::WindowEvent::AccessibilityDeactivated => false,
    }
}

/// How soon the next frame is wanted: at once while widgets or a fling move.
fn frame_wait(animating: bool, tree: &UiTree) -> Option<Duration> {
    if animating {
        Some(Duration::ZERO)
    } else {
        tree.next_frame_in()
    }
}

#[derive(Default)]
struct FrameSchedule {
    occluded: bool,
    failures: u8,
    deadline: Option<Instant>,
    /// When the renderer was last made anew after failing.
    recreated: Option<Instant>,
}

impl FrameSchedule {
    fn reset(&mut self, tree: &mut UiTree, window: &Window, occluded: bool) {
        *self = Self {
            occluded,
            recreated: self.recreated,
            ..Self::default()
        };
        if !occluded {
            tree.invalidate_all_paint();
            window.request_redraw();
        }
    }

    fn ready(&self) -> bool {
        !self.occluded
            && (self.failures == 0 || self.deadline.is_none_or(|at| at <= Instant::now()))
    }

    /// `wait` is how soon what moves wants the next frame.
    fn presented(&mut self, wait: Option<Duration>) {
        self.failures = 0;
        self.deadline = wait.map(|wait| Instant::now() + wait.max(Duration::from_millis(8)));
        // A frame drawn while a window is dragged may have set a deadline.
        #[cfg(windows)]
        modal::poke();
    }

    /// Whether the renderer gave up: it is out of retries, or has none.
    fn failed(&mut self, error: &sagui_core::render::FrameError, tree: &mut UiTree) -> bool {
        use sagui_core::render::FrameError;
        self.deadline = None;
        self.failures = self.failures.saturating_add(1);
        if matches!(error, FrameError::Occluded) {
            self.occluded = true;
            return false;
        }
        eprintln!("sagui: frame failed: {error}");
        if error.is_retryable() {
            // Do not consume damage after a failed present. After three
            // retries wait for new input, a resize or a visibility event.
            tree.invalidate_all_paint();
            if self.failures <= 3 {
                let delay = 16_u64 << (self.failures - 1);
                self.deadline = Some(Instant::now() + Duration::from_millis(delay));
            }
            return self.failures > 3;
        }
        // A frame which is wrong in itself would be wrong for any renderer.
        matches!(error, FrameError::Failed(_))
    }

    fn wake(&mut self, window: &Window, now: Instant, next: &mut Option<Instant>) {
        if let Some(at) = self.deadline {
            if at <= now {
                self.deadline = None;
                window.request_redraw();
            } else {
                *next = Some(next.map_or(at, |old| old.min(at)));
            }
        }
    }
}

impl WinitAppHandler {
    fn new(
        config: AppConfig,
        build_root: Option<RootBuilder>,
        backend_chain: Vec<RenderBackend>,
        proxy: EventLoopProxy<TrayUserEvent>,
    ) -> Self {
        #[cfg(all(feature = "inspect", debug_assertions))]
        let inspector = inspect::start(proxy.clone(), &config.title);
        let mut tree = match config.localization_signal {
            Some(signal) => UiTree::with_localization_signal(signal),
            None => config
                .localization
                .map_or_else(UiTree::new, UiTree::with_localization),
        };
        let wake_pending = Rc::new(Cell::new(false));
        let write_observer = sagui_core::reactive::observe_writes({
            let proxy = proxy.clone();
            let wake_pending = wake_pending.clone();
            move || {
                if !wake_pending.replace(true)
                    && proxy.send_event(TrayUserEvent::ReactiveWake).is_err()
                {
                    wake_pending.set(false);
                }
            }
        });
        // Set before the root is built, so views can ask for it while mounting.
        #[cfg(windows)]
        modal::install(proxy.clone());
        let dispatcher = {
            let proxy = proxy.clone();
            let shutdown = proxy.clone();
            UiDispatcher::new(move |task| {
                let _ = proxy.send_event(TrayUserEvent::Dispatch(task));
            })
            .with_shutdown(move || {
                let _ = shutdown.send_event(TrayUserEvent::Shutdown);
            })
        };
        tree.set_dispatcher(dispatcher.clone());
        // Before the root is built, so that views can use the system.
        SYSTEM.set(Some(std::mem::ManuallyDrop::new(dispatcher.clone())));
        if let Some(prepare) = config.prepare_tree {
            prepare(&mut tree);
        }
        tree.set_reduced_motion(
            config
                .reduced_motion
                .unwrap_or_else(motion::system_reduced_motion),
        );
        tree.set_today_source(today::local_today);
        tree.set_text_measurer(
            backend_chain[0]
                .create_text_measurer(config.font_family.as_deref(), config.font_bytes.clone()),
        );
        // What Android asks for. A browser does not say.
        #[cfg(target_arch = "wasm32")]
        tree.set_hold_time(Duration::from_millis(400));
        tree.set_theme_source(config.theme);
        if let Some(mode) = config.theme_mode {
            tree.set_theme_mode(mode);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(clip) = arboard::Clipboard::new() {
            tree.set_clipboard(OsClipboard(clip));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let proxy = proxy.clone();
            tree.set_clipboard(web_clipboard::WebClipboard {
                wake: Rc::new(move || {
                    let _ = proxy.send_event(TrayUserEvent::ReactiveWake);
                }),
            });
        }

        WinitAppHandler {
            #[cfg(test)]
            hidden: false,
            reduced_motion: config.reduced_motion,
            title_theme: None,
            read_system_theme: false,
            backend_chain,
            resolved_backend: None,
            font_family: config.font_family,
            font_bytes: config.font_bytes,
            #[cfg(target_arch = "wasm32")]
            mount_id: config.mount_id,
            identity: config.identity,
            title: config.title,
            title_signal: config.title_signal,
            cursor_shown: CursorIcon::Default,
            initial_size: config.size,
            decorations: config.decorations,
            resizable: config.resizable,
            background: config.background,
            icon_rgba: config.icon_rgba,
            backdrop: config.backdrop,
            #[cfg(not(target_arch = "wasm32"))]
            on_file_drop: config.on_file_drop,
            on_backend: config.on_backend,
            all_failed: false,
            on_dispatcher_ready: config.on_dispatcher_ready,
            dispatcher,
            min_size: config.min_size,
            max_size: config.max_size,
            startup_location: config.startup_location,
            fullscreen: config.fullscreen,
            always_on_top: config.always_on_top,
            on_closing: config.on_closing,
            maximized_signal: config.maximized_signal,
            build_root,
            initialized: false,
            pending_tray: config.tray,
            #[cfg(any(x11, feature = "a11y", feature = "tray", target_arch = "wasm32"))]
            proxy,
            wake_pending,
            _write_observer: write_observer,
            #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
            live_tray: None,
            #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
            tray_popups: Vec::new(),
            secondary_windows: Vec::new(),
            #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
            pending_popup_focus_check: false,
            tree,
            render_list: RenderList::new(),
            window: None,
            renderer: None,
            #[cfg(feature = "a11y")]
            a11y_adapter: None,
            start_time: Instant::now(),
            schedule: FrameSchedule::default(),
            bench_out: config
                .benchmark
                .then(|| std::env::var("BENCH_OUT").ok())
                .flatten(),
            bench_stress: config.benchmark
                && std::env::var("BENCH_STRESS").ok().as_deref() == Some("1"),
            bench_first_frame_ms: None,
            bench_stress_start: None,
            bench_stress_frames: 0,
            bench_done: false,
            bench_profile: config.benchmark
                && std::env::var("BENCH_PHASES").ok().as_deref() == Some("1"),
            bench_phase_totals_us: [0.0; 7],
            bench_phase_frames: 0,
            cursor_pos: Point::ORIGIN,
            clicks: ClickTracker::default(),
            ime_area: None,
            touch: TouchGesture::new(),
            modifiers: Modifiers::empty(),
            #[cfg(target_arch = "wasm32")]
            text_agent: None,
            #[cfg(target_arch = "wasm32")]
            page_share: None,
            #[cfg(all(feature = "inspect", debug_assertions))]
            inspector,
        }
    }

    /// What only some applications ask for. A second start of a single instance
    /// ends here, before there is a window.
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    #[inline(never)]
    fn start_extra(&mut self) {
        if let Some(early) = extra::EARLY.get() {
            early(self.identity.get_or_insert_default());
        }
        if let Some(identity) = &mut self.identity
            && let Some(extra) = identity
                .extension
                .as_mut()
                .and_then(|e| e.downcast_mut::<extra::Extra>())
        {
            extra(&mut Moment::Start {
                app_id: identity.app_id.as_deref(),
                dispatcher: &self.dispatcher,
            });
        }
    }

    fn app_id(&self) -> Option<&str> {
        self.identity.as_ref().and_then(|i| i.app_id.as_deref())
    }

    // Native lifecycle tests exercise the same surfaces without showing them
    // or taking focus from a user's application.
    fn show(&self, window: &Window, take_focus: bool) {
        #[cfg(test)]
        if self.hidden {
            return;
        }
        window.set_visible(true);
        if take_focus {
            window.focus_window();
        }
    }

    /// Tells the tree what the system looks like. winit knows on Windows, macOS
    /// and the web; elsewhere the desktop portal is asked.
    fn read_system_theme(&mut self, event_loop: &ActiveEventLoop) {
        self.read_system_theme = false;
        if let Some(os) = event_loop.system_theme() {
            self.tree
                .set_system_dark(Some(os == crate::sys::window::Theme::Dark));
        }
        #[cfg(x11)]
        if self.tree.follows_system_theme() {
            let proxy = self.proxy.clone();
            let dark = portal::dark(move || {
                let _ = proxy.send_event(TrayUserEvent::ReactiveWake);
            });
            self.tree.set_system_dark(dark);
        }
    }

    /// The title bar a window of this theme asks for. `None` lets the OS choose,
    /// which is what a theme following the OS needs: an explicit value would
    /// stop winit reporting later changes on some platforms.
    fn native_theme(&self, dark: bool) -> Option<crate::sys::window::Theme> {
        (!self.tree.follows_system_theme()).then_some(if dark {
            crate::sys::window::Theme::Dark
        } else {
            crate::sys::window::Theme::Light
        })
    }

    /// Keeps each title bar with the `dark` flag of its window's theme.
    fn sync_title_bars(&mut self) {
        let wanted = self.native_theme(self.tree.theme().dark);
        if wanted != self.title_theme
            && let Some(window) = &self.window
        {
            self.title_theme = wanted;
            self.read_system_theme |= wanted.is_none();
            window.set_theme(wanted);
        }
        for index in 0..self.secondary_windows.len() {
            let wanted = self.native_theme(self.secondary_windows[index].tree.theme().dark);
            let secondary = &mut self.secondary_windows[index];
            if wanted != secondary.title_theme {
                secondary.title_theme = wanted;
                secondary.window.set_theme(wanted);
            }
        }
    }

    fn request_reactive_redraws(&mut self) {
        let title = match self.title_signal {
            Some(signal) => Some(signal.get_untracked()),
            None => self.tree.window_title(),
        };
        if let Some(next) = title
            && next != self.title
        {
            self.title = next;
            if let Some(window) = &self.window {
                window.set_title(&self.title);
                // For the name of the window that screen readers have.
                window.request_redraw();
            }
        }
        self.tree.process_reactive_updates();
        if self.tree.needs_redraw()
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
        for secondary in &mut self.secondary_windows {
            if let Some(next) = secondary.tree.window_title()
                && next != secondary.title
            {
                secondary.window.set_title(&next);
                secondary.title = next;
                secondary.window.request_redraw();
            }
            secondary.tree.set_theme(self.tree.theme());
            secondary
                .tree
                .set_reduced_motion(self.tree.reduced_motion());
            secondary.tree.process_reactive_updates();
            if secondary.schedule.ready() && secondary.tree.needs_redraw() {
                secondary.window.request_redraw();
            }
        }
        self.sync_title_bars();
        #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
        for popup in &mut self.tray_popups {
            popup.tree.set_theme(self.tree.theme());
            popup.tree.set_reduced_motion(self.tree.reduced_motion());
            popup.tree.process_reactive_updates();
            if popup.schedule.ready() && popup.tree.needs_redraw() {
                popup.window.request_redraw();
            }
        }
    }

    fn redraw(&mut self) {
        if !self.schedule.ready() {
            return;
        }
        let (Some(window), Some(renderer)) = (&self.window, &mut self.renderer) else {
            return;
        };
        // Some browsers expose CSS pixel extents to ResizeObserver, even
        // with fractional device scaling. Match the physical backing store
        // to the canvas's actual CSS box and the scale used by pointer input.
        #[cfg(target_arch = "wasm32")]
        let phys = {
            use crate::sys::platform::web::WindowExtWebSys;
            window
                .canvas()
                .map(|canvas| {
                    let scale = window.scale_factor();
                    crate::sys::dpi::LogicalSize::new(
                        canvas.client_width() as f64,
                        canvas.client_height() as f64,
                    )
                    .to_physical::<u32>(scale)
                })
                .unwrap_or_else(|| window.inner_size())
        };
        #[cfg(not(target_arch = "wasm32"))]
        let phys = window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let scale = window.scale_factor();
        let logical = Size::new(phys.width as f64 / scale, phys.height as f64 / scale);

        let phase_start = Instant::now();
        let elapsed = self.start_time.elapsed();
        self.touch.tick(&mut self.tree, elapsed);
        let animating = self.tree.tick_animations(elapsed) || self.touch.is_flinging();
        let tick_us = phase_start.elapsed().as_secs_f64() * 1e6;

        if renderer.take_stale() {
            self.tree.invalidate_all_layout();
            self.tree.invalidate_all_paint();
        }

        let phase_start = Instant::now();
        self.tree.set_dpi_scale(scale);
        self.tree.layout(logical);
        let layout_us = phase_start.elapsed().as_secs_f64() * 1e6;

        let phase_start = Instant::now();
        self.tree.paint(&mut self.render_list);
        #[cfg(all(feature = "inspect", debug_assertions))]
        if let Some(window) = &self.window {
            let key = window.id().into();
            Self::inspector_marks(&mut self.inspector, key, &self.tree, &mut self.render_list);
        }
        if let Some(window) = &self.window {
            update_ime_area(window, &self.tree, &mut self.ime_area);
        }
        // Native views move before the frame is presented, so that the frame is
        // clipped around where they are now.
        self.tree.sync_native_views(window);
        let paint_us = phase_start.elapsed().as_secs_f64() * 1e6;
        let dirty = self.tree.pending_damage();

        #[cfg(feature = "a11y")]
        let a11y_us = {
            let phase_start = Instant::now();
            if let Some(adapter) = &mut self.a11y_adapter {
                let title = &self.title;
                let tree = &self.tree;
                adapter.update_if_active(|| tree.build_accessibility_update(title));
            }
            phase_start.elapsed().as_secs_f64() * 1e6
        };
        #[cfg(not(feature = "a11y"))]
        let a11y_us = 0.0;

        let phase_start = Instant::now();
        let clear = self
            .background
            .unwrap_or_else(|| self.tree.theme().colors.window);
        renderer.set_language_tag(self.tree.language_tag());
        let mut frame_timings = RenderFrameTimings::default();
        if let Err(error) = renderer.render_frame(
            phys.width,
            phys.height,
            scale,
            clear,
            dirty,
            &self.render_list,
            Some(&mut frame_timings),
        ) {
            let gave_up = self.schedule.failed(&error, &mut self.tree);
            self.frame_failed(Slot::Main, &error, gave_up);
            return;
        }
        self.schedule.presented(frame_wait(animating, &self.tree));
        self.tree.take_dirty_region();
        self.frame_presented();
        let render_us = phase_start.elapsed().as_secs_f64() * 1e6;

        self.tree
            .finish_frame(sagui_core::diagnostics::HostFrameTimings {
                tick_ms: tick_us / 1000.0,
                render_ms: render_us / 1000.0,
                rasterize_ms: frame_timings.rasterize_us / 1000.0,
                present_ms: frame_timings.present_us / 1000.0,
            });

        if self.bench_profile {
            self.bench_phase_totals_us[0] += tick_us;
            self.bench_phase_totals_us[1] += layout_us;
            self.bench_phase_totals_us[2] += paint_us;
            self.bench_phase_totals_us[3] += a11y_us;
            self.bench_phase_totals_us[4] += render_us;
            self.bench_phase_totals_us[5] += frame_timings.rasterize_us;
            self.bench_phase_totals_us[6] += frame_timings.present_us;
            self.bench_phase_frames += 1;
        }

        if self.bench_first_frame_ms.is_none() {
            let ms = self.start_time.elapsed().as_secs_f64() * 1000.0;
            self.bench_first_frame_ms = Some(ms);
            if !self.bench_stress {
                if let Some(path) = &self.bench_out {
                    let _ = std::fs::write(path, format!("first_frame_ms={ms:.2}\n"));
                }
            } else {
                self.bench_stress_start = Some(Instant::now());
            }
        } else if self.bench_stress && !self.bench_done {
            self.bench_stress_frames += 1;
            if let Some(t0) = self.bench_stress_start {
                let elapsed = t0.elapsed().as_secs_f64();
                if elapsed >= 2.0 {
                    let fps = self.bench_stress_frames as f64 / elapsed;
                    let ff = self.bench_first_frame_ms.unwrap_or(0.0);
                    if let Some(path) = &self.bench_out {
                        let mut output = format!("first_frame_ms={ff:.2}\nstress_fps={fps:.1}\n");
                        if let Some(window) = &self.window {
                            let size = window.inner_size();
                            output.push_str(&format!(
                                "window_physical={}x{}\nscale_factor={:.3}\n",
                                size.width,
                                size.height,
                                window.scale_factor()
                            ));
                        }
                        if self.bench_profile && self.bench_phase_frames > 0 {
                            let frames = self.bench_phase_frames as f64;
                            for (name, total) in [
                                ("tick", self.bench_phase_totals_us[0]),
                                ("layout", self.bench_phase_totals_us[1]),
                                ("paint", self.bench_phase_totals_us[2]),
                                ("a11y", self.bench_phase_totals_us[3]),
                                ("render", self.bench_phase_totals_us[4]),
                                ("rasterize", self.bench_phase_totals_us[5]),
                                ("present", self.bench_phase_totals_us[6]),
                            ] {
                                output.push_str(&format!("{name}_avg_us={:.2}\n", total / frames));
                            }
                        }
                        let _ = std::fs::write(path, output);
                    }
                    self.bench_done = true;
                }
            }
        }
    }

    #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
    fn redraw_tray_popup(&mut self, index: usize) {
        let theme = self.tree.theme();
        let Some(popup) = self.tray_popups.get_mut(index) else {
            return;
        };
        if !popup.schedule.ready() {
            return;
        }
        let phys = popup.window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let scale = popup.window.scale_factor();
        let logical = Size::new(phys.width as f64 / scale, phys.height as f64 / scale);

        let now = self.start_time.elapsed();
        popup.touch.tick(&mut popup.tree, now);
        let animating = popup.tree.tick_animations(now) || popup.touch.is_flinging();
        popup.tree.set_dpi_scale(scale);
        popup.tree.set_theme(theme);
        popup.tree.layout(logical);
        popup.tree.paint(&mut popup.render_list);
        let dirty = popup.tree.pending_damage();

        #[cfg(feature = "a11y")]
        popup
            .a11y_adapter
            .update_if_active(|| popup.tree.build_accessibility_update(""));

        let clear = popup.tree.theme().colors.surface;
        popup.renderer.set_language_tag(popup.tree.language_tag());
        if let Err(error) = popup.renderer.render_frame(
            phys.width,
            phys.height,
            scale,
            clear,
            dirty,
            &popup.render_list,
            None,
        ) {
            let gave_up = popup.schedule.failed(&error, &mut popup.tree);
            self.frame_failed(Slot::Popup(index), &error, gave_up);
            return;
        }
        popup.schedule.presented(frame_wait(animating, &popup.tree));
        popup.tree.take_dirty_region();
        popup.tree.finish_frame(Default::default());
        self.frame_presented();
    }

    /// The window at `index`, of all there are, if it is to be drawn now: it
    /// has something new, or its frame due by `soon`, which is then taken.
    #[cfg(windows)]
    #[inline(never)]
    fn take_frame(&mut self, index: usize, soon: Instant) -> Option<WindowId> {
        let secondary = self.secondary_windows.len();
        let (schedule, window, tree) = if index == 0 {
            (&mut self.schedule, self.window.as_ref()?, &self.tree)
        } else if index <= secondary {
            let w = self.secondary_windows.get_mut(index - 1)?;
            (&mut w.schedule, &w.window, &w.tree)
        } else {
            #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
            {
                let w = self.tray_popups.get_mut(index - 1 - secondary)?;
                (&mut w.schedule, &w.window, &w.tree)
            }
            #[cfg(not(all(not(target_arch = "wasm32"), any(feature = "tray", test))))]
            {
                return None;
            }
        };
        let due = schedule.deadline.is_some_and(|at| at <= soon);
        if due {
            schedule.deadline = None;
        }
        (due || tree.needs_redraw() && schedule.ready()).then(|| window.id())
    }

    /// What `about_to_wait` does, in a loop of Windows, which never calls it.
    #[cfg(windows)]
    #[inline(never)]
    fn modal_pass(&mut self, event_loop: &ActiveEventLoop) {
        if !modal::active() {
            return;
        }
        // Frames are drawn when the timer fires, and from here: a menu loop
        // does not deliver the redraws winit asks for.
        let fired = modal::answer();
        // The timer is too coarse to wait for a frame that is nearly due. No
        // frame is due at the start.
        let soon = if fired {
            Instant::now() + modal::FRAME
        } else {
            self.start_time
        };
        #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
        let popup_count = self.tray_popups.len();
        #[cfg(not(all(not(target_arch = "wasm32"), any(feature = "tray", test))))]
        let popup_count = 0;
        let mut new = false;
        for index in 0..1 + self.secondary_windows.len() + popup_count {
            if let Some(id) = self.take_frame(index, soon) {
                if fired {
                    self.window_event(event_loop, id, WindowEvent::RedrawRequested);
                } else {
                    // Something new to show is for the next firing.
                    new = true;
                }
            }
        }
        modal::pass(true);
        self.about_to_wait(event_loop);
        modal::pass(false);
        modal::wait(match event_loop.control_flow() {
            _ if new => Some(Duration::ZERO),
            ControlFlow::WaitUntil(at) => Some(at.saturating_duration_since(Instant::now())),
            _ => None,
        });
    }

    /// Tells a new window's tree which backend draws it. It was given the
    /// measurer of `assumed` before the renderer was made.
    fn name_backend(&self, tree: &mut UiTree, assumed: RenderBackend) {
        let backend = self.active_backend();
        if backend != assumed {
            tree.set_text_measurer(
                backend.create_text_measurer(self.font_family.as_deref(), self.font_bytes.clone()),
            );
        }
        tree.set_backend_name(backend.name());
    }

    /// The backend actually in use: the resolved fallback winner once the
    /// first window has been created, otherwise the preferred chain head.
    pub(crate) fn active_backend(&self) -> RenderBackend {
        self.resolved_backend.unwrap_or(self.backend_chain[0])
    }

    /// Creates a window renderer, walking the fallback chain on first use.
    ///
    /// Backend failure is system-level (missing driver, unsupported surface),
    /// not window-level, so the winner is cached and reused for every later
    /// window. When a fallback occurs, a warning is printed to stderr and the
    /// tree's text measurer is recreated to match the winning backend's font
    /// engine — text metrics feed layout, so they must agree with whatever
    /// actually renders.
    pub(crate) fn create_renderer_resolved(
        &mut self,
        window: Arc<Window>,
        width: u32,
        height: u32,
    ) -> Option<WindowRenderer> {
        let font_family = self.font_family.clone();
        let font_bytes = self.font_bytes.clone();
        if let Some(backend) = self.resolved_backend {
            let made = WindowRenderer::create(
                backend,
                window,
                width,
                height,
                font_family,
                font_bytes,
                None,
            );
            // A later window keeps going: its first frame fails, which brings it
            // into the recovery.
            return Some(made.unwrap_or(WindowRenderer::Lost));
        }
        let chain = self.backend_chain.clone();
        let (backend, renderer) = WindowRenderer::create_with_fallback(
            &chain,
            window,
            width,
            height,
            font_family.clone(),
            font_bytes.clone(),
            None,
        )?;
        let mut reason = None;
        if backend != chain[0] {
            let failed: Vec<&str> = chain
                .iter()
                .take_while(|&&b| b != backend)
                .map(|b| b.name())
                .collect();
            let failed = format!("{} failed to initialize", failed.join(", "));
            eprintln!(
                "sagui: render backend(s) {failed}; falling back to '{}'",
                backend.name()
            );
            reason = Some(failed);
            self.tree.set_text_measurer(
                backend.create_text_measurer(self.font_family.as_deref(), font_bytes),
            );
        }
        if self.bench_profile {
            eprintln!("sagui: selected renderer {}", backend.name());
        }
        self.tree.set_backend_name(backend.name());
        self.resolved_backend = Some(backend);
        self.report_backend(reason.as_deref());
        Some(renderer)
    }

    #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
    fn spawn_popup_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        builder: RootBuilder,
        screen_anchor: PhysicalPosition<i32>,
        align_left_of_anchor: bool,
        align_above_anchor: bool,
        take_focus: bool,
    ) {
        let mut tree = self.tree.new_child_tree();
        let assumed = self.active_backend();
        tree.set_text_measurer(
            assumed.create_text_measurer(self.font_family.as_deref(), self.font_bytes.clone()),
        );
        tree.set_theme(self.tree.theme());
        tree.set_external_popups(true);
        let root = tree.mount(builder);
        tree.set_root(root);

        let desired = tree.measure_desired(Size::new(360.0, 600.0));
        let popup_w = desired.width.max(150.0).ceil();
        let popup_h = desired.height.max(36.0).ceil();

        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes()
            .with_title("sagui_tray_menu")
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(popup_w, popup_h));
        #[cfg(windows)]
        {
            attrs = attrs.with_skip_taskbar(true);
        }
        let Ok(window) = event_loop.create_window(attrs) else {
            return;
        };
        #[cfg(windows)]
        apply_win11_rounded_corners(&window);
        // In windowless mode this can be the first window.
        self.read_system_theme(event_loop);
        tree.set_theme(self.tree.theme());
        let window = Arc::new(window);
        let scale = window.scale_factor();
        let phys_w = (popup_w * scale).ceil() as i32;
        let phys_h = (popup_h * scale).ceil() as i32;

        let x = if align_left_of_anchor {
            (screen_anchor.x - phys_w).max(0)
        } else {
            screen_anchor.x.max(0)
        };
        let y = if align_above_anchor {
            (screen_anchor.y - phys_h).max(0)
        } else {
            screen_anchor.y.max(0)
        };
        window.set_outer_position(PhysicalPosition::new(x, y));

        let Some(renderer) = self.create_renderer_resolved(
            window.clone(),
            phys_w.max(1) as u32,
            phys_h.max(1) as u32,
        ) else {
            return;
        };
        self.name_backend(&mut tree, assumed);

        #[cfg(feature = "a11y")]
        let a11y_adapter =
            crate::access::Adapter::with_event_loop_proxy(event_loop, &window, self.proxy.clone());
        let idx = self.tray_popups.len();
        self.tray_popups.push(TrayPopupWindow {
            schedule: FrameSchedule::default(),
            window: window.clone(),
            renderer,
            tree,
            render_list: RenderList::new(),
            cursor_pos: Point::ORIGIN,
            touch: TouchGesture::new(),
            focused: take_focus,
            #[cfg(feature = "a11y")]
            a11y_adapter,
        });
        self.redraw_tray_popup(idx);
        self.show(&window, take_focus);
    }

    #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
    fn process_popup_external_requests(&mut self, event_loop: &ActiveEventLoop, source_idx: usize) {
        let Some(popup) = self.tray_popups.get_mut(source_idx) else {
            return;
        };
        let requests = popup.tree.take_external_popup_requests();
        let windows = popup.tree.take_new_window_requests();
        let close = drain_window_commands(&mut popup.tree, Some(&popup.window), None);
        for req in windows {
            self.spawn_secondary_window(event_loop, req);
        }
        if close {
            self.tray_popups.truncate(source_idx);
            return;
        }
        for req in requests {
            // handles every ExternalPopupRequest
            match req {
                ExternalPopupRequest::CloseAll => {
                    self.tray_popups.clear();
                    return;
                }
                ExternalPopupRequest::CloseSelf => {
                    self.tray_popups.truncate(source_idx);
                    return;
                }
                ExternalPopupRequest::CloseChildren => {
                    self.tray_popups.truncate(source_idx + 1);
                }
                ExternalPopupRequest::Open { origin, builder } => {
                    self.tray_popups.truncate(source_idx + 1);
                    let Some(parent) = self.tray_popups.get(source_idx) else {
                        continue;
                    };
                    let scale = parent.window.scale_factor();
                    let parent_pos = parent
                        .window
                        .outer_position()
                        .unwrap_or(PhysicalPosition::new(0, 0));
                    let parent_size = parent.window.outer_size();
                    let monitor_right = parent
                        .window
                        .current_monitor()
                        .map(|m| m.position().x + m.size().width as i32)
                        .unwrap_or(i32::MAX);

                    // Open to the RIGHT by default; only flip left if it would overflow the monitor's right edge.
                    let anchor_y = parent_pos.y + (origin.y * scale).round() as i32;
                    let est_child_phys_w = (170.0 * scale).ceil() as i32;
                    let parent_right = parent_pos.x + parent_size.width as i32;
                    let open_left = parent_right + est_child_phys_w > monitor_right;
                    let anchor = if open_left {
                        PhysicalPosition::new(parent_pos.x + 2, anchor_y)
                    } else {
                        PhysicalPosition::new(parent_right - 2, anchor_y)
                    };
                    self.spawn_popup_window(event_loop, builder, anchor, open_left, false, false);
                }
                _ => debug_assert!(false, "a new ExternalPopupRequest is not handled here"),
            }
        }
    }

    #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
    fn open_rendered_tray_menu(
        &mut self,
        event_loop: &ActiveEventLoop,
        screen_x: f64,
        screen_y: f64,
        items: Vec<sagui_core::platform::TrayMenuItem>,
        live_items: Option<sagui_core::platform::TrayMenuBuilder>,
    ) {
        use sagui_core::tree::View;
        use sagui_widgets::{MenuItem, popup_menu};

        self.tray_popups.clear();
        self.pending_popup_focus_check = false;

        fn convert_tray_items(items: Vec<sagui_core::platform::TrayMenuItem>) -> Vec<MenuItem> {
            items
                .into_iter()
                // handles every TrayMenuItem
                .map(|item| match item {
                    sagui_core::platform::TrayMenuItem::Separator => MenuItem::separator(),
                    sagui_core::platform::TrayMenuItem::Action {
                        label,
                        enabled,
                        on_click,
                    } => {
                        if enabled {
                            MenuItem::action(label, move |cx| {
                                on_click();
                                cx.close_popups();
                            })
                        } else {
                            MenuItem::disabled(label)
                        }
                    }
                    sagui_core::platform::TrayMenuItem::Submenu {
                        label,
                        enabled,
                        items,
                    } => MenuItem::submenu(label, convert_tray_items(items)).enabled(enabled),
                    _ => {
                        debug_assert!(false, "a new TrayMenuItem is not handled here");
                        MenuItem::separator()
                    }
                })
                .collect()
        }

        let builder: RootBuilder = if let Some(live_items) = live_items {
            Box::new(move |tree| {
                let live_items = live_items.clone();
                popup_menu(move || convert_tray_items(live_items()))
                    .min_width(180.0)
                    .overlay_depth(0)
                    .build(tree)
            })
        } else {
            let menu_items = convert_tray_items(items);
            Box::new(move |tree| {
                popup_menu(menu_items)
                    .min_width(180.0)
                    .overlay_depth(0)
                    .build(tree)
            })
        };

        self.spawn_popup_window(
            event_loop,
            builder,
            PhysicalPosition::new(screen_x as i32, screen_y as i32),
            true,
            true,
            true,
        );
    }
}

impl ApplicationHandler<TrayUserEvent> for WinitAppHandler {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.initialized {
            return;
        }
        self.initialized = true;

        #[cfg(all(x11, feature = "gtk-loop"))]
        gtk_loop::set_host(self.proxy.clone(), x11_display(event_loop));

        #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
        if let Some(tray_cfg) = self.pending_tray.take() {
            self.live_tray = LiveTray::new(tray_cfg, self.proxy.clone());
        }
        #[cfg(not(all(feature = "tray", not(target_arch = "wasm32"))))]
        let _ = &self.pending_tray;

        // Hand the tree's dispatcher to the application once the loop runs.
        if let Some(cb) = self.on_dispatcher_ready.take() {
            cb(self.dispatcher.clone());
        }

        // Windowless mode: keep the event loop alive without creating a main window.
        let Some(build) = self.build_root.take() else {
            #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
            if self.live_tray.is_some() {
                return;
            }
            eprintln!(
                "sagui: windowless startup requires a working tray icon. Enable tray and provide App::tray_icon."
            );
            event_loop.exit();
            return;
        };

        let mut attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_decorations(self.decorations)
            .with_resizable(self.resizable)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(
                self.initial_size.width,
                self.initial_size.height,
            ));
        if let Some((rgba, w, h)) = self.icon_rgba.as_ref()
            && let Ok(icon) = Icon::from_rgba(rgba.clone(), *w, *h)
        {
            attrs = attrs.with_window_icon(Some(icon));
        }
        if let Some(min_sz) = self.min_size {
            attrs = attrs.with_min_inner_size(LogicalSize::new(min_sz.width, min_sz.height));
        }
        if let Some(max_sz) = self.max_size {
            attrs = attrs.with_max_inner_size(LogicalSize::new(max_sz.width, max_sz.height));
        }
        if self.always_on_top {
            attrs = attrs.with_window_level(crate::sys::window::WindowLevel::AlwaysOnTop);
        }
        if self.fullscreen {
            attrs = attrs.with_fullscreen(Some(crate::sys::window::Fullscreen::Borderless(None)));
        }
        if let sagui_core::platform::WindowStartupLocation::Manual(pt) = self.startup_location {
            attrs = attrs.with_position(crate::sys::dpi::LogicalPosition::new(pt.x, pt.y));
        }
        attrs = identity::name_window(attrs, self.app_id());
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        extra::tell(
            &mut self.identity,
            &mut Moment::Make {
                name: None,
                attrs: &mut attrs,
                event_loop,
                min: self.min_size,
                max: self.max_size,
            },
        );
        // Set only where the window was asked to be somewhere.
        let placed = attrs.position.is_some();
        #[cfg(all(feature = "inspect", debug_assertions))]
        if inspect::in_background() {
            attrs = attrs.with_active(false);
        }
        // Before the window, so that it opens in the right theme.
        self.read_system_theme(event_loop);
        self.title_theme = self.native_theme(self.tree.theme().dark);
        attrs = attrs.with_theme(self.title_theme);
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .unwrap_or_else(|error| panic!("create window: {error}")),
        );
        if self.startup_location == sagui_core::platform::WindowStartupLocation::CenterScreen
            && !placed
            && let Some(monitor) = window
                .current_monitor()
                .or_else(|| window.primary_monitor())
        {
            let m_pos = monitor.position();
            let m_size = monitor.size();
            let w_size = window.outer_size();
            let x = m_pos.x + (m_size.width as i32 - w_size.width as i32) / 2;
            let y = m_pos.y + (m_size.height as i32 - w_size.height as i32) / 2;
            window.set_outer_position(crate::sys::dpi::PhysicalPosition::new(x, y));
        }
        #[cfg(target_arch = "wasm32")]
        {
            use crate::sys::platform::web::WindowExtWebSys;
            if let Some(canvas) = window.canvas() {
                // winit focuses the canvas when it is pressed, and `focus()` scrolls
                // the page to what it focuses. This canvas is told not to.
                text_agent::keep_page_still(&canvas);
                sagui_core::host::page::set_canvas(Rc::new(canvas.clone()));
                self.page_share = Some(page_share::PageShare::new(&canvas));
                let style = canvas.style();
                let _ = style.set_property("width", &format!("{}px", self.initial_size.width));
                let _ = style.set_property("height", &format!("{}px", self.initial_size.height));
                if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                    let host = doc
                        .get_element_by_id(self.mount_id.as_deref().unwrap_or("sagui-root"))
                        .or_else(|| doc.body().map(|b| b.into()));
                    if let Some(parent) = host {
                        let _ = parent.append_child(&canvas);
                    }
                }
                let proxy = self.proxy.clone();
                let used = self
                    .page_share
                    .as_ref()
                    .map_or_else(Default::default, page_share::PageShare::used_flag);
                self.text_agent = text_agent::TextAgent::new(canvas, used, move || {
                    let _ = proxy.send_event(TrayUserEvent::ReactiveWake);
                });
            }
        }
        #[cfg(feature = "a11y")]
        let a11y_adapter =
            crate::access::Adapter::with_event_loop_proxy(event_loop, &window, self.proxy.clone());
        window.set_ime_allowed(true);
        #[cfg(any(all(feature = "dialogs", not(target_arch = "wasm32")), x11))]
        system::set_parent(&window);
        #[cfg(windows)]
        {
            if !self.decorations {
                // DWMWCP_ROUND = 2 gives borderless main windows native Windows 11 rounded corners + shadow.
                apply_win11_corner_preference(&window, 2);
            }
            if self.backdrop != WindowBackdrop::None {
                apply_win11_backdrop(&window, self.backdrop);
            }
        }

        let phys = window.inner_size();
        let Some(renderer) =
            self.create_renderer_resolved(window.clone(), phys.width.max(1), phys.height.max(1))
        else {
            eprintln!(
                "sagui: failed to create main renderer for {:?}",
                self.backend_chain
            );
            event_loop.exit();
            return;
        };

        let root_id = build(&mut self.tree);
        self.tree.set_root(root_id);

        self.show(&window, false);
        window.request_redraw();
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        extra::tell(&mut self.identity, &mut Moment::Made(&window));
        self.window = Some(window);
        self.renderer = Some(renderer);
        #[cfg(feature = "a11y")]
        {
            self.a11y_adapter = Some(a11y_adapter);
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        extra::tell(&mut self.identity, &mut Moment::Exit);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(windows)]
        modal::leave();
        // What ran may have written what the tree shows.
        #[cfg(all(x11, feature = "gtk-loop"))]
        if gtk_loop::turn() {
            self.request_reactive_redraws();
        }
        #[cfg(all(feature = "inspect", debug_assertions))]
        self.serve_inspector(event_loop);
        #[cfg(target_arch = "wasm32")]
        self.type_and_follow();
        #[cfg(x11)]
        {
            self.read_system_theme |= portal::take_changed();
        }
        if self.read_system_theme {
            self.read_system_theme(event_loop);
            self.request_reactive_redraws();
        }
        #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
        if self.pending_popup_focus_check {
            self.pending_popup_focus_check = false;
            if !self.tray_popups.iter().any(|p| p.focused) {
                self.tray_popups.clear();
            }
        }
        if self.bench_done {
            event_loop.exit();
            return;
        }
        if self.bench_stress && self.schedule.failures == 0 && !self.schedule.occluded {
            self.tree.invalidate_all_paint();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }
        let now = Instant::now();
        let frames = now;
        // In a loop of Windows the timer draws them. None is due at the start,
        // so none is asked for by then.
        #[cfg(windows)]
        let frames = if modal::active() {
            self.start_time
        } else {
            frames
        };
        let mut next: Option<Instant> = None;
        let mut sooner = |at: Instant| next = Some(next.map_or(at, |old| old.min(at)));
        if let Some(window) = &self.window
            && let Some(wait) = files::flush(&mut self.tree, window, self.cursor_pos)
        {
            sooner(now + wait);
        }
        for sec in &mut self.secondary_windows {
            if let Some(wait) = files::flush(&mut sec.tree, &sec.window, sec.cursor_pos) {
                sooner(now + wait);
            }
        }
        if let Some(window) = &self.window {
            self.schedule.wake(window, frames, &mut next);
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        extra::tell(&mut self.identity, &mut Moment::Idle(&mut next));
        #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
        for popup in &mut self.tray_popups {
            popup.schedule.wake(&popup.window, frames, &mut next);
        }
        for secondary in &mut self.secondary_windows {
            secondary
                .schedule
                .wake(&secondary.window, frames, &mut next);
        }
        // Debounced callbacks. Their writes wake the loop through the observer.
        // A long press that picks something up writes nothing, so look for it.
        let elapsed = self.start_time.elapsed();
        let mut run = |tree: &mut UiTree, window: Option<&Window>| {
            let idle = !tree.is_dragging();
            if let Some(at) = tree.tick_timers(elapsed) {
                let at = now + at.saturating_sub(elapsed);
                next = Some(next.map_or(at, |old| old.min(at)));
            }
            if idle
                && tree.is_dragging()
                && let Some(w) = window
            {
                w.request_redraw();
            }
        };
        run(&mut self.tree, self.window.as_deref());
        for secondary in &mut self.secondary_windows {
            run(&mut secondary.tree, Some(&secondary.window));
        }
        #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
        for popup in &mut self.tray_popups {
            run(&mut popup.tree, Some(&popup.window));
        }
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: TrayUserEvent) {
        match event {
            TrayUserEvent::Shutdown => {
                // Before the window goes.
                self.exiting(event_loop);
                #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
                self.tray_popups.clear();
                self.secondary_windows.clear();
                #[cfg(feature = "a11y")]
                {
                    self.a11y_adapter = None;
                }
                self.renderer = None;
                self.window = None;
                #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
                {
                    self.live_tray = None;
                }
                event_loop.exit();
            }
            TrayUserEvent::ReactiveWake => {
                self.wake_pending.set(false);
                #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
                if let Some(live) = &mut self.live_tray {
                    live.sync_live_model();
                }
                self.request_reactive_redraws();
                #[cfg(windows)]
                self.modal_pass(event_loop);
            }
            TrayUserEvent::Dispatch(task) => {
                task();
                self.request_reactive_redraws();
                #[cfg(windows)]
                self.modal_pass(event_loop);
            }
            #[cfg(feature = "a11y")]
            TrayUserEvent::AccessKit(a11y_event) => {
                if !cfg!(target_arch = "wasm32")
                    && let Some(index) = self
                        .secondary_windows
                        .iter()
                        .position(|secondary| secondary.window.id() == a11y_event.window_id)
                {
                    let secondary = &mut self.secondary_windows[index];
                    if handle_auxiliary_a11y_event(
                        &mut secondary.a11y_adapter,
                        &mut secondary.tree,
                        &secondary.title,
                        a11y_event.window_event,
                    ) {
                        self.finish_secondary_event(event_loop, index);
                    }
                    return;
                }
                #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
                if let Some(index) = self
                    .tray_popups
                    .iter()
                    .position(|popup| popup.window.id() == a11y_event.window_id)
                {
                    let popup = &mut self.tray_popups[index];
                    if handle_auxiliary_a11y_event(
                        &mut popup.a11y_adapter,
                        &mut popup.tree,
                        "",
                        a11y_event.window_event,
                    ) {
                        popup.window.request_redraw();
                        self.process_popup_external_requests(event_loop, index);
                    }
                    return;
                }
                if self
                    .window
                    .as_ref()
                    .is_none_or(|window| window.id() != a11y_event.window_id)
                {
                    return;
                }
                match a11y_event.window_event {
                    crate::access::WindowEvent::InitialTreeRequested => {
                        if let Some(adapter) = &mut self.a11y_adapter {
                            let title = &self.title;
                            let tree = &self.tree;
                            adapter.update_if_active(|| tree.build_accessibility_update(title));
                        }
                    }
                    crate::access::WindowEvent::ActionRequested(req) => {
                        self.tree.handle_accessibility_action(&req);
                        if self.process_window_commands(event_loop) {
                            return;
                        }
                        if self.tree.needs_redraw()
                            && let Some(w) = &self.window
                        {
                            w.request_redraw();
                        }
                    }
                    crate::access::WindowEvent::AccessibilityDeactivated => {}
                }
            }
            #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
            other => {
                if let Some(live) = &mut self.live_tray {
                    match live.handle_event(other) {
                        TrayHostAction::None => {}
                        TrayHostAction::OpenRenderedMenu {
                            screen_x,
                            screen_y,
                            items,
                            live_items,
                        } => {
                            self.open_rendered_tray_menu(
                                event_loop, screen_x, screen_y, items, live_items,
                            );
                        }
                    }
                }
                if self.tree.needs_redraw()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        #[cfg(all(feature = "inspect", debug_assertions))]
        if self.inspector_takes(window_id, &event) {
            return;
        }
        // The setting is changed in another window, so coming back is when to look.
        if matches!(event, WindowEvent::Focused(true)) {
            // Not reported as an event while the title bars are told a theme.
            self.read_system_theme(event_loop);
            if self.reduced_motion.is_none() {
                let reduced = motion::system_reduced_motion();
                self.tree.set_reduced_motion(reduced);
                for secondary in &mut self.secondary_windows {
                    secondary.tree.set_reduced_motion(reduced);
                }
            }
            // A file dialog belongs to the window the user works in. A menu from the
            // tray is gone by the time one opens.
            #[cfg(any(all(feature = "dialogs", not(target_arch = "wasm32")), x11))]
            {
                let secondary = self.secondary_windows.iter().map(|w| &w.window);
                let mut windows = self.window.iter().chain(secondary);
                if let Some(window) = windows.find(|w| w.id() == window_id) {
                    system::set_parent(window);
                }
            }
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
            extra::tell(&mut self.identity, &mut Moment::Changed(window_id));
        }
        if let WindowEvent::ModifiersChanged(mods) = &event {
            self.modifiers = map_modifiers(mods.state());
        }
        // Any window may be the one that reports it, and there may be no main one.
        if let WindowEvent::ThemeChanged(os_theme) = &event {
            // A window that was told a theme may report that one back.
            if self.tree.follows_system_theme() {
                self.tree
                    .set_system_dark(Some(*os_theme == crate::sys::window::Theme::Dark));
            } else {
                self.read_system_theme(event_loop);
            }
            self.request_reactive_redraws();
        }
        // Handle events directed at any floating rendered tray popup / submenu window.
        #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
        if let Some(idx) = self
            .tray_popups
            .iter()
            .position(|p| p.window.id() == window_id)
        {
            #[cfg(feature = "a11y")]
            {
                let popup = &mut self.tray_popups[idx];
                popup.a11y_adapter.process_event(&popup.window, &event);
            }
            match event {
                WindowEvent::Focused(is_focused) => {
                    if let Some(p) = self.tray_popups.get_mut(idx) {
                        p.focused = is_focused;
                    }
                    if !is_focused {
                        self.pending_popup_focus_check = true;
                    }
                }
                WindowEvent::CloseRequested => {
                    self.tray_popups.clear();
                }
                WindowEvent::RedrawRequested => self.redraw_tray_popup(idx),
                WindowEvent::Occluded(value) => {
                    let p = &mut self.tray_popups[idx];
                    p.tree.set_window_hidden(value);
                    p.schedule.reset(&mut p.tree, &p.window, value);
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(p) = self.tray_popups.get_mut(idx) {
                        let scale = p.window.scale_factor();
                        p.cursor_pos = logical_point(position, scale);
                        p.tree.dispatch_event(&Event::PointerMove {
                            pos: p.cursor_pos,
                            modifiers: self.modifiers,
                        });
                        if p.tree.needs_redraw() {
                            p.window.request_redraw();
                        }
                    }
                    self.process_popup_external_requests(event_loop, idx);
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    if let Some(btn) = map_mouse_button(button) {
                        if let Some(p) = self.tray_popups.get_mut(idx) {
                            let ev = match state {
                                ElementState::Pressed => Event::PointerDown {
                                    pos: p.cursor_pos,
                                    button: btn,
                                    click_count: 1,
                                    modifiers: self.modifiers,
                                },
                                ElementState::Released => Event::PointerUp {
                                    pos: p.cursor_pos,
                                    button: btn,
                                    modifiers: self.modifiers,
                                },
                            };
                            p.tree.dispatch_event(&ev);
                            if p.tree.needs_redraw() {
                                p.window.request_redraw();
                            }
                        }
                        self.process_popup_external_requests(event_loop, idx);
                        if self.tree.needs_redraw()
                            && let Some(w) = &self.window
                        {
                            w.request_redraw();
                        }
                    }
                }
                WindowEvent::Touch(touch) => {
                    if let Some(p) = self.tray_popups.get_mut(idx) {
                        p.touch.touch(
                            &mut p.tree,
                            map_touch_phase(touch.phase),
                            touch.id,
                            logical_point(touch.location, p.window.scale_factor()),
                            self.start_time.elapsed(),
                            self.modifiers,
                        );
                        // Menus run no animation frames, so they get no momentum.
                        if p.touch.is_flinging() {
                            p.touch.cancel(&mut p.tree);
                        }
                        if p.tree.needs_redraw() {
                            p.window.request_redraw();
                        }
                    }
                    self.process_popup_external_requests(event_loop, idx);
                    if self.tree.needs_redraw()
                        && let Some(w) = &self.window
                    {
                        w.request_redraw();
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    if let Some(key) = map_key(&event.logical_key) {
                        if event.state == ElementState::Pressed && key == Key::Escape {
                            self.tray_popups.clear();
                            return;
                        }
                        let p = &mut self.tray_popups[idx];
                        let modifiers = self.modifiers;
                        p.tree.dispatch_event(&match event.state {
                            ElementState::Pressed => Event::KeyDown { key, modifiers },
                            ElementState::Released => Event::KeyUp { key, modifiers },
                        });
                        if p.tree.needs_redraw() {
                            p.window.request_redraw();
                        }
                        self.process_popup_external_requests(event_loop, idx);
                    }
                }
                _ => {}
            }
            return;
        }

        // Handle events directed at any secondary top-level window opened via `Cx::open_window`.
        if !cfg!(target_arch = "wasm32")
            && let Some(idx) = self
                .secondary_windows
                .iter()
                .position(|w| w.window.id() == window_id)
        {
            self.handle_secondary_window_event(event_loop, idx, event);
            return;
        }

        // Stale events from a destroyed secondary must not reach the main window.
        if self.window.as_ref().is_none_or(|w| w.id() != window_id) {
            return;
        }
        #[cfg(feature = "a11y")]
        if let (Some(adapter), Some(window)) = (&mut self.a11y_adapter, &self.window) {
            adapter.process_event(window, &event);
        }

        match event {
            WindowEvent::CloseRequested => {
                if let Some(cb) = &mut self.on_closing
                    && !cb()
                {
                    return;
                }
                event_loop.exit();
            }
            WindowEvent::Focused(false) => {
                if self.tree.is_dragging() {
                    self.tree.cancel_drag();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                if self.tree.has_open_popups() {
                    self.tree.dismiss_popups();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::Focused(true) if !self.schedule.occluded => {
                self.tree.refocus_native_view();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::Focused(true) if self.schedule.occluded => {
                if let Some(w) = &self.window {
                    self.schedule.reset(&mut self.tree, w, false);
                }
            }
            WindowEvent::Occluded(value) => {
                self.tree.set_window_hidden(value);
                if let Some(w) = &self.window {
                    self.schedule.reset(&mut self.tree, w, value);
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                // Windows says nothing of a minimised window but its size.
                #[cfg(windows)]
                if let Some(w) = &self.window {
                    self.tree.set_window_hidden(w.is_minimized() == Some(true));
                }
                if let (Some(sig), Some(w)) = (&self.maximized_signal, &self.window) {
                    let is_max = w.is_maximized();
                    if sig.get() != is_max {
                        sig.set(is_max);
                    }
                }
                if let Some(w) = &self.window {
                    self.schedule.reset(&mut self.tree, w, false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self
                    .window
                    .as_ref()
                    .map(|w| w.scale_factor())
                    .unwrap_or(1.0);
                self.cursor_pos = logical_point(position, scale);
                self.tree.dispatch_event(&Event::PointerMove {
                    pos: self.cursor_pos,
                    modifiers: self.modifiers,
                });
                if self.tree.needs_redraw()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(btn) = map_mouse_button(button) else {
                    return;
                };
                if state == ElementState::Pressed
                    && btn == MouseButton::Left
                    && !self.decorations
                    && self.resizable
                    && let Some(w) = &self.window
                    && !w.is_maximized()
                    && let Some(dir) =
                        resize_direction_at(self.cursor_pos, w.inner_size(), w.scale_factor())
                {
                    let _ = w.drag_resize_window(dir);
                    return;
                }
                let ev = match state {
                    ElementState::Pressed => {
                        let click_count =
                            self.clicks
                                .press(self.start_time.elapsed(), self.cursor_pos, btn, 4.0);
                        Event::PointerDown {
                            pos: self.cursor_pos,
                            button: btn,
                            click_count,
                            modifiers: self.modifiers,
                        }
                    }
                    ElementState::Released => Event::PointerUp {
                        pos: self.cursor_pos,
                        button: btn,
                        modifiers: self.modifiers,
                    },
                };
                self.tree.dispatch_event(&ev);
                #[cfg(target_arch = "wasm32")]
                if state == ElementState::Pressed
                    && matches!(btn, MouseButton::Back | MouseButton::Forward)
                    && let Some(page) = &self.page_share
                {
                    page.side_button(self.tree.event_used());
                }
                if self.tree.needs_redraw()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(_) if self.tree.is_dragging() => {
                self.tree.dispatch_event(&Event::PointerMove {
                    pos: self.cursor_pos,
                    modifiers: self.modifiers,
                });
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
                let (dx, dy) = wheel_lines(delta, scale);
                #[cfg(target_arch = "wasm32")]
                if let Some(page) = &self.page_share {
                    self.cursor_pos = page.wheel_at();
                }
                self.tree.dispatch_event(&Event::PointerWheel {
                    pos: self.cursor_pos,
                    delta_x: dx,
                    delta_y: dy,
                    modifiers: self.modifiers,
                });
                #[cfg(target_arch = "wasm32")]
                if let Some(page) = &self.page_share {
                    page.used(self.tree.event_used());
                }
                if self.tree.needs_redraw()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            WindowEvent::Touch(touch) => {
                let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
                #[cfg(target_arch = "wasm32")]
                if let Some(agent) = &mut self.text_agent {
                    agent.touch(
                        touch.phase == crate::sys::event::TouchPhase::Started,
                        matches!(
                            touch.phase,
                            crate::sys::event::TouchPhase::Ended
                                | crate::sys::event::TouchPhase::Cancelled
                        ),
                        touch.phase == crate::sys::event::TouchPhase::Cancelled,
                        logical_point(touch.location, scale),
                    );
                }
                let now = self.start_time.elapsed();
                // A hold counts from the touch, and is over when its time is, also if no
                // frame came in between.
                #[cfg(target_arch = "wasm32")]
                self.tree.tick_timers(now);
                self.touch.touch(
                    &mut self.tree,
                    map_touch_phase(touch.phase),
                    touch.id,
                    logical_point(touch.location, scale),
                    now,
                    self.modifiers,
                );
                #[cfg(target_arch = "wasm32")]
                self.tree.tick_timers(now);
                #[cfg(target_arch = "wasm32")]
                if let Some(page) = &self.page_share {
                    page.claimed(self.touch.claim());
                    if touch.phase == crate::sys::event::TouchPhase::Started {
                        let pos = logical_point(touch.location, scale);
                        page.finger_down(self.tree.finger_directions(pos));
                    }
                }
                if (self.tree.needs_redraw() || self.touch.is_flinging())
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            WindowEvent::Ime(ime) => {
                self.tree.dispatch_event(&Event::Ime(map_ime(ime)));
                if self.tree.needs_redraw()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            // Keys already held when the window takes the focus, such as the Tab
            // that just left a native view, are not presses made here.
            WindowEvent::KeyboardInput {
                is_synthetic: true,
                ref event,
                ..
            } if event.state == ElementState::Pressed => {}
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(key) = map_key(&event.logical_key) {
                    let ev = match event.state {
                        ElementState::Pressed => Event::KeyDown {
                            key,
                            modifiers: self.modifiers,
                        },
                        ElementState::Released => Event::KeyUp {
                            key,
                            modifiers: self.modifiers,
                        },
                    };
                    self.tree.dispatch_event(&ev);
                    #[cfg(all(
                        feature = "inspect",
                        debug_assertions,
                        not(target_arch = "wasm32")
                    ))]
                    self.inspector_opens(&event, self.tree.event_used());
                    #[cfg(target_arch = "wasm32")]
                    if let Some(page) = &self.page_share {
                        page.used(self.tree.event_used());
                    }
                }
                if event.state == ElementState::Pressed
                    && let Some(text) = typed_text(event.text.as_deref(), self.modifiers)
                {
                    self.tree.dispatch_event(&Event::TextInput(text.to_owned()));
                }
                if self.tree.needs_redraw()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            // One event per file: `about_to_wait` delivers them together. A browser has
            // none of these; there `drop_zone` listens itself.
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::HoveredFile(path) => self.tree.file_hovered(path),
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::HoveredFileCancelled => {
                self.tree.files_cancelled();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::DroppedFile(path) => {
                if let Some(cb) = &mut self.on_file_drop {
                    cb(path.clone());
                }
                self.tree.file_dropped(path);
                if self.tree.needs_redraw()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
            }
            _ => {}
        }
        self.show_main_cursor();
        self.process_window_commands(event_loop);
    }
}

impl WinitAppHandler {
    /// The main window's pointer: the edges of a window without decorations
    /// come before what the tree asks for.
    fn show_main_cursor(&mut self) {
        let Some(w) = &self.window else {
            return;
        };
        // Not before the pointer was seen: the corner it starts at is an edge.
        let edge = (self.cursor_pos != Point::ORIGIN
            && !self.decorations
            && self.resizable
            && !w.is_maximized())
        .then(|| resize_direction_at(self.cursor_pos, w.inner_size(), w.scale_factor()))
        .flatten()
        .map(resize_cursor);
        show_cursor(w, &self.tree, edge, &mut self.cursor_shown);
    }

    fn process_window_commands(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let new_windows = self.tree.take_new_window_requests();
        for req in new_windows {
            self.spawn_secondary_window(event_loop, req);
        }
        if drain_window_commands(
            &mut self.tree,
            self.window.as_deref(),
            self.maximized_signal.as_ref(),
        ) && self.on_closing.as_mut().is_none_or(|cb| cb())
        {
            event_loop.exit();
            return true;
        }
        false
    }
}

fn drain_window_commands(
    tree: &mut UiTree,
    window: Option<&Window>,
    maximized: Option<&Binding<bool>>,
) -> bool {
    let mut close = tree.close_requested();
    tree.cancel_close_request();
    for command in tree.take_window_commands() {
        // handles every WindowCommand
        match command {
            WindowCommand::Close => close = true,
            WindowCommand::Minimize => {
                if let Some(w) = window {
                    w.set_minimized(true);
                }
            }
            WindowCommand::ToggleMaximize => {
                if let Some(w) = window {
                    let next = !w.is_maximized();
                    w.set_maximized(next);
                    if let Some(signal) = maximized {
                        signal.set(next);
                    }
                }
            }
            WindowCommand::DragMove => {
                if let Some(w) = window {
                    let _ = w.drag_window();
                }
            }
            _ => debug_assert!(false, "a new WindowCommand is not handled here"),
        }
    }
    close
}

/// Gives `window` the pointer its tree asks for, or `edge` if there is one. The
/// system is only told of a change; `shown` is what it was told last.
fn show_cursor(window: &Window, tree: &UiTree, edge: Option<CursorIcon>, shown: &mut CursorIcon) {
    let cursor = edge.unwrap_or_else(|| map_cursor_type(tree.active_cursor()));
    if cursor != *shown {
        *shown = cursor;
        window.set_cursor(cursor);
    }
}

fn map_cursor_type(c: sagui_core::tree::CursorType) -> CursorIcon {
    use sagui_core::tree::CursorType;
    // handles every CursorType
    match c {
        CursorType::Default => CursorIcon::Default,
        CursorType::Pointer => CursorIcon::Pointer,
        CursorType::Text => CursorIcon::Text,
        CursorType::Crosshair => CursorIcon::Crosshair,
        CursorType::Move => CursorIcon::Move,
        CursorType::NotAllowed => CursorIcon::NotAllowed,
        CursorType::Wait => CursorIcon::Wait,
        CursorType::Progress => CursorIcon::Progress,
        CursorType::ResizeNS => CursorIcon::NsResize,
        CursorType::ResizeEW => CursorIcon::EwResize,
        CursorType::ResizeNESW => CursorIcon::NeswResize,
        CursorType::ResizeNWSE => CursorIcon::NwseResize,
        CursorType::Grab => CursorIcon::Grab,
        CursorType::Grabbing => CursorIcon::Grabbing,
        _ => {
            debug_assert!(false, "a new CursorType is not handled here");
            CursorIcon::Default
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl WinitAppHandler {
    /// Hands the tree what the hidden text field received, and moves the keyboard
    /// to follow the focus. winit runs this inside the browser's own event.
    fn type_and_follow(&mut self) {
        let Some(agent) = &mut self.text_agent else {
            return;
        };
        for event in agent.take() {
            self.tree.dispatch_event(&event);
        }
        if web_clipboard::take_read(self.tree.focused()) {
            let (key, modifiers) = (Key::Char('v'), Modifiers::CTRL);
            self.tree.dispatch_event(&Event::KeyDown { key, modifiers });
            self.tree.dispatch_event(&Event::KeyUp { key, modifiers });
            web_clipboard::drop_given();
        }
        // A menu that opened over a field leaves it the one to paste into.
        if self.tree.ime_cursor_area().is_some() {
            web_clipboard::set_field(self.tree.focused());
        } else if !self.tree.has_open_popups() {
            web_clipboard::set_field(None);
        }
        agent.sync(&mut self.tree);
        if self.tree.needs_redraw()
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
    }
}

/// The connection to the X server, unless the window is on something else.
#[cfg(all(x11, feature = "gtk-loop"))]
fn x11_display(event_loop: &ActiveEventLoop) -> Option<*mut std::ffi::c_void> {
    use crate::sys::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    match event_loop.display_handle().ok()?.as_raw() {
        RawDisplayHandle::Xlib(handle) => handle.display.map(std::ptr::NonNull::as_ptr),
        _ => None,
    }
}

#[cfg(test)]
mod theme_tests {
    use sagui_core::style::{Accent, IntoThemeSource, Theme};
    use sagui_core::tree::UiTree;

    #[test]
    fn os_theme_applies_only_while_following() {
        let base = Theme::windows().accent(Accent::Red);
        let mut tree = UiTree::new();
        tree.set_theme_source(base.into_theme_source());
        let mut apply = |os| {
            tree.set_system_dark(os);
            tree.process_reactive_updates();
            tree.theme()
        };
        assert_eq!(apply(Some(true)), base.dark());
        assert_eq!(apply(Some(false)), base);
        assert_eq!(apply(None), base);

        // A theme that chose its mode does not follow.
        let mut tree = UiTree::new();
        tree.set_theme_source(base.light().into_theme_source());
        tree.set_system_dark(Some(true));
        tree.process_reactive_updates();
        assert_eq!(tree.theme(), base.light());
        assert!(!tree.follows_system_theme());
    }
}

#[cfg(all(test, not(has_renderer)))]
mod no_renderer {
    use super::*;

    #[test]
    #[should_panic(expected = "enable the `native`")]
    fn starting_a_window_says_which_features_bring_a_renderer() {
        WinitPlatformHost::new().run(AppConfig::default(), None);
    }
}

#[cfg(all(test, windows, has_wgpu))]
#[test]
fn asking_wgpu_for_opengl_on_windows_goes_on_to_the_other_renderers() {
    let wgpu = RenderBackend::Wgpu;
    assert_eq!(chosen_chain(wgpu, None), [wgpu]);
    assert_eq!(chosen_chain(wgpu, Some("dx12,gl")), [wgpu]);
    let chain = chosen_chain(wgpu, Some(" GL "));
    assert_eq!(chain[0], wgpu, "wgpu says why it refuses");
    assert_eq!(chain.len(), RenderBackend::fallback_chain().len());
}
