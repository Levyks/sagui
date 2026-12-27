//! Lets the inspector look at the windows of this application and use them. Only in
//! builds with debug assertions.

use crate::sys::dpi::LogicalSize;
use crate::sys::event::{ElementState, MouseButton, WindowEvent};
use crate::sys::event_loop::{ActiveEventLoop, EventLoopProxy};
use crate::sys::window::{Window, WindowId};
use crate::{RenderBackend, TrayUserEvent, WinitAppHandler, map_key};
use sagui_core::color::Color;
use sagui_core::event::Key;
use sagui_core::geometry::Point;
#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "canvas", target_arch = "wasm32")
))]
use sagui_core::render::FrameRenderer;
use sagui_core::render::{Frame, RenderCommand, RenderList};
use sagui_core::tree::UiTree;
use sagui_inspect::problems::Pixels;
use sagui_inspect::protocol::WindowInfo;
use sagui_inspect::server::{Connector, Window as Lent};
use std::sync::Arc;

pub(crate) struct Inspector {
    connector: Connector,
    /// The press that picked a widget is over with its release.
    swallow: bool,
}

/// Starts listening, unless `SAGUI_INSPECT=0`. A page connects to the inspector instead,
/// if its address says where.
pub(crate) fn start(proxy: EventLoopProxy<TrayUserEvent>, title: &str) -> Option<Inspector> {
    let wake = move || {
        let _ = proxy.send_event(TrayUserEvent::Dispatch(Box::new(|| {})));
    };
    #[cfg(target_arch = "wasm32")]
    let connector = crate::inspect_page::connect(title, wake)
        .map(|jobs| Connector::over(jobs, title.to_owned()))?;
    #[cfg(not(target_arch = "wasm32"))]
    let connector = {
        let _ = title;
        if std::env::var("SAGUI_INSPECT").is_ok_and(|v| v == "0") {
            return None;
        }
        Connector::start(wake)
            .inspect_err(|e| eprintln!("sagui: this application cannot be inspected: {e}"))
            .ok()?
    };
    Some(Inspector {
        connector,
        swallow: false,
    })
}

/// Whether windows should open without taking the keyboard from what the user does.
pub(crate) fn in_background() -> bool {
    std::env::var_os("SAGUI_INSPECT_BACKGROUND").is_some()
}

/// Opens the inspector for this application.
#[cfg(not(target_arch = "wasm32"))]
fn launch() {
    let program = std::env::var_os("SAGUI_INSPECTOR").unwrap_or_else(|| "sagui-inspect".into());
    let pid = std::process::id().to_string();
    let mut command = std::process::Command::new(&program);
    command
        .args(["window", "--pid", &pid])
        // A person asked for this window, also if an agent started the application.
        .env_remove("SAGUI_INSPECT_BACKGROUND");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: an application without a console would get one.
        command.creation_flags(0x0800_0000);
    }
    let started = command.spawn();
    if started.is_err() {
        eprintln!(
            "sagui: cannot start {}. Install it with `cargo install sagui-inspector`, or set \
             SAGUI_INSPECTOR to its path.",
            program.to_string_lossy()
        );
    }
}

/// What the picture of a window is drawn with.
struct Painter {
    backend: RenderBackend,
    family: Option<String>,
    bytes: Option<Arc<[u8]>>,
}

