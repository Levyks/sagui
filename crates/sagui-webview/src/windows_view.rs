//! The WebView2 side of the slot, through wry.

use super::WebViewError;
use super::page::{Backend, Command, Handlers, Loaded, Start, opens_outside};
use sagui_core::color::Color;
use sagui_core::geometry::Rect;
use sagui_core::tree::{NativeEvents, NativeFocus, NativePlacement, NativeView};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOVE_FOCUS_REASON, COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_WEB_ERROR_STATUS,
    COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED, CreateCoreWebView2EnvironmentWithOptions,
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Controller3, ICoreWebView2Controller4,
    ICoreWebView2Environment,
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    FocusChangedEventHandler, MoveFocusRequestedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, ProcessFailedEventHandler,
    SourceChangedEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetParent, HWND_MESSAGE, IsChild, SW_SHOWNORMAL,
};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

/// A rectangle in physical pixels, relative to some origin.
#[derive(Clone, Copy, PartialEq)]
struct Px {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Px {
    fn rect(self) -> wry::Rect {
        wry::Rect {
            position: PhysicalPosition::new(self.x0, self.y0).into(),
            size: PhysicalSize::new(self.x1 - self.x0, self.y1 - self.y0).into(),
        }
    }
}

fn px(r: Rect, scale: f64) -> Px {
    let at = |v: f64| (v * scale).round() as i32;
    Px {
        x0: at(r.x0),
        y0: at(r.y0),
        x1: at(r.x1),
        y1: at(r.y1),
    }
}

/// A controller that exists only to have the browser process running, which is
/// the slow part of making a view and the one that can be done without waiting.
struct Warm {
    window: HWND,
    controller: Option<ICoreWebView2Controller>,
}

impl Drop for Warm {
    fn drop(&mut self) {
        // SAFETY: the controller and the hidden window made for it, both of this
        // thread.
        unsafe {
            if let Some(controller) = self.controller.take() {
                let _ = controller.Close();
            }
            DestroyWindow(self.window);
        }
    }
}

/// What the engine's callbacks leave for the next `place`.
#[derive(Default)]
struct Arrived {
    environment: Option<ICoreWebView2Environment>,
    warm: bool,
    error: Option<WebViewError>,
    /// The view is gone: whatever still arrives is closed at once.
    dropped: bool,
}

struct Built {
    view: wry::WebView,
    webview: ICoreWebView2,
    /// The next navigation is the app's.
    by_app: Rc<Cell<bool>>,
    /// The first page is up, so commands can be run in it.
    loaded: Rc<Cell<bool>>,
    controller: ICoreWebView2Controller,
    hwnd: HWND,
    bounds: Option<Px>,
    /// The visible part and its holes, relative to the view.
    shape: Option<(Px, Vec<(Px, i32)>)>,
    scale: f64,
    visible: bool,
    input: bool,
}

struct Live {
    window: Arc<sagui_winit::sys::window::Window>,
    events: NativeEvents,
    handlers: Rc<Handlers>,
    background: Color,
    source: Loaded,
    /// Waiting for a page to run them in.
    pending: Vec<Command>,
    arrived: Rc<RefCell<Arrived>>,
    warm: Rc<RefCell<Warm>>,
    built: Option<Built>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.arrived.borrow_mut().dropped = true;
    }
}

fn engine(e: impl std::fmt::Display) -> WebViewError {
    WebViewError::Engine(e.to_string())
}

fn default_data_folder() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let exe = std::env::current_exe().ok()?;
    Some(
        std::path::PathBuf::from(base)
            .join(exe.file_stem()?)
            .join("WebView2"),
    )
}

