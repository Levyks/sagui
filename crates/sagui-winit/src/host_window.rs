//! One window with its tree: what it gets from the system, and its frames. The main
//! window, those of `Cx::open_window` and the menus of a tray icon are all this.

use crate::backend::{RenderFrameTimings, WindowRenderer};
use crate::input::{
    logical_point, map_ime, map_key, map_mouse_button, map_touch_phase, resize_cursor,
    resize_direction_at, typed_text, update_ime_area, wheel_lines,
};
use crate::sys::dpi::PhysicalSize;
use crate::sys::event::{ElementState, WindowEvent};
use crate::sys::window::{CursorIcon, ResizeDirection, Theme, Window, WindowId};
use crate::{FrameSchedule, drain_window_commands, map_cursor_type};
use sagui_core::color::Color;
use sagui_core::diagnostics::HostFrameTimings;
use sagui_core::event::{ClickTracker, Event, Modifiers, MouseButton};
use sagui_core::geometry::{Point, Rect, Size};
use sagui_core::reactive::Binding;
use sagui_core::render::{FrameError, RenderList};
use sagui_core::touch::TouchGesture;
use sagui_core::tree::UiTree;
use std::sync::Arc;
use web_time::{Duration, Instant};

pub(crate) struct HostWindow {
    /// `None` only for the main window: before it is made, and in an application that
    /// has none. Its tree is there all the same.
    pub window: Option<Arc<Window>>,
    pub renderer: Option<WindowRenderer>,
    pub tree: UiTree,
    pub title: String,
    /// What the title bar was last told: `None` leaves it to the system.
    pub title_theme: Option<Theme>,
    /// In place of the colour of the theme.
    pub background: Option<Color>,
    /// A menu of a tray icon, which is a surface over whatever is there.
    pub popup: bool,
    /// It can be resized and has no frame of the system to do it with.
    pub own_edges: bool,
    pub focused: bool,
    pub cursor_pos: Point,
    /// What the pointer was last told to look like.
    pub cursor_shown: CursorIcon,
    pub touch: TouchGesture,
    pub schedule: FrameSchedule,
    /// Whether something used the last press, key or turn of the wheel.
    pub used: bool,
    clicks: ClickTracker,
    ime_area: Option<Rect>,
    list: RenderList,
    #[cfg(feature = "a11y")]
    pub a11y_adapter: Option<crate::access::Adapter>,
}

/// How long the parts of a frame took, in microseconds.
pub(crate) struct Phases {
    pub tick: f64,
    pub layout: f64,
    pub paint: f64,
    pub a11y: f64,
    pub render: f64,
    pub renderer: RenderFrameTimings,
}

pub(crate) enum Drawn {
    /// It is not to be drawn now.
    Nothing,
    Frame(Phases),
    /// And whether the retries are used up.
    Failed(FrameError, bool),
}

/// Microseconds since `start`, which becomes now.
fn lap(start: &mut Instant) -> f64 {
    let now = Instant::now();
    let took = now.duration_since(*start).as_secs_f64() * 1e6;
    *start = now;
    took
}

/// How large the picture of a window is.
fn picture_size(window: &Window) -> PhysicalSize<u32> {
    // Some browsers expose CSS pixel extents to ResizeObserver, even
    // with fractional device scaling. Match the physical backing store
    // to the canvas's actual CSS box and the scale used by pointer input.
    #[cfg(target_arch = "wasm32")]
    {
        use crate::sys::platform::web::WindowExtWebSys;
        if let Some(canvas) = window.canvas() {
            let (width, height) = (canvas.client_width(), canvas.client_height());
            return crate::sys::dpi::LogicalSize::new(f64::from(width), f64::from(height))
                .to_physical(window.scale_factor());
        }
    }
    window.inner_size()
}

impl HostWindow {
    pub fn new(tree: UiTree, title: String) -> Self {
        Self {
            window: None,
            renderer: None,
            tree,
            title,
            title_theme: None,
            background: None,
            popup: false,
            own_edges: false,
            focused: false,
            cursor_pos: Point::ORIGIN,
            cursor_shown: CursorIcon::Default,
            touch: TouchGesture::new(),
            schedule: FrameSchedule::default(),
            used: false,
            clicks: ClickTracker::default(),
            ime_area: None,
            list: RenderList::new(),
            #[cfg(feature = "a11y")]
            a11y_adapter: None,
        }
    }

    pub fn id(&self) -> Option<WindowId> {
        self.window.as_ref().map(|window| window.id())
    }

    #[cfg(test)]
    pub fn window(&self) -> &Window {
        self.window.as_ref().unwrap()
    }

    fn scale(&self) -> f64 {
        self.window.as_ref().map_or(1.0, |w| w.scale_factor())
    }