impl Painter {
    fn paint(
        &self,
        tree: &mut UiTree,
        clear: Color,
        scale: f64,
        marks: &[RenderCommand],
    ) -> Option<(Pixels, Option<String>)> {
        let mut list = RenderList::new();
        tree.paint(&mut list);
        for mark in marks {
            list.push(mark.clone());
        }
        let view = tree.viewport();
        let (width, height) = (
            (view.width * scale).round() as u32,
            (view.height * scale).round() as u32,
        );
        if width == 0 || height == 0 {
            return None;
        }
        let frame = Frame {
            width,
            height,
            scale,
            clear,
            damage: None,
            list: &list,
        };
        let _ = (&self.family, &self.bytes);
        let own = |backend: RenderBackend| {
            (backend != self.backend).then(|| {
                format!(
                    "The window draws with {0}, whose picture cannot be read back, so {1} drew \
                     this one anew. Widgets, places and colours are those of the window, and \
                     letters may look slightly different. A mistake of {0} itself would not \
                     show here.",
                    self.backend.name(),
                    backend.name()
                )
            })
        };
        #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
        if self.backend == RenderBackend::Canvas {
            let mut renderer = sagui_canvas::CanvasRenderer::offscreen()?;
            renderer.render(frame).ok()?;
            let rgba = renderer.pixels()?;
            return Some((
                Pixels {
                    width,
                    height,
                    scale,
                    rgba,
                },
                None,
            ));
        }
        #[cfg(all(feature = "gdi", windows))]
        if self.backend == RenderBackend::Gdi || cfg!(not(feature = "sw")) {
            let mut renderer = sagui_gdi::GdiRenderer::with_default_family(self.family.clone());
            renderer.render(frame).ok()?;
            let mut rgba = renderer.pixels_bgra().to_vec();
            for p in rgba.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
                p[3] = 255;
            }
            return Some((
                Pixels {
                    width,
                    height,
                    scale,
                    rgba,
                },
                own(RenderBackend::Gdi),
            ));
        }
        #[cfg(feature = "sw")]
        {
            let mut renderer = sagui_sw::SoftwareRenderer::with_font_bytes(self.bytes.clone());
            renderer.render(frame).ok()?;
            let rgba = renderer.pixmap().data().to_vec();
            return Some((
                Pixels {
                    width,
                    height,
                    scale,
                    rgba,
                },
                own(RenderBackend::Software),
            ));
        }
        #[allow(unreachable_code)]
        {
            let _ = (frame, own);
            None
        }
    }
}

/// Shows a minimized window again, which keeps its size otherwise. Without the keyboard
/// focus where the system can do that, since somebody may be typing elsewhere.
fn restore(window: &Window) {
    #[cfg(windows)]
    {
        use crate::sys::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow};
            // SAFETY: the handle is that of a window which is borrowed here.
            unsafe { ShowWindow(handle.hwnd.get() as _, SW_SHOWNOACTIVATE) };
            return;
        }
    }
    window.set_minimized(false);
}

fn info(window: &Window, tree: &UiTree) -> WindowInfo {
    let view = tree.viewport();
    WindowInfo {
        title: window.title(),
        width: view.width,
        height: view.height,
        scale: window.scale_factor(),
        dark: tree.theme().dark,
        focused: window.has_focus(),
        maximized: window.is_maximized(),
        minimized: window.is_minimized() == Some(true),
        renderer: tree.backend_name().unwrap_or("").to_owned(),
    }
}

impl WinitAppHandler {
    /// Answers the inspector. Called whenever the loop is about to rest.
    pub(crate) fn serve_inspector(&mut self, event_loop: &ActiveEventLoop) {
        let Some(mut inspector) = self.inspector.take() else {
            return;
        };
        // A browser draws no hidden tab, so there may have been no first frame.
        if self.window.is_some() && self.tree.viewport().width <= 0.0 {
            self.tree.layout(self.initial_size);
        }
        let after = {
            let backend = self.active_backend();
            let (family, bytes) = (self.font_family.clone(), self.font_bytes.clone());
            let painter = |clear: Option<Color>, scale: f64| {
                let painter = Painter {
                    backend,
                    family: family.clone(),
                    bytes: bytes.clone(),
                };
                Box::new(move |tree: &mut UiTree, marks: &[RenderCommand]| {
                    let clear = clear.unwrap_or(tree.theme().colors.window);
                    painter.paint(tree, clear, scale, marks)
                })
            };
            let mut windows = Vec::new();
            if let Some(window) = &self.window {
                let picture = painter(self.background, window.scale_factor());
                windows.push(Lent {
                    key: window.id().into(),
                    info: info(window, &self.tree),
                    tree: &mut self.tree,
                    picture,
                });
            }
            let mut others: Vec<_> = Vec::new();
            for w in &self.secondary_windows {
                others.push(painter(None, w.window.scale_factor()));
            }
            for (w, picture) in self.secondary_windows.iter_mut().zip(others) {
                windows.push(Lent {
                    key: w.window.id().into(),
                    info: info(&w.window, &w.tree),
                    tree: &mut w.tree,
                    picture,
                });
            }
            inspector.connector.answer(&mut windows)
        };
        self.inspector = Some(inspector);
        let main = usize::from(self.window.is_some());
        for &index in &after.touched {
            if index < main {
                if self.process_window_commands(event_loop) {
                    return;
                }
            } else if index - main < self.secondary_windows.len() {
                self.finish_secondary_event(event_loop, index - main);
            }
        }
        if after.redraw || !after.touched.is_empty() {
            self.request_reactive_redraws();
            self.repaint_for_inspector();
        }
        if let Some((index, width, height)) = after.resize
            && let Some(window) = self.nth_window(index)
        {
            if window.is_minimized() == Some(true) {
                restore(window);
            }
            window.set_maximized(false);
            let _ = window.request_inner_size(LogicalSize::new(width, height));
            window.request_redraw();
        }
        if let Some(window) = after.maximize.and_then(|index| self.nth_window(index)) {
            window.set_maximized(true);
        }
        if let Some(index) = after.raise
            && let Some(window) = self.nth_window(index)
        {
            window.set_minimized(false);
            window.focus_window();
        }
    }