/// Asks for the environment and returns at once; the rest follows in `place`.
pub(crate) fn start(start: Start<'_>) -> Result<Box<dyn Backend>, WebViewError> {
    let window = start
        .host
        .downcast_ref::<Arc<sagui_winit::sys::window::Window>>()
        .ok_or(WebViewError::Unsupported)?
        .clone();
    super::runtime_version()?;
    let folder = start
        .data_folder
        .or_else(default_data_folder)
        .map(|path| HSTRING::from(path.as_os_str()))
        .unwrap_or_default();
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    // SAFETY: a system class and a message-only parent; no pointers are kept.
    let hidden = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    let warm = Rc::new(RefCell::new(Warm {
        window: hidden,
        controller: None,
    }));
    let arrived = Rc::new(RefCell::new(Arrived::default()));
    let (state, keep, wake) = (arrived.clone(), warm.clone(), start.events.clone());
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |result, environment| {
            if state.borrow().dropped {
                return Ok(());
            }
            let environment = result.and_then(|()| {
                environment.ok_or_else(|| {
                    windows::core::Error::from(windows::Win32::Foundation::E_POINTER)
                })
            });
            let started = environment.and_then(|environment| {
                state.borrow_mut().environment = Some(environment.clone());
                let (state, keep, wake) = (state.clone(), keep.clone(), wake.clone());
                let parent = windows::Win32::Foundation::HWND(keep.borrow().window.cast());
                let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |result, controller| {
                        let dropped = state.borrow().dropped;
                        match (result, controller) {
                            (_, Some(controller)) if dropped => {
                                // SAFETY: the controller just handed to us.
                                unsafe { controller.Close()? };
                            }
                            (Ok(()), Some(controller)) => {
                                keep.borrow_mut().controller = Some(controller);
                                state.borrow_mut().warm = true;
                            }
                            (result, _) => {
                                state.borrow_mut().error = result
                                    .err()
                                    .map(engine)
                                    .or(Some(WebViewError::Engine("no controller".to_owned())));
                            }
                        }
                        wake.changed();
                        Ok(())
                    },
                ));
                // SAFETY: a COM call on the environment's thread.
                unsafe { environment.CreateCoreWebView2Controller(parent, &done) }
            });
            if let Err(error) = started {
                state.borrow_mut().error = Some(engine(error));
                wake.changed();
            }
            Ok(())
        },
    ));
    // SAFETY: the strings and the handler live through the call.
    unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, None, &handler) }
        .map_err(engine)?;
    Ok(Box::new(Live {
        window,
        events: start.events,
        handlers: start.handlers,
        background: start.placement.background,
        source: start.source,
        pending: Vec::new(),
        arrived,
        warm,
        built: None,
    }))
}

impl Live {
    fn build(
        &self,
        environment: ICoreWebView2Environment,
        placement: &NativePlacement,
    ) -> Result<Built, WebViewError> {
        let bg = self.background;
        let at = px(placement.bounds, placement.scale);
        let mut builder = WebViewBuilder::new()
            .with_environment(environment)
            .with_focused(false)
            .with_visible(false)
            .with_bounds(at.rect())
            .with_background_color((bg.r, bg.g, bg.b, 255))
            .with_devtools(cfg!(debug_assertions))
            .with_browser_extensions_enabled(false);
        let listens = self.handlers.message.is_some();
        if listens {
            builder = builder.with_initialization_script(
                "Object.defineProperty(window, 'ipc', { value: Object.freeze({ \
                 postMessage: s => window.chrome.webview.postMessage(s) }) });",
            );
        }
        let view = builder.build_as_child(&*self.window).map_err(engine)?;
        let controller = view.controller();
        let webview = view.webview();
        let hwnd = view.hwnd().0 as HWND;
        let by_app = Rc::new(Cell::new(false));
        let loaded = Rc::new(Cell::new(false));
        // SAFETY: COM calls on the thread that made the controller; the handlers
        // live as long as it does.
        unsafe {
            self.listen_focus(&controller)?;
            self.listen_pages(&webview, &by_app, &loaded)?;
            webview
                .Settings()
                .and_then(|s| s.SetIsWebMessageEnabled(listens))
                .map_err(engine)?;
            // A file dropped on the page would become the page.
            if let Ok(controller) = controller.cast::<ICoreWebView2Controller4>() {
                let _ = controller.SetAllowExternalDrop(false);
            }
            // The page is drawn at the scale of the tree around it.
            if let Ok(controller) = controller.cast::<ICoreWebView2Controller3>() {
                let _ = controller.SetShouldDetectMonitorScaleChanges(false);
                let _ = controller.SetRasterizationScale(placement.scale);
            }
        }
        let mut built = Built {
            view,
            webview,
            by_app,
            loaded,
            controller,
            hwnd,
            bounds: Some(at),
            shape: None,
            scale: placement.scale,
            visible: false,
            input: true,
        };
        built.load(&self.source)?;
        Ok(built)
    }