    pub fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Asks for a frame if there is something to draw and it can be drawn.
    pub fn redraw_if_needed(&self) {
        if self.schedule.ready() && (self.tree.needs_redraw() || self.touch.is_flinging()) {
            self.request_redraw();
        }
    }

    pub fn reset(&mut self, occluded: bool) {
        self.schedule.reset(&mut self.tree, occluded);
        if !occluded {
            self.request_redraw();
        }
    }

    pub fn set_title(&mut self, title: String) {
        if title != self.title {
            self.title = title;
            if let Some(window) = &self.window {
                window.set_title(&self.title);
                // For the name of the window that screen readers have.
                window.request_redraw();
            }
        }
    }

    /// The edge under the pointer, where the window has to resize itself.
    fn edge(&self) -> Option<ResizeDirection> {
        let window = self.window.as_ref()?;
        // Not before the pointer was seen: the corner it starts at is an edge.
        if !self.own_edges || self.cursor_pos == Point::ORIGIN || window.is_maximized() {
            return None;
        }
        resize_direction_at(self.cursor_pos, window.inner_size(), window.scale_factor())
    }

    /// Gives the window the pointer its tree asks for, or that of an edge. The system
    /// is only told of a change.
    pub fn show_cursor(&mut self) {
        let Some(window) = &self.window else { return };
        let edge = self.edge().map(resize_cursor);
        let cursor = edge.unwrap_or_else(|| map_cursor_type(self.tree.active_cursor()));
        if cursor != self.cursor_shown {
            self.cursor_shown = cursor;
            window.set_cursor(cursor);
        }
    }

    /// What the tree asked of its window. Whether it is to be closed.
    pub fn obey(&mut self, maximized: Option<&Binding<bool>>) -> bool {
        drain_window_commands(&mut self.tree, self.window.as_deref(), maximized)
    }

    pub fn update_accessibility(&mut self) {
        #[cfg(feature = "a11y")]
        if let Some(adapter) = &mut self.a11y_adapter {
            adapter.update_if_active(|| self.tree.build_accessibility_update(&self.title));
        }
    }

