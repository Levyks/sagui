//! The canvas as a window.

use super::dom::{self, Listener};
use super::dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Position, Size};
use super::error::OsError;
use super::event::WindowEvent;
use super::event_loop::tell;
use super::page::Page;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::js_sys::{Array, Reflect, global};
use web_sys::{
    Event, HtmlCanvasElement, IntersectionObserver, IntersectionObserverEntry, MediaQueryList,
    ResizeObserver, ResizeObserverBoxOptions, ResizeObserverEntry, ResizeObserverOptions,
    ResizeObserverSize,
};

pub use crate::sys::names::{
    CursorIcon, Fullscreen, Icon, ResizeDirection, Theme, WindowAttributes, WindowLevel,
};

/// An application has one window here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId;

impl From<WindowId> for u64 {
    fn from(_: WindowId) -> Self {
        1
    }
}

/// A page is not told of any.
#[derive(Debug, Clone, PartialEq)]
pub enum MonitorHandle {}

impl MonitorHandle {
    pub fn position(&self) -> PhysicalPosition<i32> {
        match *self {}
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        match *self {}
    }
}

pub(super) fn dark_query() -> Option<MediaQueryList> {
    let window = web_sys::window()?;
    window.match_media("(prefers-color-scheme: dark)").ok()?
}

pub(super) fn theme(dark: &MediaQueryList) -> Theme {
    if dark.matches() {
        Theme::Dark
    } else {
        Theme::Light
    }
}

fn css_cursor(icon: CursorIcon) -> &'static str {
    match icon {
        CursorIcon::Default => "",
        CursorIcon::Pointer => "pointer",
        CursorIcon::Text => "text",
        CursorIcon::Crosshair => "crosshair",
        CursorIcon::Move => "move",
        CursorIcon::NotAllowed => "not-allowed",
        CursorIcon::Wait => "wait",
        CursorIcon::Progress => "progress",
        CursorIcon::NsResize => "ns-resize",
        CursorIcon::EwResize => "ew-resize",
        CursorIcon::NeswResize => "nesw-resize",
        CursorIcon::NwseResize => "nwse-resize",
        CursorIcon::Grab => "grab",
        CursorIcon::Grabbing => "grabbing",
    }
}

/// What is known of how the canvas shows.
struct Shown {
    canvas: HtmlCanvasElement,
    browser: web_sys::Window,
    /// The size in pixels of the screen, from browsers that tell.
    pixels: Cell<(f64, f64)>,
    told: Cell<PhysicalSize<u32>>,
    /// Some of the canvas is in view.
    in_view: Cell<bool>,
    occluded: Cell<bool>,
    /// The frame that was asked for.
    frame: Cell<Option<i32>>,
    /// Hears when the scale is no longer what it was.
    scale: RefCell<Option<Listener>>,
}

impl Shown {
    fn size(&self) -> PhysicalSize<u32> {
        let scale = self.browser.device_pixel_ratio();
        let (width, height) = (self.canvas.client_width(), self.canvas.client_height());
        let css = LogicalSize::new(f64::from(width), f64::from(height));
        let css: PhysicalSize<f64> = css.to_physical(scale);
        // CSS pixels are given whole, and those of the screen as they are. Some
        // browsers tell CSS pixels there too, whatever the scale.
        let (width, height) = self.pixels.get();
        let near = |a: f64, b: f64| (a - b).abs() < scale + 1.0;
        if near(width, css.width) && near(height, css.height) {
            PhysicalSize::new(width as u32, height as u32)
        } else {
            css.cast()
        }
    }

    fn resized(&self) {
        let size = self.size();
        if self.told.replace(size) != size {
            tell(WindowEvent::Resized(size));
        }
    }

    fn look(&self) {
        let hidden = self.browser.document().is_some_and(|d| d.hidden());
        let occluded = hidden || !self.in_view.get();
        if self.occluded.replace(occluded) != occluded {
            tell(WindowEvent::Occluded(occluded));
        }
    }