    /// # Safety
    /// On the controller's thread.
    unsafe fn listen_focus(
        &self,
        controller: &ICoreWebView2Controller,
    ) -> Result<(), WebViewError> {
        let (focus, leave) = (self.events.clone(), self.events.clone());
        let mut token = 0;
        // SAFETY: as the caller's.
        unsafe {
            controller
                .add_GotFocus(
                    &FocusChangedEventHandler::create(Box::new(move |_, _| {
                        focus.focused();
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(engine)?;
            controller
                .add_MoveFocusRequested(
                    &MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args {
                            let mut reason = COREWEBVIEW2_MOVE_FOCUS_REASON::default();
                            args.Reason(&mut reason)?;
                            args.SetHandled(true)?;
                            leave.leave(reason == COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS);
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(engine)?;
        }
        Ok(())
    }

    /// # Safety
    /// On the view's thread.
    unsafe fn listen_pages(
        &self,
        webview: &ICoreWebView2,
        by_app: &Rc<Cell<bool>>,
        loaded: &Rc<Cell<bool>>,
    ) -> Result<(), WebViewError> {
        let mut token = 0;
        // Set when `on_navigate` stops a redirect of the first page.
        let refused = Rc::new(Cell::new(false));
        let (handlers, asked, stopped) = (self.handlers.clone(), by_app.clone(), refused.clone());
        let starting = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut url = PWSTR::null();
            let mut redirect = BOOL::default();
            // SAFETY: the event's own arguments; the string is ours to free.
            unsafe {
                args.Uri(&mut url)?;
                args.IsRedirected(&mut redirect)?;
            }
            let url = take_pwstr(url);
            let by_app = !redirect.as_bool() && asked.replace(false);
            if !handlers.allows(&url, by_app) {
                stopped.set(true);
                // SAFETY: as above.
                unsafe { args.SetCancel(true)? };
            }
            Ok(())
        }));
        // The first load decides whether there is a page to show. Later failures
        // are the engine's own error pages.
        let (handlers, events, loaded) =
            (self.handlers.clone(), self.events.clone(), loaded.clone());
        let mut first = true;
        let completed = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut success = BOOL::default();
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
            // SAFETY: the event's own arguments.
            unsafe {
                args.IsSuccess(&mut success)?;
                args.WebErrorStatus(&mut status)?;
            }
            let cancelled = status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
            // Cancelled by the next navigation, unless `on_navigate` did it.
            if !first || (cancelled && !refused.get()) {
                return Ok(());
            }
            first = false;
            if success.as_bool() {
                loaded.set(true);
                events.ready();
            } else {
                let why = if refused.get() {
                    "on_navigate refused a redirect".to_owned()
                } else {
                    format!("{status:?}")
                };
                handlers.fail(&WebViewError::Load(why), &events);
            }
            Ok(())
        }));
        let handlers = self.handlers.clone();
        let message = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let (mut url, mut text) = (PWSTR::null(), PWSTR::null());
            // SAFETY: the event's own arguments; the strings are ours to free.
            // Only texts are messages, anything else is dropped.
            unsafe {
                args.Source(&mut url)?;
                let url = take_pwstr(url);
                if args.TryGetWebMessageAsString(&mut text).is_ok() {
                    handlers.deliver(take_pwstr(text), url);
                }
            }
            Ok(())
        }));
        let window = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut url = PWSTR::null();
            let mut clicked = BOOL::default();
            // SAFETY: the event's own arguments; the string is ours to free.
            unsafe {
                args.SetHandled(true)?;
                args.IsUserInitiated(&mut clicked)?;
                args.Uri(&mut url)?;
            }
            let url = take_pwstr(url);
            if clicked.as_bool() && opens_outside(&url) {
                open_in_system(url);
            }
            Ok(())
        }));
        let (handlers, events) = (self.handlers.clone(), self.events.clone());
        let crashed = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: the event's own arguments.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            // The others leave the page up, or come back by themselves.
            let what = match kind {
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => "browser",
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => "renderer",
                _ => return Ok(()),
            };
            let why = format!("the {what} process ended");
            handlers.fail(&WebViewError::Crashed(why), &events);
            Ok(())
        }));
        // A move within the page starts no navigation, so the mark for it is
        // taken back here. For a new page this comes after the question.
        let moved = by_app.clone();
        let source = SourceChangedEventHandler::create(Box::new(move |_, _| {
            moved.set(false);
            Ok(())
        }));
        // SAFETY: as the caller's.
        unsafe {
            webview
                .add_NavigationStarting(&starting, &mut token)
                .and_then(|()| webview.add_NavigationCompleted(&completed, &mut token))
                .and_then(|()| webview.add_SourceChanged(&source, &mut token))
                .and_then(|()| webview.add_WebMessageReceived(&message, &mut token))
                .and_then(|()| webview.add_NewWindowRequested(&window, &mut token))
                .and_then(|()| webview.add_ProcessFailed(&crashed, &mut token))
                .map_err(engine)
        }
    }

    /// Makes the view once the engine is running, and reports what went wrong.
    fn advance(&mut self, placement: &NativePlacement) {
        if self.built.is_some() {
            return;
        }
        let mut arrived = self.arrived.borrow_mut();
        let ready = arrived.warm.then(|| arrived.environment.take()).flatten();
        let mut error = arrived.error.take();
        drop(arrived);
        if let Some(environment) = ready {
            match self.build(environment, placement) {
                Ok(built) => self.built = Some(built),
                Err(e) => error = Some(e),
            }
            // The view keeps the browser process running from here on.
            if let Some(controller) = self.warm.borrow_mut().controller.take() {
                // SAFETY: the warm-up controller, of this thread.
                let _ = unsafe { controller.Close() };
            }
        }
        if let Some(error) = error {
            self.handlers.fail(&error, &self.events);
        }
    }
}