    /// Hands the tree what the system reports.
    pub fn input(&mut self, event: &WindowEvent, modifiers: Modifiers, now: Duration) {
        #[cfg(feature = "a11y")]
        if let (Some(adapter), Some(window)) = (&mut self.a11y_adapter, &self.window) {
            adapter.process_event(window, event);
        }
        match event {
            WindowEvent::Focused(true) => {
                self.focused = true;
                if self.schedule.occluded {
                    self.reset(false);
                } else {
                    self.tree.refocus_native_view();
                    self.request_redraw();
                }
            }
            WindowEvent::Focused(false) => {
                self.focused = false;
                if self.tree.is_dragging() {
                    self.tree.cancel_drag();
                    self.request_redraw();
                }
                if self.tree.has_open_popups() {
                    self.tree.dismiss_popups();
                    self.request_redraw();
                }
            }
            WindowEvent::Occluded(value) => {
                self.tree.set_window_hidden(*value);
                self.reset(*value);
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                // Windows says nothing of a minimised window but its size.
                #[cfg(windows)]
                if let Some(window) = &self.window {
                    let hidden = window.is_minimized() == Some(true);
                    self.tree.set_window_hidden(hidden);
                }
                self.reset(false);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = logical_point(*position, self.scale());
                self.move_pointer(modifiers);
            }
            // What is dragged may do something else with another key held.
            WindowEvent::ModifiersChanged(_) if self.tree.is_dragging() => {
                self.move_pointer(modifiers);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = map_mouse_button(*button) else {
                    return;
                };
                let pos = self.cursor_pos;
                let event = if *state == ElementState::Pressed {
                    if button == MouseButton::Left
                        && let (Some(edge), Some(window)) = (self.edge(), &self.window)
                    {
                        let _ = window.drag_resize_window(edge);
                        return;
                    }
                    Event::PointerDown {
                        pos,
                        button,
                        click_count: self.clicks.press(now, pos, button, 4.0),
                        modifiers,
                    }
                } else {
                    Event::PointerUp {
                        pos,
                        button,
                        modifiers,
                    }
                };
                self.tree.dispatch_event(&event);
                self.used = self.tree.event_used();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta_x, delta_y) = wheel_lines(*delta, self.scale());
                self.tree.dispatch_event(&Event::PointerWheel {
                    pos: self.cursor_pos,
                    delta_x,
                    delta_y,
                    modifiers,
                });
                self.used = self.tree.event_used();
            }
            WindowEvent::Touch(touch) => {
                let pos = logical_point(touch.location, self.scale());
                // A hold counts from the touch, and is over when its time is, also if no
                // frame came in between.
                self.tree.tick_timers(now);
                self.touch.touch(
                    &mut self.tree,
                    map_touch_phase(touch.phase),
                    touch.id,
                    pos,
                    now,
                    modifiers,
                );
                self.tree.tick_timers(now);
            }
            WindowEvent::Ime(ime) => {
                self.tree.dispatch_event(&Event::Ime(map_ime(ime.clone())));
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let pressed = event.state == ElementState::Pressed;
                // Keys already held when the window takes the focus, such as the Tab
                // that just left a native view, are not presses made here.
                if pressed && *is_synthetic {
                    return;
                }
                self.used = false;
                if let Some(key) = map_key(&event.logical_key) {
                    self.tree.dispatch_event(&if pressed {
                        Event::KeyDown { key, modifiers }
                    } else {
                        Event::KeyUp { key, modifiers }
                    });
                    self.used = self.tree.event_used();
                }
                if pressed && let Some(text) = typed_text(event.text.as_deref(), modifiers) {
                    self.tree.dispatch_event(&Event::TextInput(text.to_owned()));
                }
            }
            // One event per file: `about_to_wait` delivers them together. A browser has
            // none of these; there `drop_zone` listens itself.
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::HoveredFile(path) => self.tree.file_hovered(path.clone()),
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::HoveredFileCancelled => {
                self.tree.files_cancelled();
                self.request_redraw();
            }
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::DroppedFile(path) => {
                self.tree.file_dropped(path.clone());
                self.request_redraw();
            }
            _ => {}
        }
    }

    fn move_pointer(&mut self, modifiers: Modifiers) {
        self.tree.dispatch_event(&Event::PointerMove {
            pos: self.cursor_pos,
            modifiers,
        });
    }

    /// Brings the tree up to `now`, the time since the start, and draws it.
    pub fn draw(
        &mut self,
        now: Duration,
        #[cfg(all(feature = "inspect", debug_assertions))] inspector: &mut Option<
            crate::inspect::Inspector,
        >,
    ) -> Drawn {
        if !self.schedule.ready() {
            return Drawn::Nothing;
        }
        let (Some(window), Some(renderer)) = (&self.window, &mut self.renderer) else {
            return Drawn::Nothing;
        };
        let size = picture_size(window);
        if size.width == 0 || size.height == 0 {
            return Drawn::Nothing;
        }
        let scale = window.scale_factor();
        let tree = &mut self.tree;

        let mut start = Instant::now();
        self.touch.tick(tree, now);
        let moves = tree.tick_animations(now) || self.touch.is_flinging();
        let tick = lap(&mut start);

        if renderer.take_stale() {
            tree.invalidate_all_layout();
            tree.invalidate_all_paint();
        }
        tree.set_dpi_scale(scale);
        tree.layout(Size::new(
            f64::from(size.width) / scale,
            f64::from(size.height) / scale,
        ));
        let layout = lap(&mut start);

        tree.paint(&mut self.list);
        #[cfg(all(feature = "inspect", debug_assertions))]
        crate::WinitAppHandler::inspector_marks(
            inspector,
            window.id().into(),
            tree,
            &mut self.list,
        );
        update_ime_area(window, tree, &mut self.ime_area);
        // Native views move before the frame is presented, so that the frame is
        // clipped around where they are now.
        tree.sync_native_views(window);
        let paint = lap(&mut start);
        let damage = tree.pending_damage();

        self.update_accessibility();
        let a11y = lap(&mut start);

        let tree = &mut self.tree;
        let colors = &tree.theme().colors;
        let own = if self.popup {
            colors.surface
        } else {
            colors.window
        };
        let clear = self.background.unwrap_or(own);
        let Some(renderer) = &mut self.renderer else {
            return Drawn::Nothing;
        };
        renderer.set_language_tag(tree.language_tag());
        let mut timings = RenderFrameTimings::default();
        if let Err(error) = renderer.render_frame(
            size.width,
            size.height,
            scale,
            clear,
            damage,
            &self.list,
            Some(&mut timings),
        ) {
            let gave_up = self.schedule.failed(&error, tree);
            return Drawn::Failed(error, gave_up);
        }
        // At once while widgets or a fling move.
        let wait = moves.then_some(Duration::ZERO);
        self.schedule
            .presented(wait.or_else(|| tree.next_frame_in()));
        tree.take_dirty_region();
        let render = lap(&mut start);
        tree.finish_frame(HostFrameTimings {
            tick_ms: tick / 1000.0,
            render_ms: render / 1000.0,
            rasterize_ms: timings.rasterize_us / 1000.0,
            present_ms: timings.present_us / 1000.0,
        });
        Drawn::Frame(Phases {
            tick,
            layout,
            paint,
            a11y,
            render,
            renderer: timings,
        })
    }
}
