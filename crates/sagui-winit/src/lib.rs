//! Cross-platform desktop and WebAssembly platform host for `sagui` via `winit`.

pub mod backend;
#[cfg(all(feature = "dialogs", not(target_arch = "wasm32")))]
pub mod dialogs;
#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
mod input;
#[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
pub mod tray;
#[cfg(all(
    any(
        feature = "sw",
        all(feature = "gdi", windows),
        all(feature = "d2d", windows),
        feature = "wgpu"
    ),
    windows
))]
mod win32;

pub use backend::RenderBackend;

use backend::WindowRenderer;
#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
use input::{map_key, map_mouse_button, resize_cursor, resize_direction_at};
#[cfg(all(
    any(
        feature = "sw",
        all(feature = "gdi", windows),
        all(feature = "d2d", windows),
        feature = "wgpu"
    ),
    not(target_arch = "wasm32")
))]
use input::OsClipboard;
#[cfg(all(
    any(
        feature = "sw",
        all(feature = "gdi", windows),
        all(feature = "d2d", windows),
        feature = "wgpu"
    ),
    windows
))]
use win32::{
    apply_win11_backdrop, apply_win11_corner_preference, apply_win11_rounded_corners,
    install_win32_ctrl_c_handler,
};

use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton};
use sagui_core::geometry::{Point, Size};
use sagui_core::platform::{AppConfig, PlatformHost, RootBuilder, TrayIconConfig, UiDispatcher};
use sagui_core::reactive::RwSignal;
use sagui_core::render::RenderList;
use sagui_core::style::WindowBackdrop;
use sagui_core::tree::{ExternalPopupRequest, NewWindowRequest, UiTree, WindowCommand};
use std::path::PathBuf;
use std::sync::Arc;
use web_time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, Ime, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{CursorIcon, Icon, Window, WindowId, WindowLevel};

#[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
use tray::{LiveTray, TrayHostAction, TrayUserEvent};

#[cfg(not(all(feature = "tray", not(target_arch = "wasm32"))))]
pub enum TrayUserEvent {
    #[cfg(feature = "a11y")]
    AccessKit(accesskit_winit::Event),
    Dispatch(Box<dyn FnOnce() + Send>),
    Shutdown,
}

#[cfg(not(all(feature = "tray", not(target_arch = "wasm32"))))]
impl std::fmt::Debug for TrayUserEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "a11y")]
            Self::AccessKit(ev) => f.debug_tuple("AccessKit").field(ev).finish(),
            Self::Dispatch(_) => f.write_str("Dispatch(<fn>)"),
            Self::Shutdown => f.write_str("Shutdown"),
        }
    }
}

#[cfg(all(feature = "a11y", not(all(feature = "tray", not(target_arch = "wasm32")))))]
impl From<accesskit_winit::Event> for TrayUserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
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
        Self {
            backend: RenderBackend::default_backend(),
        }
    }

    pub fn with_backend(backend: RenderBackend) -> Self {
        Self {
            backend: Some(backend),
        }
    }
}

