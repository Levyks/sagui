//! Secondary top-level window lifecycle, rendering, and event dispatch (`Cx::open_window`).

use crate::backend::WindowRenderer;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
use crate::extra::Moment;
#[cfg(not(target_arch = "wasm32"))]
use crate::input::OsClipboard;
use crate::input::{
    logical_point, map_ime, map_key, map_mouse_button, map_touch_phase, typed_text,
    update_ime_area, wheel_lines,
};
use crate::recovery::Slot;
use crate::{FrameSchedule, WinitAppHandler, drain_window_commands};
use sagui_core::event::{ClickTracker, Event};
use sagui_core::geometry::{Point, Rect, Size};
use sagui_core::render::RenderList;
use sagui_core::touch::TouchGesture;
use sagui_core::tree::{NewWindowRequest, UiTree};
use std::sync::Arc;
use web_time::Instant;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Icon, Window};

/// Once, however often it is asked.
#[cfg(target_arch = "wasm32")]
fn warn_one_window() {
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        let text = "sagui: an application in a browser has one window; use a dialog instead";
        web_sys::console::warn_1(&text.into());
    }
}

pub(crate) struct SecondaryWindow {
    pub(crate) window: Arc<Window>,
    pub(crate) renderer: WindowRenderer,
    pub(crate) tree: UiTree,
    /// What the title bar was last told, when not following the OS.
    pub(crate) title_theme: Option<winit::window::Theme>,
    pub(crate) render_list: RenderList,
    pub(crate) cursor_pos: Point,
    /// What the pointer was last told to look like.
    pub(crate) cursor_shown: winit::window::CursorIcon,
    pub(crate) clicks: ClickTracker,
    pub(crate) ime_area: Option<Rect>,
    pub(crate) touch: TouchGesture,
    pub(crate) schedule: FrameSchedule,
    pub(crate) title: String,
    #[cfg(feature = "a11y")]
    pub(crate) a11y_adapter: accesskit_winit::Adapter,
}