/// Off the engine's callback, where the shell must not run a message loop.
pub(crate) fn open_in_system(url: String) {
    std::thread::spawn(move || {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, url) = (wide("open"), wide(&url));
        // SAFETY: two strings that end in a zero and live through the call.
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
    });
}

impl Built {
    fn load(&mut self, source: &Loaded) -> Result<(), WebViewError> {
        self.by_app.set(true);
        let asked = if source.html {
            self.view.load_html(&source.text)
        } else {
            self.view.load_url(&source.text)
        };
        asked.map_err(|e| {
            self.by_app.set(false);
            WebViewError::Load(e.to_string())
        })
    }

    fn run(&mut self, command: Command) {
        let (mut can, webview) = (BOOL::default(), &self.webview);
        // SAFETY: COM calls on the view's thread. A failure leaves the page as
        // it is.
        let _ = unsafe {
            match command {
                Command::Reload => {
                    self.by_app.set(true);
                    webview.Reload()
                }
                Command::Back if webview.CanGoBack(&mut can).is_ok() && can.as_bool() => {
                    self.by_app.set(true);
                    webview.GoBack()
                }
                Command::Forward if webview.CanGoForward(&mut can).is_ok() && can.as_bool() => {
                    self.by_app.set(true);
                    webview.GoForward()
                }
                Command::Run(script) => {
                    let _ = self.view.evaluate_script(&script);
                    Ok(())
                }
                _ => Ok(()),
            }
        };
    }

    fn has_focus(&self) -> bool {
        // SAFETY: both take any handle, also a null one.
        unsafe {
            let focus = GetFocus();
            focus == self.hwnd || IsChild(self.hwnd, focus) != 0
        }
    }

    fn release_focus(&self) {
        if self.has_focus() {
            // SAFETY: the parent of the view's live container window.
            unsafe { SetFocus(GetParent(self.hwnd)) };
        }
    }