#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
impl PlatformHost for WinitPlatformHost {
    fn run(self, config: AppConfig, build_root: Option<RootBuilder>) {
        let backend = self
            .backend
            .or_else(RenderBackend::default_backend)
            .expect("at least one sagui-winit render backend feature must be enabled");

        let event_loop = EventLoop::<TrayUserEvent>::with_user_event()
            .build()
            .expect("create winit EventLoop");
        event_loop.set_control_flow(ControlFlow::Wait);
        let proxy = event_loop.create_proxy();
        #[cfg(windows)]
        install_win32_ctrl_c_handler(proxy.clone());

        let mut tree = UiTree::new();
        tree.set_text_measurer(
            backend.create_text_measurer(config.font_family.as_deref(), config.font_bytes.clone()),
        );
        if let Some(theme_sig) = config.theme {
            tree.bind_theme(theme_sig);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(clip) = arboard::Clipboard::new() {
            tree.set_clipboard(OsClipboard(clip));
        }

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut handler = WinitAppHandler {
            backend,
            font_family: config.font_family,
            font_bytes: config.font_bytes,
            title: config.title,
            initial_size: config.size,
            decorations: config.decorations,
            resizable: config.resizable,
            background: config.background,
            icon_rgba: config.icon_rgba,
            backdrop: config.backdrop,
            on_file_drop: config.on_file_drop,
            on_dispatcher_ready: config.on_dispatcher_ready,
            maximized_signal: config.maximized_signal,
            build_root,
            initialized: false,
            pending_tray: config.tray,
            proxy,
            #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
            live_tray: None,
            tray_popups: Vec::new(),
            secondary_windows: Vec::new(),
            pending_popup_focus_check: false,
            tree,
            render_list: RenderList::new(),
            window: None,
            renderer: None,
            #[cfg(feature = "a11y")]
            a11y_adapter: None,
            start_time: Instant::now(),
            animating: false,
            bench_out: std::env::var("BENCH_OUT").ok(),
            bench_stress: std::env::var("BENCH_STRESS").ok().as_deref() == Some("1"),
            bench_first_frame_ms: None,
            bench_stress_start: None,
            bench_stress_frames: 0,
            bench_done: false,
            cursor_pos: Point::ORIGIN,
            last_click: None,
            modifiers: Modifiers::empty(),
        };

        #[cfg(not(target_arch = "wasm32"))]
        event_loop
            .run_app(&mut handler)
            .expect("run winit event loop");

        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::EventLoopExtWebSys;
            event_loop.spawn_app(handler);
        }
    }
}

#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
struct TrayPopupWindow {
    window: Arc<Window>,
    renderer: WindowRenderer,
    tree: UiTree,
    render_list: RenderList,
    cursor_pos: Point,
    focused: bool,
}

#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
struct SecondaryWindow {
    window: Arc<Window>,
    renderer: WindowRenderer,
    tree: UiTree,
    render_list: RenderList,
    cursor_pos: Point,
    animating: bool,
}

#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
struct WinitAppHandler {
    backend: RenderBackend,
    font_family: Option<String>,
    font_bytes: Option<Arc<[u8]>>,
    title: String,
    initial_size: Size,
    decorations: bool,
    resizable: bool,
    background: Option<Color>,
    icon_rgba: Option<(Vec<u8>, u32, u32)>,
    #[cfg_attr(not(windows), allow(dead_code))]
    backdrop: WindowBackdrop,
    on_file_drop: Option<Box<dyn FnMut(PathBuf)>>,
    on_dispatcher_ready: Option<Box<dyn FnOnce(UiDispatcher)>>,
    maximized_signal: Option<RwSignal<bool>>,
    build_root: Option<RootBuilder>,
    initialized: bool,
    pending_tray: Option<TrayIconConfig>,
    proxy: EventLoopProxy<TrayUserEvent>,
    #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
    live_tray: Option<LiveTray>,
    tray_popups: Vec<TrayPopupWindow>,
    secondary_windows: Vec<SecondaryWindow>,
    pending_popup_focus_check: bool,
    tree: UiTree,
    render_list: RenderList,
    window: Option<Arc<Window>>,
    renderer: Option<WindowRenderer>,
    #[cfg(feature = "a11y")]
    a11y_adapter: Option<accesskit_winit::Adapter>,
    start_time: Instant,
    animating: bool,
    bench_out: Option<String>,
    bench_stress: bool,
    bench_first_frame_ms: Option<f64>,
    bench_stress_start: Option<Instant>,
    bench_stress_frames: u64,
    bench_done: bool,
    cursor_pos: Point,
    last_click: Option<(Instant, Point, MouseButton)>,
    modifiers: Modifiers,
}