    fn nth_window(&self, index: usize) -> Option<&Arc<Window>> {
        self.window
            .iter()
            .chain(self.secondary_windows.iter().map(|w| &w.window))
            .nth(index)
    }

    fn repaint_for_inspector(&mut self) {
        self.tree.invalidate_all_paint();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        for w in &mut self.secondary_windows {
            w.tree.invalidate_all_paint();
            w.window.request_redraw();
        }
    }

    /// The outline of the picked widget, and the end of a frame.
    pub(crate) fn inspector_marks(
        inspector: &mut Option<Inspector>,
        window: u64,
        tree: &UiTree,
        list: &mut RenderList,
    ) {
        if let Some(inspector) = inspector {
            inspector.connector.drew();
            for mark in inspector.connector.marks(window, tree) {
                list.push(mark);
            }
        }
    }

    /// Opens the inspector with Ctrl+Shift+I, unless the application used the keys itself.
    /// In a browser they are those of its own developer tools.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn inspector_opens(&self, event: &crate::sys::event::KeyEvent, used: bool) {
        use sagui_core::event::Modifiers;
        if !used
            && self.inspector.is_some()
            && event.state == ElementState::Pressed
            && !event.repeat
            && self.modifiers == Modifiers::CTRL | Modifiers::SHIFT
            && matches!(map_key(&event.logical_key), Some(Key::Char('i' | 'I')))
        {
            launch();
        }
    }

    /// Takes what belongs to the inspector while picking: the pointer and Escape.
    pub(crate) fn inspector_takes(&mut self, id: WindowId, event: &WindowEvent) -> bool {
        let Some(inspector) = &mut self.inspector else {
            return false;
        };
        if let WindowEvent::KeyboardInput {
            event,
            is_synthetic: false,
            ..
        } = event
            && event.state == ElementState::Pressed
        {
            let key = map_key(&event.logical_key);
            if inspector.connector.picking() && key == Some(Key::Escape) {
                inspector.connector.stop_picking();
                self.repaint_for_inspector();
                return true;
            }
        }
        if inspector.swallow
            && matches!(
                event,
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    ..
                }
            )
        {
            inspector.swallow = false;
            return true;
        }
        if !inspector.connector.picking() {
            return false;
        }
        let key = u64::from(id);
        let (tree, scale) = if let Some(w) = self.window.as_ref().filter(|w| w.id() == id) {
            (&self.tree, w.scale_factor())
        } else if let Some(w) = self.secondary_windows.iter().find(|w| w.window.id() == id) {
            (&w.tree, w.window.scale_factor())
        } else {
            return false;
        };
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let at = Point::new(position.x / scale, position.y / scale);
                if inspector.connector.point_at(key, tree, at) {
                    self.repaint_for_inspector();
                }
                true
            }
            // A finger shows what is under it, and takes that when it is lifted.
            WindowEvent::Touch(touch) => {
                let at = Point::new(touch.location.x / scale, touch.location.y / scale);
                let mut changed = inspector.connector.point_at(key, tree, at);
                if touch.phase == crate::sys::event::TouchPhase::Ended {
                    inspector.connector.take();
                    changed = true;
                }
                if changed {
                    self.repaint_for_inspector();
                }
                true
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => {
                if *button == MouseButton::Left {
                    inspector.connector.take();
                } else {
                    inspector.connector.stop_picking();
                }
                inspector.swallow = true;
                self.repaint_for_inspector();
                true
            }
            WindowEvent::MouseWheel { .. } => false,
            _ => false,
        }
    }
}