impl WinitAppHandler {
    pub(crate) fn spawn_secondary_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        req: NewWindowRequest,
    ) {
        // A page has one canvas, and a second would be in no document.
        if cfg!(target_arch = "wasm32") {
            #[cfg(target_arch = "wasm32")]
            warn_one_window();
            return;
        }
        let mut tree = self.tree.new_child_tree();
        let assumed = self.active_backend();
        tree.set_text_measurer(
            assumed.create_text_measurer(self.font_family.as_deref(), self.font_bytes.clone()),
        );
        tree.set_theme(self.tree.theme());
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(clip) = arboard::Clipboard::new() {
            tree.set_clipboard(OsClipboard(clip));
        }
        let root_id = tree.mount(req.builder);
        tree.set_root(root_id);

        let mut attrs = Window::default_attributes()
            .with_title(&req.title)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(req.size.width, req.size.height));
        if let Some((rgba, w, h)) = self.icon_rgba.as_ref()
            && let Ok(icon) = Icon::from_rgba(rgba.clone(), *w, *h)
        {
            attrs = attrs.with_window_icon(Some(icon));
        }
        attrs = crate::identity::name_window(attrs, self.app_id());
        let title_theme = self.native_theme(tree.theme().dark);
        attrs = attrs.with_theme(title_theme);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if let Some(name) = &req.remember {
            crate::extra::tell(
                &mut self.identity,
                &mut Moment::Make {
                    name: Some(name),
                    attrs: &mut attrs,
                    event_loop,
                    min: None,
                    max: None,
                },
            );
        }
        let Ok(window) = event_loop.create_window(attrs) else {
            return;
        };
        self.read_system_theme(event_loop);
        tree.set_theme(self.tree.theme());
        let window = Arc::new(window);
        #[cfg(feature = "a11y")]
        let a11y_adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        window.set_ime_allowed(true);
        let phys = window.inner_size();
        let Some(renderer) =
            self.create_renderer_resolved(window.clone(), phys.width.max(1), phys.height.max(1))
        else {
            return;
        };
        self.name_backend(&mut tree, assumed);
        self.show(&window, false);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if req.remember.is_some() {
            crate::extra::tell(&mut self.identity, &mut Moment::Made(&window));
        }
        window.request_redraw();
        self.secondary_windows.push(SecondaryWindow {
            window,
            renderer,
            tree,
            title_theme,
            render_list: RenderList::new(),
            cursor_pos: Point::ORIGIN,
            cursor_shown: Default::default(),
            clicks: ClickTracker::default(),
            ime_area: None,
            touch: TouchGesture::new(),
            schedule: FrameSchedule::default(),
            title: req.title,
            #[cfg(feature = "a11y")]
            a11y_adapter,
        });
    }

    pub(crate) fn redraw_secondary_window(&mut self, idx: usize) {
        let theme = self.tree.theme();
        let elapsed = self.start_time.elapsed();
        let Some(sec) = self.secondary_windows.get_mut(idx) else {
            return;
        };
        if !sec.schedule.ready() {
            return;
        }
        let phys = sec.window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let scale = sec.window.scale_factor();
        let logical = Size::new(phys.width as f64 / scale, phys.height as f64 / scale);
        sec.touch.tick(&mut sec.tree, elapsed);
        let animating = sec.tree.tick_animations(elapsed) || sec.touch.is_flinging();
        sec.tree.set_dpi_scale(scale);
        sec.tree.set_theme(theme);
        sec.tree.layout(logical);
        sec.tree.paint(&mut sec.render_list);
        #[cfg(all(feature = "inspect", debug_assertions))]
        {
            let key = sec.window.id().into();
            Self::inspector_marks(&mut self.inspector, key, &sec.tree, &mut sec.render_list);
        }
        sec.tree.sync_native_views(&sec.window);
        update_ime_area(&sec.window, &sec.tree, &mut sec.ime_area);
        let dirty = sec.tree.pending_damage();
        #[cfg(feature = "a11y")]
        sec.a11y_adapter
            .update_if_active(|| sec.tree.build_accessibility_update(&sec.title));

        let clear = sec.tree.theme().colors.window;
        sec.renderer.set_language_tag(sec.tree.language_tag());
        let render_start = Instant::now();
        if let Err(error) = sec.renderer.render_frame(
            phys.width,
            phys.height,
            scale,
            clear,
            dirty,
            &sec.render_list,
            None,
        ) {
            let gave_up = sec.schedule.failed(&error, &mut sec.tree);
            self.frame_failed(Slot::Secondary(idx), &error, gave_up);
            return;
        }
        sec.schedule
            .presented(crate::frame_wait(animating, &sec.tree));
        sec.tree.take_dirty_region();
        sec.tree
            .finish_frame(sagui_core::diagnostics::HostFrameTimings {
                render_ms: render_start.elapsed().as_secs_f64() * 1000.0,
                ..Default::default()
            });
        self.frame_presented();
    }

    pub(crate) fn handle_secondary_window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        idx: usize,
        event: WindowEvent,
    ) {
        #[cfg(feature = "a11y")]
        if let Some(secondary) = self.secondary_windows.get_mut(idx) {
            secondary
                .a11y_adapter
                .process_event(&secondary.window, &event);
        }
        let modifiers = self.modifiers;
        match event {
            WindowEvent::CloseRequested => {
                self.close_secondary(idx);
                return;
            }
            WindowEvent::Focused(true) if !self.secondary_windows[idx].schedule.occluded => {
                let sec = &mut self.secondary_windows[idx];
                sec.tree.refocus_native_view();
                sec.window.request_redraw();
            }
            WindowEvent::Focused(true) if self.secondary_windows[idx].schedule.occluded => {
                let sec = &mut self.secondary_windows[idx];
                sec.schedule.reset(&mut sec.tree, &sec.window, false);
            }
            WindowEvent::Occluded(value) => {
                let sec = &mut self.secondary_windows[idx];
                sec.tree.set_window_hidden(value);
                sec.schedule.reset(&mut sec.tree, &sec.window, value);
            }
            WindowEvent::Focused(false) => {
                if let Some(sec) = self.secondary_windows.get_mut(idx)
                    && sec.tree.is_dragging()
                {
                    sec.tree.cancel_drag();
                    sec.window.request_redraw();
                }
                if let Some(sec) = self.secondary_windows.get_mut(idx)
                    && sec.tree.has_open_popups()
                {
                    sec.tree.dismiss_popups();
                    sec.window.request_redraw();
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    #[cfg(windows)]
                    sec.tree
                        .set_window_hidden(sec.window.is_minimized() == Some(true));
                    sec.schedule.reset(&mut sec.tree, &sec.window, false);
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw_secondary_window(idx);
                // FrameSchedule is the sole retry source after a failed present.
                return;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    let scale = sec.window.scale_factor();
                    sec.cursor_pos = logical_point(position, scale);
                    sec.tree.dispatch_event(&Event::PointerMove {
                        pos: sec.cursor_pos,
                        modifiers,
                    });
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let now = self.start_time.elapsed();
                if let Some(btn) = map_mouse_button(button)
                    && let Some(sec) = self.secondary_windows.get_mut(idx)
                {
                    let ev = match state {
                        ElementState::Pressed => Event::PointerDown {
                            pos: sec.cursor_pos,
                            button: btn,
                            click_count: sec.clicks.press(now, sec.cursor_pos, btn, 4.0),
                            modifiers,
                        },
                        ElementState::Released => Event::PointerUp {
                            pos: sec.cursor_pos,
                            button: btn,
                            modifiers,
                        },
                    };
                    sec.tree.dispatch_event(&ev);
                }
            }
            WindowEvent::Touch(touch) => {
                let now = self.start_time.elapsed();
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    sec.touch.touch(
                        &mut sec.tree,
                        map_touch_phase(touch.phase),
                        touch.id,
                        logical_point(touch.location, sec.window.scale_factor()),
                        now,
                        modifiers,
                    );
                }
            }
            WindowEvent::ModifiersChanged(_) => {
                if let Some(sec) = self.secondary_windows.get_mut(idx)
                    && sec.tree.is_dragging()
                {
                    sec.tree.dispatch_event(&Event::PointerMove {
                        pos: sec.cursor_pos,
                        modifiers,
                    });
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    let (dx, dy) = wheel_lines(delta, sec.window.scale_factor());
                    sec.tree.dispatch_event(&Event::PointerWheel {
                        pos: sec.cursor_pos,
                        delta_x: dx,
                        delta_y: dy,
                        modifiers,
                    });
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
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    if let Some(key) = map_key(&event.logical_key) {
                        let ev = match event.state {
                            ElementState::Pressed => Event::KeyDown { key, modifiers },
                            ElementState::Released => Event::KeyUp { key, modifiers },
                        };
                        sec.tree.dispatch_event(&ev);
                    }
                    #[cfg(all(feature = "inspect", debug_assertions, not(target_arch = "wasm32")))]
                    let used = sec.tree.event_used();
                    if event.state == ElementState::Pressed
                        && let Some(text) = typed_text(event.text.as_deref(), modifiers)
                    {
                        sec.tree.dispatch_event(&Event::TextInput(text.to_owned()));
                    }
                    #[cfg(all(
                        feature = "inspect",
                        debug_assertions,
                        not(target_arch = "wasm32")
                    ))]
                    self.inspector_opens(&event, used);
                }
            }
            WindowEvent::Ime(ime) => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    sec.tree.dispatch_event(&Event::Ime(map_ime(ime)));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::HoveredFile(path) => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    sec.tree.file_hovered(path);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::HoveredFileCancelled => {
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    sec.tree.files_cancelled();
                    sec.window.request_redraw();
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::DroppedFile(path) => {
                if let Some(cb) = &mut self.on_file_drop {
                    cb(path.clone());
                }
                if let Some(sec) = self.secondary_windows.get_mut(idx) {
                    sec.tree.file_dropped(path);
                    sec.window.request_redraw();
                }
            }
            _ => {}
        }

        self.finish_secondary_event(event_loop, idx);
    }

    fn close_secondary(&mut self, idx: usize) {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        {
            let id = self.secondary_windows[idx].window.id();
            crate::extra::tell(&mut self.identity, &mut Moment::Closing(id));
        }
        self.secondary_windows.remove(idx);
    }

    pub(crate) fn finish_secondary_event(&mut self, event_loop: &ActiveEventLoop, idx: usize) {
        let Some(sec) = self.secondary_windows.get_mut(idx) else {
            return;
        };
        crate::show_cursor(&sec.window, &sec.tree, None, &mut sec.cursor_shown);
        let new_windows = sec.tree.take_new_window_requests();
        if drain_window_commands(&mut sec.tree, Some(&sec.window), None) {
            self.close_secondary(idx);
        } else if sec.schedule.ready() && (sec.tree.needs_redraw() || sec.touch.is_flinging()) {
            sec.window.request_redraw();
        }
        for req in new_windows {
            self.spawn_secondary_window(event_loop, req);
        }
        if self.tree.needs_redraw()
            && let Some(w) = &self.window
        {
            w.request_redraw();
        }
    }
}