#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
impl WinitAppHandler {
    fn redraw(&mut self) {
        let (Some(window), Some(renderer)) = (&self.window, &mut self.renderer) else {
            return;
        };
        let phys = window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let scale = window.scale_factor();
        let logical = Size::new(phys.width as f64 / scale, phys.height as f64 / scale);

        self.animating = self.tree.tick_animations(self.start_time.elapsed());
        self.tree.set_dpi_scale(scale);
        self.tree.layout(logical);
        self.tree.paint(&mut self.render_list);
        let dirty = self.tree.take_dirty_region();

        #[cfg(feature = "a11y")]
        if let Some(adapter) = &mut self.a11y_adapter {
            let title = &self.title;
            let tree = &self.tree;
            adapter.update_if_active(|| tree.build_accessibility_update(title));
        }

        let clear = self.background.unwrap_or_else(|| self.tree.theme().window_bg);
        renderer.render_frame(
            phys.width,
            phys.height,
            scale,
            clear,
            dirty,
            &self.render_list,
        );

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
                        let _ = std::fs::write(
                            path,
                            format!("first_frame_ms={ff:.2}\nstress_fps={fps:.1}\n"),
                        );
                    }
                    self.bench_done = true;
                }
            }
        }
    }

    fn redraw_tray_popup(&mut self, index: usize) {
        let theme = self.tree.theme();
        let Some(popup) = self.tray_popups.get_mut(index) else {
            return;
        };
        let phys = popup.window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let scale = popup.window.scale_factor();
        let logical = Size::new(phys.width as f64 / scale, phys.height as f64 / scale);

        popup.tree.set_dpi_scale(scale);
        popup.tree.set_theme(theme);
        popup.tree.layout(logical);
        popup.tree.paint(&mut popup.render_list);
        let dirty = popup.tree.take_dirty_region();

        let clear = popup.tree.theme().surface_bg;
        popup.renderer.render_frame(
            phys.width,
            phys.height,
            scale,
            clear,
            dirty,
            &popup.render_list,
        );
    }

    fn spawn_popup_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        builder: RootBuilder,
        screen_anchor: PhysicalPosition<i32>,
        align_left_of_anchor: bool,
        align_above_anchor: bool,
        take_focus: bool,
    ) {
        let mut tree = UiTree::new();
        tree.set_text_measurer(
            self.backend
                .create_text_measurer(self.font_family.as_deref(), self.font_bytes.clone()),
        );
        tree.set_theme(self.tree.theme());
        tree.set_external_popups(true);
        let root = builder(&mut tree);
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
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_skip_taskbar(true);
        }
        let Ok(window) = event_loop.create_window(attrs) else {
            return;
        };
        #[cfg(windows)]
        apply_win11_rounded_corners(&window);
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

        let Some(renderer) = WindowRenderer::create(
            self.backend,
            window.clone(),
            phys_w.max(1) as u32,
            phys_h.max(1) as u32,
            self.font_family.clone(),
            self.font_bytes.clone(),
        ) else {
            return;
        };

        let idx = self.tray_popups.len();
        self.tray_popups.push(TrayPopupWindow {
            window: window.clone(),
            renderer,
            tree,
            render_list: RenderList::new(),
            cursor_pos: Point::ORIGIN,
            focused: take_focus,
        });
        self.redraw_tray_popup(idx);
        window.set_visible(true);
        if take_focus {
            window.focus_window();
        }
    }

    fn process_popup_external_requests(
        &mut self,
        event_loop: &ActiveEventLoop,
        source_idx: usize,
    ) {
        let requests = match self.tray_popups.get_mut(source_idx) {
            Some(p) => p.tree.take_external_popup_requests(),
            None => return,
        };

        for req in requests {
            match req {
                ExternalPopupRequest::CloseAll => {
                    self.tray_popups.clear();
                    return;
                }
                ExternalPopupRequest::Trim(depth) => {
                    // `depth` is the popup's own overlay_depth (0 for root popup -> keep 1 window).
                    self.tray_popups.truncate(depth + 1);
                }
                ExternalPopupRequest::Open {
                    keep_depth,
                    origin,
                    builder,
                } => {
                    self.tray_popups.truncate(keep_depth + 1);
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
                    self.spawn_popup_window(
                        event_loop,
                        builder,
                        anchor,
                        open_left,
                        false,
                        false,
                    );
                }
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
    ) {
        use sagui_core::tree::View;
        use sagui_widgets::{MenuItem, popup_menu};

        self.tray_popups.clear();
        self.pending_popup_focus_check = false;

        fn convert_tray_items(items: Vec<sagui_core::platform::TrayMenuItem>) -> Vec<MenuItem> {
            items
                .into_iter()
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
                    } => MenuItem::Submenu {
                        label,
                        enabled,
                        items: convert_tray_items(items),
                    },
                })
                .collect()
        }

        let menu_items = convert_tray_items(items);
        let builder: RootBuilder = Box::new(move |tree| {
            popup_menu(menu_items)
                .min_width(180.0)
                .overlay_depth(0)
                .build(tree)
        });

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