    /// Waits for a scale other than the one of now.
    fn watch_scale(self: &Rc<Self>) {
        let scale = self.browser.device_pixel_ratio();
        // The second is for Safari before 16.
        let query = format!("(resolution:{scale}dppx),(-webkit-device-pixel-ratio:{scale})");
        let this = self.clone();
        let heard = self
            .browser
            .match_media(&query)
            .ok()
            .flatten()
            .map(|query| {
                Listener::new(&query, "change", false, move |_| {
                    this.watch_scale();
                    this.told.set(this.size());
                    tell(WindowEvent::ScaleFactorChanged {
                        scale_factor: this.browser.device_pixel_ratio(),
                    });
                })
            });
        self.scale.replace(heard);
    }
}

/// Whether the browser tells the size of an element in pixels of the screen. Safari
/// does not, and refuses to be asked.
fn tells_pixels() -> bool {
    Reflect::get(&global(), &"ResizeObserverEntry".into())
        .and_then(|entry| Reflect::get(&entry, &"prototype".into()))
        .and_then(|entry| Reflect::has(&entry, &"devicePixelContentBoxSize".into()))
        .unwrap_or(false)
}

type Observed = Closure<dyn FnMut(Array)>;

/// The canvas of the application. The host puts it in the page.
pub struct Window {
    shown: Rc<Shown>,
    page: Rc<Page>,
    draw: Closure<dyn FnMut()>,
    size: (ResizeObserver, Observed),
    view: (IntersectionObserver, Observed),
    _listeners: Vec<Listener>,
}

impl Window {
    pub fn default_attributes() -> WindowAttributes {
        WindowAttributes::default()
    }

    pub(super) fn new(attributes: WindowAttributes) -> Result<Self, OsError> {
        let missing = |_| OsError("the browser cannot make or watch a canvas");
        let browser = web_sys::window().ok_or(OsError("there is no page here"))?;
        let document = browser.document().ok_or(OsError("there is no page here"))?;
        let canvas = document.create_element("canvas").map_err(missing)?;
        let canvas: HtmlCanvasElement = canvas.unchecked_into();
        // For the keyboard.
        canvas.set_tab_index(0);

        let shown = Rc::new(Shown {
            canvas: canvas.clone(),
            browser,
            pixels: Cell::default(),
            told: Cell::default(),
            in_view: Cell::new(true),
            occluded: Cell::new(false),
            frame: Cell::new(None),
            scale: RefCell::default(),
        });
        shown.watch_scale();

        let this = shown.clone();
        let draw = Closure::new(move || {
            this.frame.set(None);
            tell(WindowEvent::RedrawRequested);
        });

        let exact = tells_pixels();
        let this = shown.clone();
        let sized: Observed = Closure::new(move |entries: Array| {
            if exact {
                let entry: ResizeObserverEntry = entries.get(0).unchecked_into();
                let sizes = entry.device_pixel_content_box_size();
                let size: ResizeObserverSize = sizes.get(0).unchecked_into();
                this.pixels.set((size.inline_size(), size.block_size()));
            }
            this.resized();
        });
        let size = ResizeObserver::new(sized.as_ref().unchecked_ref()).map_err(missing)?;
        if exact {
            let options = ResizeObserverOptions::new();
            options.set_box(ResizeObserverBoxOptions::DevicePixelContentBox);
            size.observe_with_options(&canvas, &options);
        } else {
            size.observe(&canvas);
        }

        let this = shown.clone();
        let seen: Observed = Closure::new(move |entries: Array| {
            let last = entries.get(entries.length() - 1);
            let last: IntersectionObserverEntry = last.unchecked_into();
            this.in_view.set(last.is_intersecting());
            this.look();
        });
        let view = IntersectionObserver::new(seen.as_ref().unchecked_ref()).map_err(missing)?;
        view.observe(&canvas);

        let page = Page::new(&canvas);
        let mut listeners = page.listen();
        let this = shown.clone();
        let look = move |_: Event| this.look();
        listeners.push(Listener::new(&document, "visibilitychange", false, look));
        if let Some(query) = dark_query() {
            let asked = query.clone();
            listeners.push(Listener::new(&query, "change", false, move |_| {
                tell(WindowEvent::ThemeChanged(theme(&asked)));
            }));
        }

        let window = Self {
            shown,
            page,
            draw,
            size: (size, sized),
            view: (view, seen),
            _listeners: listeners,
        };
        window.set_title(&attributes.title);
        if let Some(position) = attributes.position {
            window.set_outer_position(position);
        }
        Ok(window)
    }

