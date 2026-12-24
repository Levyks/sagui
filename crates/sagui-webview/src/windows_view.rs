//! The WebView2 side of the slot, through wry.

use super::{Page, Source, WebViewError};
use sagui_core::color::Color;
use sagui_core::geometry::Rect;
use sagui_core::tree::{NativeContent, NativeEvents, NativeFocus, NativePlacement, NativeView};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOVE_FOCUS_REASON, COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    COREWEBVIEW2_WEB_ERROR_STATUS, COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Controller, ICoreWebView2Controller3,
    ICoreWebView2Environment,
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    FocusChangedEventHandler, MoveFocusRequestedEventHandler, NavigationCompletedEventHandler,
};
use windows::core::{HSTRING, Interface, PCWSTR};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetParent, HWND_MESSAGE, IsChild,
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
    page: Page,
    window: Arc<winit::window::Window>,
    events: NativeEvents,
    background: Color,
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

impl NativeContent for Page {
    fn attach(
        &self,
        host: &dyn Any,
        events: NativeEvents,
        placement: &NativePlacement,
    ) -> Result<Box<dyn NativeView>, String> {
        match self.start(host, events, placement) {
            Ok(live) => Ok(Box::new(live)),
            Err(error) => {
                self.report(&error);
                Err(error.to_string())
            }
        }
    }
}

impl Page {
    fn report(&self, error: &WebViewError) {
        if let Some(f) = &self.error {
            f(error);
        }
    }

    /// Asks for the environment and returns at once; the rest follows in `place`.
    fn start(
        &self,
        host: &dyn Any,
        events: NativeEvents,
        placement: &NativePlacement,
    ) -> Result<Live, WebViewError> {
        let window = host
            .downcast_ref::<Arc<winit::window::Window>>()
            .ok_or(WebViewError::Unsupported)?
            .clone();
        super::runtime_version()?;
        let folder = self
            .data_folder
            .clone()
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
        let (state, keep, wake) = (arrived.clone(), warm.clone(), events.clone());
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
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, None, &handler)
        }
        .map_err(engine)?;
        Ok(Live {
            page: self.clone(),
            window,
            events,
            background: placement.background,
            arrived,
            warm,
            built: None,
        })
    }
}

impl Live {
    fn build(
        &self,
        environment: ICoreWebView2Environment,
        placement: &NativePlacement,
    ) -> Result<Built, WebViewError> {
        let page = &self.page;
        let bg = self.background;
        let at = px(placement.bounds, placement.scale);
        let mut builder = WebViewBuilder::new()
            .with_environment(environment)
            .with_focused(false)
            .with_visible(false)
            .with_bounds(at.rect())
            .with_background_color((bg.r, bg.g, bg.b, 255))
            .with_browser_extensions_enabled(false);
        if let Some(allow) = page.navigate.clone() {
            builder = builder.with_navigation_handler(move |url| allow(&url));
        }
        if let Some(message) = page.message.clone() {
            builder = builder.with_ipc_handler(move |request| message(request.body()));
        }
        let view = builder.build_as_child(&*self.window).map_err(engine)?;
        let controller = view.controller();
        let hwnd = view.hwnd().0 as HWND;
        let (focus, leave, loaded) = (
            self.events.clone(),
            self.events.clone(),
            self.events.clone(),
        );
        let error = page.error.clone();
        let mut first = true;
        let mut token = 0;
        // SAFETY: COM calls on the thread that made the controller; the handlers
        // live as long as it does.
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
            // The first load decides whether there is a page to show. Later
            // failures are the engine's own error pages.
            view.webview()
                .add_NavigationCompleted(
                    &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut success = windows::core::BOOL::default();
                        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                        args.IsSuccess(&mut success)?;
                        args.WebErrorStatus(&mut status)?;
                        // Stopped by `on_navigate`, or by the next navigation.
                        if !first || status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                            return Ok(());
                        }
                        first = false;
                        if success.as_bool() {
                            loaded.ready();
                        } else {
                            if let Some(f) = &error {
                                f(&WebViewError::Load(format!("{status:?}")));
                            }
                            loaded.failed();
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(engine)?;
            // The page is drawn at the scale of the tree around it.
            if let Ok(controller) = controller.cast::<ICoreWebView2Controller3>() {
                let _ = controller.SetShouldDetectMonitorScaleChanges(false);
                let _ = controller.SetRasterizationScale(placement.scale);
            }
        }
        match &page.source {
            Source::Url(url) => view.load_url(url),
            Source::Html(html) => view.load_html(html),
        }
        .map_err(|e| WebViewError::Load(e.to_string()))?;
        Ok(Built {
            view,
            controller,
            hwnd,
            bounds: Some(at),
            shape: None,
            scale: placement.scale,
            visible: false,
            input: true,
        })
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
            self.page.report(&error);
            self.events.failed();
        }
    }
}

impl Built {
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
            built.place(placement);
        }
    }

    fn take_focus(&mut self, how: NativeFocus) {
        let Some(built) = &self.built else { return };
        let reason = match how {
            NativeFocus::First => COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
            NativeFocus::Last => COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
            NativeFocus::Restore => COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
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