#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
impl ApplicationHandler<TrayUserEvent> for WinitAppHandler {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.initialized {
            return;
        }
        self.initialized = true;

        #[cfg(all(feature = "tray", not(target_arch = "wasm32")))]
        if let Some(tray_cfg) = self.pending_tray.take() {
            self.live_tray = LiveTray::new(tray_cfg, self.proxy.clone());
        }
        #[cfg(not(all(feature = "tray", not(target_arch = "wasm32"))))]
        let _ = &self.pending_tray;

        // Invoke `on_dispatcher_ready` once with a thread-safe UiDispatcher backed by EventLoopProxy.
        if let Some(cb) = self.on_dispatcher_ready.take() {
            let proxy = self.proxy.clone();
            let dispatcher = UiDispatcher::new(move |task| {
                let _ = proxy.send_event(TrayUserEvent::Dispatch(task));
            });
            cb(dispatcher);
        }

        // Windowless mode: keep the event loop alive without creating a main window.
        let Some(build) = self.build_root.take() else {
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
        if let Some((rgba, w, h)) = self.icon_rgba.as_ref() {
            if let Ok(icon) = Icon::from_rgba(rgba.clone(), *w, *h) {
                attrs = attrs.with_window_icon(Some(icon));
            }
        }
        let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::WindowExtWebSys;
            if let Some(canvas) = window.canvas() {
                let style = canvas.style();
                let _ = style.set_property("width", &format!("{}px", self.initial_size.width));
                let _ = style.set_property("height", &format!("{}px", self.initial_size.height));
                if let Some(web_win) = web_sys::window() {
                    if let Some(doc) = web_win.document() {
                        let host = doc
                            .get_element_by_id("sagui-root")
                            .or_else(|| doc.body().map(|b| b.into()));
                        if let Some(parent) = host {
                            let _ = parent.append_child(&canvas);
                        }
                    }
                }
            }
        }
        #[cfg(feature = "a11y")]
        let a11y_adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        window.set_ime_allowed(true);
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
        let renderer = WindowRenderer::create(
            self.backend,
            window.clone(),
            phys.width.max(1),
            phys.height.max(1),
            self.font_family.clone(),
            self.font_bytes.clone(),
        )
        .expect("create window renderer");

        let root_id = build(&mut self.tree);
        self.tree.set_root(root_id);

