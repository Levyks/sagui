//! The WebView2 side of the slot, through wry.

use super::{Page, Source, WebViewError};
use sagui_core::geometry::Rect;
use sagui_core::tree::{NativeContent, NativeEvents, NativeFocus, NativePlacement, NativeView};
use std::any::Any;
use std::sync::Arc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOVE_FOCUS_REASON, COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    ICoreWebView2Controller,
};
use webview2_com::{FocusChangedEventHandler, MoveFocusRequestedEventHandler};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetParent, IsChild};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{WebContext, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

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

struct Live {
    view: wry::WebView,
    controller: ICoreWebView2Controller,
    hwnd: HWND,
    bounds: Option<Px>,
    /// The visible part and its holes, relative to the view.
    shape: Option<(Px, Vec<(Px, i32)>)>,
    visible: bool,
    input: bool,
    // Dropped after the view that uses it.
    _context: WebContext,
}

impl NativeContent for Page {
    fn attach(
        &self,
        host: &dyn Any,
        events: NativeEvents,
        placement: &NativePlacement,
    ) -> Result<Box<dyn NativeView>, String> {
        match self.create(host, events, placement) {
            Ok(live) => Ok(Box::new(live)),
            Err(error) => {
                if let Some(f) = &self.error {
                    f(&error);
                }
                Err(error.to_string())
            }
        }
    }
}

fn default_data_directory() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let exe = std::env::current_exe().ok()?;
    Some(
        std::path::PathBuf::from(base)
            .join(exe.file_stem()?)
            .join("WebView2"),
    )
}

impl Page {
    fn create(
        &self,
        host: &dyn Any,
        events: NativeEvents,
        placement: &NativePlacement,
    ) -> Result<Live, WebViewError> {
        let window = host
            .downcast_ref::<Arc<winit::window::Window>>()
            .ok_or(WebViewError::Unsupported)?;
        let engine = |e: &dyn std::fmt::Display| WebViewError::Engine(e.to_string());
        // Creating the view waits for the engine; say so plainly when it is absent
        // rather than let a half-made child window stay behind.
        super::runtime_version()?;
        let mut context =
            WebContext::new(self.data_directory.clone().or_else(default_data_directory));
        let bg = placement.background;
        let at = px(placement.bounds, placement.scale);
        let mut builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_focused(false)
            .with_visible(false)
            .with_bounds(at.rect())
            .with_background_color((bg.r, bg.g, bg.b, 255))
            .with_browser_extensions_enabled(false);
        builder = match &self.source {
            Source::Url(url) => builder.with_url(url),
            Source::Html(html) => builder.with_html(html),
        };
        if let Some(allow) = self.navigate.clone() {
            builder = builder.with_navigation_handler(move |url| allow(&url));
        }
        if let Some(message) = self.message.clone() {
            builder = builder.with_ipc_handler(move |request| message(request.body()));
        }
        let view = builder.build_as_child(&**window).map_err(|e| engine(&e))?;
        let controller = view.controller();
        let hwnd = view.hwnd().0 as HWND;
        let focus = events.clone();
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
                .map_err(|e| engine(&e))?;
            controller
                .add_MoveFocusRequested(
                    &MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args {
                            let mut reason = COREWEBVIEW2_MOVE_FOCUS_REASON::default();
                            args.Reason(&mut reason)?;
                            args.SetHandled(true)?;
                            events.leave(reason == COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS);
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| engine(&e))?;
        }
        Ok(Live {
            view,
            controller,
            hwnd,
            bounds: None,
            shape: None,
            visible: false,
            input: true,
            _context: context,
        })
    }
}

impl Live {
    fn has_focus(&self) -> bool {
        // SAFETY: both take any handle, also a null one.
        unsafe {
            let focus = GetFocus();
            focus == self.hwnd || IsChild(self.hwnd, focus) != 0
        }
    }
}

impl NativeView for Live {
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

    fn take_focus(&mut self, how: NativeFocus) {
        let reason = match how {
            NativeFocus::First => COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
            NativeFocus::Last => COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
            NativeFocus::Restore => COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
        };
        // SAFETY: a COM call on the controller's thread.
        unsafe {
            let _ = self.controller.MoveFocus(reason);
        }
    }

    fn release_focus(&mut self) {
        if self.has_focus() {
            // SAFETY: the parent of the view's live container window.
            unsafe { SetFocus(GetParent(self.hwnd)) };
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