    pub fn id(&self) -> WindowId {
        WindowId
    }

    pub fn canvas(&self) -> &HtmlCanvasElement {
        &self.shown.canvas
    }

    /// What the canvas shares with the page around it.
    pub(crate) fn page(&self) -> &Rc<Page> {
        &self.page
    }

    fn style(&self, name: &str, value: &str) {
        let _ = self.canvas().style().set_property(name, value);
    }

    /// The name that screen readers have for the canvas.
    pub fn set_title(&self, title: &str) {
        let _ = self.canvas().set_attribute("aria-label", title);
    }

    pub fn title(&self) -> String {
        self.canvas()
            .get_attribute("aria-label")
            .unwrap_or_default()
    }

    pub fn request_redraw(&self) {
        if self.shown.frame.get().is_none() {
            let draw = self.draw.as_ref().unchecked_ref();
            let frame = self.shown.browser.request_animation_frame(draw);
            self.shown.frame.set(frame.ok());
        }
    }

    pub fn scale_factor(&self) -> f64 {
        self.shown.browser.device_pixel_ratio()
    }

    /// In pixels of the screen.
    pub fn inner_size(&self) -> PhysicalSize<u32> {
        self.shown.size()
    }

    pub fn outer_size(&self) -> PhysicalSize<u32> {
        self.inner_size()
    }

    pub fn request_inner_size(&self, size: impl Into<Size>) -> Option<PhysicalSize<u32>> {
        let size: LogicalSize<f64> = size.into().to_logical(self.scale_factor());
        self.style("width", &format!("{}px", size.width));
        self.style("height", &format!("{}px", size.height));
        None
    }

    /// Takes the canvas out of the flow of the page.
    pub fn set_outer_position(&self, position: impl Into<Position>) {
        let at = position.into().to_logical::<f64>(self.scale_factor());
        self.style("position", "fixed");
        self.style("left", &format!("{}px", at.x));
        self.style("top", &format!("{}px", at.y));
    }

    pub fn set_cursor(&self, icon: CursorIcon) {
        self.style("cursor", css_cursor(icon));
    }

    pub fn focus_window(&self) {
        dom::focus(self.canvas());
    }

    pub fn has_focus(&self) -> bool {
        self.page.has_focus()
    }

    pub fn current_monitor(&self) -> Option<MonitorHandle> {
        None
    }

    pub fn primary_monitor(&self) -> Option<MonitorHandle> {
        None
    }

    // What a page does not do.

    pub fn is_maximized(&self) -> bool {
        false
    }

    pub fn is_minimized(&self) -> Option<bool> {
        None
    }

    pub fn drag_window(&self) -> Result<(), OsError> {
        Ok(())
    }

    pub fn drag_resize_window(&self, _: ResizeDirection) -> Result<(), OsError> {
        Ok(())
    }

    pub fn set_visible(&self, _: bool) {}
    pub fn set_maximized(&self, _: bool) {}
    pub fn set_minimized(&self, _: bool) {}
    pub fn set_theme(&self, _: Option<Theme>) {}
    pub fn set_ime_allowed(&self, _: bool) {}
    pub fn set_ime_cursor_area(&self, _: impl Into<Position>, _: impl Into<Size>) {}
}

impl Drop for Window {
    fn drop(&mut self) {
        self.size.0.disconnect();
        self.view.0.disconnect();
        self.shown.scale.take();
        if let Some(frame) = self.shown.frame.take() {
            let _ = self.shown.browser.cancel_animation_frame(frame);
        }
    }
}