        window.set_visible(true);
        window.request_redraw();
        self.window = Some(window);
        self.renderer = Some(renderer);
        #[cfg(feature = "a11y")]
        {
            self.a11y_adapter = Some(a11y_adapter);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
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
        if self.bench_stress {
            self.tree.invalidate_all_paint();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }
        let any_anim = self.animating || self.secondary_windows.iter().any(|w| w.animating);
        if any_anim {
            if self.animating {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            for sec in &self.secondary_windows {
                if sec.animating {
                    sec.window.request_redraw();
                }
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(8),
            ));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: TrayUserEvent) {
        match event {
            TrayUserEvent::Shutdown => {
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
                return;
            }
            TrayUserEvent::Dispatch(task) => {
                task();
                if self.tree.needs_redraw() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                for sec in &mut self.secondary_windows {
                    if sec.tree.needs_redraw() {
                        sec.window.request_redraw();
                    }
                }
                return;
            }
            #[cfg(feature = "a11y")]
            TrayUserEvent::AccessKit(a11y_event) => {
                match a11y_event.window_event {
                    accesskit_winit::WindowEvent::InitialTreeRequested => {
                        if let Some(adapter) = &mut self.a11y_adapter {
                            let title = &self.title;
                            let tree = &self.tree;
                            adapter.update_if_active(|| tree.build_accessibility_update(title));
                        }
                    }
                    accesskit_winit::WindowEvent::ActionRequested(req) => {
                        self.tree.handle_accessibility_action(&req);
                        if self.process_window_commands(event_loop) {
                            return;
                        }
                        if self.tree.needs_redraw() {
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                    }
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
                }
                return;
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
                        } => {
                            self.open_rendered_tray_menu(event_loop, screen_x, screen_y, items);
                        }
                    }
                }
                if self.tree.needs_redraw() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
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
        // Handle events directed at any floating rendered tray popup / submenu window.
        if let Some(idx) = self
            .tray_popups
            .iter()
            .position(|p| p.window.id() == window_id)
        {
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
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(p) = self.tray_popups.get_mut(idx) {
                        let scale = p.window.scale_factor();
                        p.cursor_pos = Point::new(position.x / scale, position.y / scale);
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
                        if self.tree.needs_redraw() {
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    if event.state == ElementState::Pressed
                        && map_key(&event.logical_key) == Some(Key::Escape)
                    {
                        self.tray_popups.clear();
                    }
                }
                _ => {}
            }
            return;
        }

        // Handle events directed at any secondary top-level window opened via `Cx::open_window`.
        if let Some(idx) = self
            .secondary_windows
            .iter()
            .position(|w| w.window.id() == window_id)
        {
            self.handle_secondary_window_event(event_loop, idx, event);
            return;
        }

        #[cfg(feature = "a11y")]
        if let (Some(adapter), Some(window)) = (&mut self.a11y_adapter, &self.window) {
            adapter.process_event(window, &event);
        }

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(sig), Some(w)) = (self.maximized_signal, &self.window) {
                    let is_max = w.is_maximized();
                    if sig.get() != is_max {
                        sig.set(is_max);
                    }
                }
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                let state = mods.state();
                let mut m = Modifiers::empty();
                if state.shift_key() {
                    m.insert(Modifiers::SHIFT);
                }
                if state.control_key() {
                    m.insert(Modifiers::CTRL);
                }
                if state.alt_key() {
                    m.insert(Modifiers::ALT);
                }
                if state.super_key() {
                    m.insert(Modifiers::META);
                }
                self.modifiers = m;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self
                    .window
                    .as_ref()
                    .map(|w| w.scale_factor())
                    .unwrap_or(1.0);
                self.cursor_pos = Point::new(position.x / scale, position.y / scale);
                if !self.decorations && self.resizable {
                    if let Some(w) = &self.window {
                        let cursor = if w.is_maximized() {
                            CursorIcon::Default
                        } else {
                            resize_direction_at(self.cursor_pos, w.inner_size(), scale)
                                .map(resize_cursor)
                                .unwrap_or(CursorIcon::Default)
                        };
                        w.set_cursor(cursor);
                    }
                }
                self.tree.dispatch_event(&Event::PointerMove {
                    pos: self.cursor_pos,
                    modifiers: self.modifiers,
                });
                if self.tree.needs_redraw() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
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
                {
                    if let Some(w) = &self.window {
                        if !w.is_maximized() {
                            if let Some(dir) =
                                resize_direction_at(self.cursor_pos, w.inner_size(), w.scale_factor())
                            {
                                let _ = w.drag_resize_window(dir);
                                return;
                            }
                        }
                    }
                }
                let ev = match state {
                    ElementState::Pressed => {
                        let now = Instant::now();
                        let click_count = match self.last_click {
                            Some((t, p, b))
                                if b == btn
                                    && now.duration_since(t) <= Duration::from_millis(500)
                                    && (p.x - self.cursor_pos.x).abs() <= 4.0
                                    && (p.y - self.cursor_pos.y).abs() <= 4.0 =>
                            {
                                self.last_click = None;
                                2
                            }
                            _ => {
                                self.last_click = Some((now, self.cursor_pos, btn));
                                1
                            }
                        };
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
                if self.process_window_commands(event_loop) {
                    return;
                }
                if self.tree.needs_redraw() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64, y as f64),
                    MouseScrollDelta::PixelDelta(p) => (p.x / 36.0, p.y / 36.0),
                };
                self.tree.dispatch_event(&Event::PointerWheel {
                    pos: self.cursor_pos,
                    delta_x: dx,
                    delta_y: dy,
                    modifiers: self.modifiers,
                });
                if self.tree.needs_redraw() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                if !text.is_empty() {
                    self.tree.dispatch_event(&Event::TextInput(text));
                    if self.tree.needs_redraw() {
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
            }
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
                }
                if event.state == ElementState::Pressed
                    && !self
                        .modifiers
                        .intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::META)
                {
                    if let Some(text) = &event.text {
                        let s = text.as_str();
                        if !s.is_empty() && !s.chars().all(char::is_control) {
                            self.tree.dispatch_event(&Event::TextInput(s.to_owned()));
                        }
                    }
                }
                if self.tree.close_requested() {
                    event_loop.exit();
                    return;
                }
                if self.tree.needs_redraw() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(cb) = &mut self.on_file_drop {
                    cb(path.clone());
                }
                self.tree.dispatch_event(&Event::FileDropped(path));
                if self.process_window_commands(event_loop) {
                    return;
                }
                if self.tree.needs_redraw() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
            }
            _ => {}
        }
    }
}