    fn place(&mut self, p: &NativePlacement) {
        let bounds = px(p.bounds, p.scale);
        let relative = |r: Rect| {
            let r = px(r, p.scale);
            Px {
                x0: r.x0 - bounds.x0,
                y0: r.y0 - bounds.y0,
                x1: r.x1 - bounds.x0,
                y1: r.y1 - bounds.y0,
            }
        };
        if self.scale != p.scale {
            self.scale = p.scale;
            if let Ok(controller) = self.controller.cast::<ICoreWebView2Controller3>() {
                // SAFETY: a COM call on the controller's thread.
                let _ = unsafe { controller.SetRasterizationScale(p.scale) };
            }
        }
        // The shape first: it is what keeps the view off the rest of the window.
        let holes: Vec<(Px, i32)> = p
            .holes
            .iter()
            .map(|h| (relative(h.rect), (h.corner_radius * p.scale).round() as i32))
            .collect();
        let shape = (relative(p.clip), holes);
        if p.visible && self.shape.as_ref() != Some(&shape) {
            set_shape(self.hwnd, &shape.0, &shape.1);
            self.shape = Some(shape);
        }
        if p.visible && self.bounds != Some(bounds) {
            let _ = self.view.set_bounds(bounds.rect());
            self.bounds = Some(bounds);
        }
        if self.input != p.input {
            self.input = p.input;
            if !p.input {
                self.release_focus();
            }
            // A disabled child window passes its mouse input to its parent, so the
            // press that closes a popup reaches the tree like any other.
            // SAFETY: the view's live container window.
            unsafe { EnableWindow(self.hwnd, i32::from(p.input)) };
        }
        if self.visible != p.visible {
            self.visible = p.visible;
            if !p.visible {
                self.release_focus();
            }
            let _ = self.view.set_visible(p.visible);
        }
    }
}

impl NativeView for Live {
    fn place(&mut self, placement: &NativePlacement) {
        self.advance(placement);
        if let Some(built) = &mut self.built {
            if built.loaded.get() {
                for command in std::mem::take(&mut self.pending) {
                    built.run(command);
                }
            }
            built.place(placement);
        }
    }

    fn take_focus(&mut self, how: NativeFocus) {
        let Some(built) = &self.built else { return };
        // handles every NativeFocus
        let reason = match how {
            NativeFocus::First => COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
            NativeFocus::Last => COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
            NativeFocus::Restore => COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
            _ => COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
        };
        // SAFETY: a COM call on the controller's thread.
        unsafe {
            let _ = built.controller.MoveFocus(reason);
        }
    }

    fn release_focus(&mut self) {
        if let Some(built) = &self.built {
            built.release_focus();
        }
    }
}

/// Cuts the window down to `clip` without `holes`, all relative to it.
fn set_shape(hwnd: HWND, clip: &Px, holes: &[(Px, i32)]) {
    // SAFETY: regions are made and combined here; `SetWindowRgn` takes ownership
    // of the one it is given, and the others are deleted.
    unsafe {
        let shape = CreateRectRgn(clip.x0, clip.y0, clip.x1, clip.y1);
        for &(r, radius) in holes {
            let hole = if radius > 0 {
                // The region excludes its right and bottom edges.
                CreateRoundRectRgn(r.x0, r.y0, r.x1 + 1, r.y1 + 1, radius * 2, radius * 2)
            } else {
                CreateRectRgn(r.x0, r.y0, r.x1, r.y1)
            };
            CombineRgn(shape, shape, hole, RGN_DIFF);
            DeleteObject(hole);
        }
        SetWindowRgn(hwnd, shape, 1);
    }
}

impl Backend for Live {
    fn apply(&mut self, command: Command) {
        match command {
            Command::Load(source) => {
                self.source = source;
                if let Some(built) = &mut self.built
                    && let Err(error) = built.load(&self.source)
                {
                    self.handlers.report(&error);
                }
            }
            other => self.pending.push(other),
        }
    }
}