#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu"
))]
impl WinitAppHandler {
    fn spawn_secondary_window(&mut self, event_loop: &ActiveEventLoop, req: NewWindowRequest) {
        let mut tree = UiTree::new();
        tree.set_text_measurer(
            self.backend
                .create_text_measurer(self.font_family.as_deref(), self.font_bytes.clone()),
        );
        tree.set_theme(self.tree.theme());
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(clip) = arboard::Clipboard::new() {
            tree.set_clipboard(OsClipboard(clip));
        }
        let root_id = (req.builder)(&mut tree);
        tree.set_root(root_id);

        let mut attrs = Window::default_attributes()
            .with_title(req.title)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(req.size.width, req.size.height));
        if let Some((rgba, w, h)) = self.icon_rgba.as_ref() {
            if let Ok(icon) = Icon::from_rgba(rgba.clone(), *w, *h) {
                attrs = attrs.with_window_icon(Some(icon));
            }
        }
        let Ok(window) = event_loop.create_window(attrs) else {
            return;
        };
        let window = Arc::new(window);
        window.set_ime_allowed(true);
        let phys = window.inner_size();
        let Some(renderer) = WindowRenderer::create(
            self.backend,
            window.clone(),
            phys.width.max(1),
            phys.height.max(1),
            self.font_family.clone(),
            self.font_bytes.clone(),
        ) else {
            return;
        };
        window.set_visible(true);
        window.request_redraw();
        self.secondary_windows.push(SecondaryWindow {
            window,
            renderer,
            tree,
            render_list: RenderList::new(),
            cursor_pos: Point::ORIGIN,
            animating: false,
        });
    }

    fn redraw_secondary_window(&mut self, idx: usize) {
        let theme = self.tree.theme();
        let elapsed = self.start_time.elapsed();
        let Some(sec) = self.secondary_windows.get_mut(idx) else {
            return;
        };
        let phys = sec.window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let scale = sec.window.scale_factor();
        let logical = Size::new(phys.width as f64 / scale, phys.height as f64 / scale);
        sec.animating = sec.tree.tick_animations(elapsed);
        sec.tree.set_dpi_scale(scale);
        sec.tree.set_theme(theme);
        sec.tree.layout(logical);
        sec.tree.paint(&mut sec.render_list);
        let dirty = sec.tree.take_dirty_region();
        let clear = sec.tree.theme().window_bg;
        sec.renderer.render_frame(
            phys.width,
            phys.height,
            scale,
            clear,
            dirty,
            &sec.render_list,
        );
    }

    fn handle_secondary_window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        idx: usize,
        event: WindowEvent,
    ) {
        let modifiers = self.modifiers;
        let mut close_this = false;
        let mut new_windows = Vec::new();
        match event {
            WindowEvent::CloseRequested => {
                close_this = true;
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(sec) = self.secondary_windows.get(idx) {
                    sec.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw_secondary_window(idx);
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    let scale = sec.window.scale_factor();
                    sec.cursor_pos = Point::new(position.x / scale, position.y / scale);
                    sec.tree.dispatch_event(&Event::PointerMove {
                        pos: sec.cursor_pos,
                        modifiers,
                    });
                    if sec.tree.needs_redraw() {
                        sec.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(btn) = map_mouse_button(button) {
                    if let Some(sec) = self.secondary_windows.get_mut(idx) {
                        let ev = match state {
                            ElementState::Pressed => Event::PointerDown {
                                pos: sec.cursor_pos,
                                button: btn,
                                click_count: 1,
                                modifiers,
                            },
                            ElementState::Released => Event::PointerUp {
                                pos: sec.cursor_pos,
                                button: btn,
                                modifiers,
                            },
                        };
                        sec.tree.dispatch_event(&ev);
                        if sec.tree.close_requested()
                            || sec
                                .tree
                                .take_window_commands()
                                .into_iter()
                                .any(|c| c == WindowCommand::Close)
                        {
                            close_this = true;
                        } else {
                            new_windows = sec.tree.take_new_window_requests();
                            if sec.tree.needs_redraw() {
                                sec.window.request_redraw();
                            }
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64, y as f64),
                    MouseScrollDelta::PixelDelta(p) => (p.x / 36.0, p.y / 36.0),
                };
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    sec.tree.dispatch_event(&Event::PointerWheel {
                        pos: sec.cursor_pos,
                        delta_x: dx,
                        delta_y: dy,
                        modifiers,
                    });
                    if sec.tree.needs_redraw() {
                        sec.window.request_redraw();
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    if let Some(key) = map_key(&event.logical_key) {
                        let ev = match event.state {
                            ElementState::Pressed => Event::KeyDown { key, modifiers },
                            ElementState::Released => Event::KeyUp { key, modifiers },
                        };
                        sec.tree.dispatch_event(&ev);
                    }
                    if event.state == ElementState::Pressed
                        && !modifiers.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::META)
                    {
                        if let Some(text) = &event.text {
                            let s = text.as_str();
                            if !s.is_empty() && !s.chars().all(char::is_control) {
                                sec.tree.dispatch_event(&Event::TextInput(s.to_owned()));
                            }
                        }
                    }
                    if sec.tree.close_requested() {
                        close_this = true;
                    } else if sec.tree.needs_redraw() {
                        sec.window.request_redraw();
                    }
                }
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    sec.tree.dispatch_event(&Event::FileDropped(path));
                    if sec.tree.needs_redraw() {
                        sec.window.request_redraw();
                    }
                }
            }
            _ => {}
        }

        if close_this {
            self.secondary_windows.remove(idx);
        }
        for req in new_windows {
            self.spawn_secondary_window(event_loop, req);
        }
        // Propagate reactive signal updates back to the main window too.
        if self.tree.needs_redraw() {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }

    fn process_window_commands(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let new_windows = self.tree.take_new_window_requests();
        for req in new_windows {
            self.spawn_secondary_window(event_loop, req);
        }
        let cmds = self.tree.take_window_commands();
        for cmd in cmds {
            match cmd {
                WindowCommand::Close => {
                    event_loop.exit();
                    return true;
                }
                WindowCommand::Minimize => {
                    if let Some(w) = &self.window {
                        w.set_minimized(true);
                    }
                }
                WindowCommand::ToggleMaximize => {
                    if let Some(w) = &self.window {
                        let next = !w.is_maximized();
                        w.set_maximized(next);
                        if let Some(sig) = self.maximized_signal {
                            sig.set(next);
                        }
                    }
                }
                WindowCommand::DragMove => {
                    if let Some(w) = &self.window {
                        let _ = w.drag_window();
                    }
                }
            }
        }
        if self.tree.close_requested() {
            event_loop.exit();
            return true;
        }
        false
    }
}
