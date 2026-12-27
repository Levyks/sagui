//! Real Win32 surfaces, routed through the production handler. Nothing is
//! shown and all synthetic input is dispatched directly to this handler.
use super::*;
use crate::sys::event::{DeviceId, Ime, MouseButton as NativeMouseButton};
use sagui_core::{
    command::{KeyChord, KeySequence, StandardCommands},
    event::{Event, ImeEvent, Propagation},
    geometry::{BoxConstraints, Point, Rect},
    id::NodeId,
    reactive::{IntoReactive, RwSignal},
    render::PaintCx,
    style::{IntoThemeSource, Theme, ThemeMode},
    tree::{CursorType, Cx, NodeFlags, TreeLayoutCx, View, Widget},
};

#[derive(Clone, Copy)]
enum Probe {
    Main {
        trigger: RwSignal<bool>,
        remaining: u8,
    },
    Secondary,
    Popup,
}

impl View for Probe {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

impl Widget for Probe {
    fn cursor(&self) -> Option<CursorType> {
        match self {
            Self::Main { .. } => Some(CursorType::Pointer),
            Self::Secondary => Some(CursorType::Text),
            Self::Popup => None,
        }
    }
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn update_reactive(
        &mut self,
    ) -> (
        bool,
        sagui_core::reactive::FxHashSet<sagui_core::id::SignalId>,
    ) {
        sagui_core::reactive::track_reads(|| {
            if let Self::Main { trigger, remaining } = self
                && trigger.get()
            {
                *remaining = 2;
                return true;
            }
            false
        })
    }
    fn tick(&mut self, _: Duration) -> (bool, bool) {
        if let Self::Main { remaining, .. } = self
            && *remaining > 0
        {
            *remaining -= 1;
            return (true, *remaining > 0);
        }
        (false, false)
    }
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(128., 56.))
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        cx.fill_rect(bounds, cx.theme().colors.surface);
    }
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        match (self, event) {
            (Self::Main { .. }, Event::PointerUp { .. }) => {
                cx.open_window("Detail", Size::new(240., 160.), Self::Secondary)
            }
            (_, Event::Ime(ImeEvent::Commit(command))) if command == "open" => {
                cx.open_window("Detail", Size::new(240., 160.), Self::Secondary);
            }
            (Self::Secondary, Event::PointerUp { .. }) => {
                cx.open_popup(Point::new(4., 4.), Self::Popup);
            }
            (Self::Popup, Event::PointerUp { .. }) => {
                cx.open_window("From popup", Size::new(240., 160.), Self::Secondary);
                cx.close_popups();
            }
            (_, Event::Ime(ImeEvent::Commit(command))) if command == "close" => cx.close_window(),
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
}

impl WinitAppHandler {
    fn click_hidden(&mut self, el: &ActiveEventLoop, id: WindowId) {
        for state in [ElementState::Pressed, ElementState::Released] {
            self.window_event(
                el,
                id,
                WindowEvent::MouseInput {
                    device_id: DeviceId::dummy(),
                    state,
                    button: NativeMouseButton::Left,
                },
            );
        }
    }

    fn send_ime(&mut self, el: &ActiveEventLoop, id: WindowId, command: &str) {
        self.window_event(el, id, WindowEvent::Ime(Ime::Commit(command.into())));
    }
}

struct Fixture {
    app: WinitAppHandler,
    scope: sagui_core::reactive::ReactiveScope,
    trigger: RwSignal<bool>,
    #[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
    locale: RwSignal<sagui_core::localization::Localization>,
    dispatcher: Rc<std::cell::RefCell<Option<UiDispatcher>>>,
    close_count: Rc<Cell<usize>>,
    /// Files `App::on_file_drop` was told of.
    dropped: Rc<Cell<usize>>,
    completed: bool,
    deadline: Instant,
}

impl ApplicationHandler<TrayUserEvent> for Fixture {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let app = &mut self.app;
        if app.initialized {
            return;
        }
        // Without an `App::theme` signal the tree starts on the OS theme.
        app.main.tree.set_theme(marked());
        app.resumed(el);
        let main = app.main.window.as_ref().expect("main window");
        let os = main.theme().expect("Windows reports a theme");
        // `set_theme` holds until the system changes the theme, which a light
        // system does not.
        let expected = match os {
            crate::sys::window::Theme::Light => marked(),
            crate::sys::window::Theme::Dark => builtin(os),
        };
        assert_eq!(app.main.tree.theme(), expected, "startup theme");
        assert_eq!(main.is_visible(), Some(false));
        let id = main.id();
        app.window_event(el, id, WindowEvent::RedrawRequested);
        assert_eq!(app.main.tree.performance_stats().frame_count, 1);
        app.main.cursor_pos = Point::new(16., 16.);
        app.click_hidden(el, id);
        let secondary = &mut app.secondary_windows[0];
        let second = secondary.window().id();
        assert_ne!(id, second);
        assert_eq!(secondary.window().is_visible(), Some(false));
        secondary.cursor_pos = Point::new(16., 16.);
        // A file dialog belongs to the window that has the focus.
        #[cfg(feature = "dialogs")]
        for focused in [second, id, second] {
            app.window_event(el, focused, WindowEvent::Focused(true));
            assert_eq!(system::parent().map(|w| w.id()), Some(focused));
        }
        app.window_event(el, second, WindowEvent::RedrawRequested);
        assert_eq!(
            app.secondary_windows[0]
                .tree
                .performance_stats()
                .frame_count,
            1
        );
        // Each window has the pointer its own tree asks for.
        for window in [id, second] {
            app.window_event(
                el,
                window,
                WindowEvent::CursorMoved {
                    device_id: DeviceId::dummy(),
                    position: PhysicalPosition::new(24., 24.),
                },
            );
        }
        assert_eq!(app.main.cursor_shown, CursorIcon::Pointer);
        assert_eq!(app.secondary_windows[0].cursor_shown, CursorIcon::Text);
        // `App::on_file_drop` hears of a file wherever it was dropped.
        for window in [id, second] {
            app.window_event(el, window, WindowEvent::DroppedFile("file.txt".into()));
        }
        assert_eq!(self.dropped.get(), 2);
        app.click_hidden(el, second);
        assert!(app.secondary_windows[0].tree.has_open_popups());
        assert!(!app.main.tree.has_open_popups());
        app.window_event(el, second, WindowEvent::Focused(false));
        assert!(!app.secondary_windows[0].tree.has_open_popups());

        // Exercise a real EventLoopProxy wake from a different thread.
        let dispatcher = self.dispatcher.borrow_mut().take().expect("dispatcher");
        let sender = self.scope.run(|| self.trigger.sender(&dispatcher));
        std::thread::spawn(move || sender.send(true).unwrap())
            .join()
            .unwrap();
    }
    fn user_event(&mut self, el: &ActiveEventLoop, event: TrayUserEvent) {
        if self.completed {
            return;
        }
        let dispatched = matches!(event, TrayUserEvent::Dispatch(_));
        let app = &mut self.app;
        app.user_event(el, event);
        if !dispatched {
            return;
        }
        let main = app.main.window.as_ref().unwrap().id();
        let child = app.secondary_windows[0].window().id();
        assert!(self.trigger.get());
        assert!(app.main.tree.needs_redraw());
        app.window_event(el, main, WindowEvent::RedrawRequested);
        assert!(
            app.main.schedule.deadline.is_some(),
            "new worker-driven animation must schedule its next frame"
        );
        app.window_event(el, main, WindowEvent::RedrawRequested);
        assert!(
            app.main.schedule.deadline.is_none(),
            "completed animation must go idle"
        );
        // Commands produced by IME input must be drained on the same event.
        app.send_ime(el, child, "open");
        assert_eq!(app.secondary_windows.len(), 2);
        let nested = app.secondary_windows[1].window().id();
        app.window_event(el, nested, WindowEvent::CloseRequested);
        app.window_event(el, nested, WindowEvent::CloseRequested);
        assert_eq!(
            self.close_count.get(),
            0,
            "stale child events must not close the main window"
        );
        assert_eq!(app.secondary_windows.len(), 1);

        app.spawn_popup_window(
            el,
            Box::new(|tree| Probe::Popup.build(tree)),
            PhysicalPosition::new(1, 1),
            false,
            false,
            false,
        );
        let popup = &mut app.tray_popups[0];
        assert_eq!(popup.window().is_visible(), Some(false));
        popup.cursor_pos = Point::new(8., 8.);
        let id = popup.window().id();
        app.click_hidden(el, id);
        assert!(app.tray_popups.is_empty());
        assert_eq!(app.secondary_windows.len(), 2);
        assert!(
            app.secondary_windows
                .iter()
                .all(|w| w.window().is_visible() == Some(false))
        );

        #[cfg(feature = "tray")]
        {
            // A rendered menu window uses no system tray icon and stays hidden.
            use sagui_core::platform::TrayMenuItem;
            let runs = Rc::new(Cell::new(0));
            let task = runs.clone();
            let action = TrayMenuItem::action("Apply", move || task.set(task.get() + 1));
            app.open_rendered_tray_menu(el, 240., 160., vec![action], None);
            let popup = &mut app.tray_popups[0];
            assert_eq!(popup.window().is_visible(), Some(false));
            popup.cursor_pos = Point::new(10., 10.);
            let popup_id = popup.window().id();
            app.click_hidden(el, popup_id);
            assert_eq!(runs.get(), 1);
            assert!(app.tray_popups.is_empty());
        }

        let shortcuts = Rc::new(Cell::new(0));
        let increment = shortcuts.clone();
        let tree = &mut app.secondary_windows[0].tree;
        tree.input_map_mut().bind(
            KeySequence::single(KeyChord::ctrl(Key::Char('s'))),
            StandardCommands::SAVE,
        );
        tree.command_router_mut().register(
            StandardCommands::SAVE,
            || true,
            move || increment.set(increment.get() + 1),
        );
        tree.dispatch_event(&Event::KeyDown {
            key: Key::Char('s'),
            modifiers: Modifiers::CTRL,
        });
        assert_eq!(shortcuts.get(), 1);

        #[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
        {
            assert_eq!(app.main.tree.language_tag(), Some("en-US"));
            self.locale
                .set(sagui_core::localization::packs::brazilian_portuguese());
            app.request_reactive_redraws();
            assert_eq!(app.main.tree.language_tag(), Some("pt-BR"));
            assert_eq!(app.secondary_windows[0].tree.language_tag(), Some("pt-BR"));
        }
        // From a light system, whatever this machine is set to.
        app.window_event(
            el,
            main,
            WindowEvent::ThemeChanged(crate::sys::window::Theme::Light),
        );
        app.main.tree.set_theme(Theme::sagui().dark());
        app.request_reactive_redraws();
        app.window_event(el, child, WindowEvent::RedrawRequested);
        assert_eq!(app.secondary_windows[0].tree.theme(), Theme::sagui().dark());
        // An OS change reaches every window, whichever one reports it.
        use crate::sys::window::Theme::{Dark, Light};
        for os in [Dark, Light, Dark] {
            app.window_event(el, child, WindowEvent::ThemeChanged(os));
            assert_eq!(app.main.tree.theme(), builtin(os));
            assert_eq!(app.secondary_windows[0].tree.theme(), builtin(os));
        }

        for id in [main, child] {
            let frame = |app: &WinitAppHandler| {
                if id == main {
                    app.main.tree.performance_stats().frame_count
                } else {
                    app.secondary_windows[0]
                        .tree
                        .performance_stats()
                        .frame_count
                }
            };
            let before = frame(app);
            app.window_event(el, id, WindowEvent::Occluded(true));
            app.window_event(el, id, WindowEvent::RedrawRequested);
            assert_eq!(frame(app), before);
            app.window_event(el, id, WindowEvent::Occluded(false));
            app.window_event(el, id, WindowEvent::RedrawRequested);
            assert_eq!(frame(app), before + 1);
        }
        app.send_ime(el, child, "close");
        assert_eq!(app.secondary_windows.len(), 1);
        app.window_event(
            el,
            app.secondary_windows[0].window().id(),
            WindowEvent::CloseRequested,
        );
        assert!(app.secondary_windows.is_empty());
        app.window_event(el, main, WindowEvent::CloseRequested);
        assert!(!el.exiting());
        assert_eq!(self.close_count.get(), 1);
        app.send_ime(el, main, "close");
        assert!(!el.exiting());
        assert_eq!(self.close_count.get(), 2);
        assert!(!app.main.tree.close_requested());
        app.about_to_wait(el);
        assert_eq!(el.control_flow(), ControlFlow::Wait);
        app.send_ime(el, main, "close");
        assert_eq!(self.close_count.get(), 3);
        assert!(el.exiting());
        self.completed = true;
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if !self.completed {
            assert!(
                Instant::now() < self.deadline,
                "worker wake failed to arrive"
            );
            el.set_control_flow(ControlFlow::WaitUntil(self.deadline));
        }
    }
}

#[test]
fn hidden_native_window_lifecycle() {
    let mut event_loop = EventLoop::<TrayUserEvent>::with_user_event()
        .with_any_thread(true)
        .build()
        .unwrap();
    let count = Rc::new(Cell::new(0));
    let close = count.clone();
    let dispatcher = Rc::new(std::cell::RefCell::new(None));
    let ready = dispatcher.clone();
    #[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
    let locale = sagui_core::reactive::signal(sagui_core::localization::packs::english());
    let dropped = Rc::new(Cell::new(0));
    let drops = dropped.clone();
    let config = AppConfig {
        on_file_drop: Some(Box::new(move |_| drops.set(drops.get() + 1))),
        #[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
        localization_signal: Some(locale.read_only()),
        size: Size::new(320., 240.),
        on_closing: Some(Box::new(move || {
            close.set(close.get() + 1);
            close.get() >= 3
        })),
        on_dispatcher_ready: Some(Box::new(move |d| *ready.borrow_mut() = Some(d))),
        ..AppConfig::default()
    };
    assert!(!config.benchmark && !config.console_shutdown && config.tray.is_none());
    let mut scope = sagui_core::reactive::ReactiveScope::new();
    let trigger = scope.signal(false);
    let mut app = WinitAppHandler::new(
        config,
        Some(Box::new(move |tree| {
            Probe::Main {
                trigger,
                remaining: 0,
            }
            .build(tree)
        })),
        vec![RenderBackend::Software],
        event_loop.create_proxy(),
    );
    app.hidden = true;
    assert!(!app.bench_stress && !app.bench_profile && app.bench_out.is_none());
    let mut fixture = Fixture {
        scope,
        trigger,
        #[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
        locale,
        app,
        dispatcher,
        close_count: count,
        dropped,
        completed: false,
        deadline: Instant::now() + Duration::from_secs(10),
    };
    event_loop.run_app_on_demand(&mut fixture).unwrap();
    assert!(fixture.completed);
    drop(fixture);

    let theme = sagui_core::reactive::signal(marked());
    let mut bound = BoundThemeCase {
        app: WinitAppHandler::new(
            AppConfig {
                theme: theme.into_theme_source(),
                ..AppConfig::default()
            },
            Some(Box::new(|tree| Probe::Secondary.build(tree))),
            vec![RenderBackend::Software],
            event_loop.create_proxy(),
        ),
        theme,
        completed: false,
    };
    bound.app.hidden = true;
    event_loop.run_app_on_demand(&mut bound).unwrap();
    assert!(bound.completed);
    drop(bound);

    // A forced mode, or a theme whose mode was chosen, ignores the OS, on the
    // trees and on the title bar.
    for config in [
        AppConfig {
            theme_mode: Some(ThemeMode::Dark.into_reactive()),
            ..AppConfig::default()
        },
        AppConfig {
            theme: Theme::sagui().dark().into_theme_source(),
            ..AppConfig::default()
        },
    ] {
        let mut forced = ForcedModeCase {
            app: WinitAppHandler::new(
                config,
                Some(Box::new(|tree| Probe::Secondary.build(tree))),
                vec![RenderBackend::Software],
                event_loop.create_proxy(),
            ),
            completed: false,
        };
        forced.app.hidden = true;
        event_loop.run_app_on_demand(&mut forced).unwrap();
        assert!(forced.completed);
    }

    // The tray exit callback uses this exact dispatcher route, with no OS
    // tray icon or interactive dialog needed to test shutdown.
    let mut exit_case = ShutdownCase {
        app: WinitAppHandler::new(
            AppConfig {
                on_dispatcher_ready: Some(Box::new(|dispatcher| {
                    assert!(dispatcher.request_shutdown());
                })),
                ..AppConfig::default()
            },
            Some(Box::new(|tree| Probe::Secondary.build(tree))),
            vec![RenderBackend::Software],
            event_loop.create_proxy(),
        ),
        deadline: Instant::now() + Duration::from_secs(10),
    };
    exit_case.app.hidden = true;
    event_loop.run_app_on_demand(&mut exit_case).unwrap();
    assert!(exit_case.app.initialized);
    assert!(exit_case.app.main.window.is_none() && exit_case.app.main.renderer.is_none());

    let mut windowless = ShutdownCase {
        app: WinitAppHandler::new(
            AppConfig::default(),
            None,
            vec![RenderBackend::Software],
            event_loop.create_proxy(),
        ),
        deadline: Instant::now() + Duration::from_secs(10),
    };
    windowless.app.hidden = true;
    event_loop.run_app_on_demand(&mut windowless).unwrap();
    assert!(windowless.app.initialized && windowless.app.main.window.is_none());

    // A mounted view gets the host dispatcher, and the loop wakes for a
    // debounced callback without any input.
    let fired = Rc::new(Cell::new(false));
    let posted = Rc::new(Cell::new(false));
    let mut services = ServicesCase {
        app: WinitAppHandler::new(
            AppConfig::default(),
            Some(Box::new({
                let (fired, posted) = (fired.clone(), posted.clone());
                move |tree| {
                    tree.mount(|tree| {
                        sagui_core::timer::debounce(Duration::from_millis(30), move || {
                            fired.set(true)
                        })
                        .call();
                        let flag = sagui_core::reactive::signal(false);
                        let observe = posted.clone();
                        sagui_core::reactive::Effect::new(move || {
                            if flag.get() {
                                observe.set(true);
                            }
                        });
                        let ui = sagui_core::host::ui_dispatcher().expect("set before the root");
                        let sender = ui.latest_channel(move |value| flag.set(value));
                        std::thread::spawn(move || sender.send(true).unwrap());
                        ().build(tree)
                    })
                }
            })),
            vec![RenderBackend::Software],
            event_loop.create_proxy(),
        ),
        fired,
        posted,
        deadline: Instant::now() + Duration::from_secs(10),
    };
    services.app.hidden = true;
    event_loop.run_app_on_demand(&mut services).unwrap();

    modal::cases(&mut event_loop);

    #[cfg(has_gdi)]
    recovery::cases(&mut event_loop);
}

#[cfg(has_gdi)]
mod recovery;

#[path = "hidden_windows/modal.rs"]
mod modal;

struct ServicesCase {
    app: WinitAppHandler,
    fired: Rc<Cell<bool>>,
    posted: Rc<Cell<bool>>,
    deadline: Instant,
}

impl ApplicationHandler<TrayUserEvent> for ServicesCase {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.app.resumed(el);
    }
    fn user_event(&mut self, el: &ActiveEventLoop, event: TrayUserEvent) {
        self.app.user_event(el, event);
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        assert!(Instant::now() < self.deadline, "timer or task never ran");
        self.app.about_to_wait(el);
        if self.fired.get() && self.posted.get() {
            // Drops the window before leaving, or the on-demand loop stalls.
            self.app.user_event(el, TrayUserEvent::Shutdown);
        } else if !matches!(el.control_flow(), ControlFlow::WaitUntil(_)) {
            el.set_control_flow(ControlFlow::WaitUntil(self.deadline));
        }
    }
}

fn builtin(os: crate::sys::window::Theme) -> Theme {
    match os {
        crate::sys::window::Theme::Dark => Theme::sagui().dark(),
        crate::sys::window::Theme::Light => Theme::sagui(),
    }
}

/// A theme no built-in preset produces.
fn marked() -> Theme {
    Theme::sagui().configure(|t| t.colors.window = sagui_core::color::Color::from_hex(0x123456))
}

/// An app that supplied `App::theme(signal)`.
struct BoundThemeCase {
    app: WinitAppHandler,
    theme: RwSignal<Theme>,
    completed: bool,
}

impl ApplicationHandler<TrayUserEvent> for BoundThemeCase {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let app = &mut self.app;
        if app.initialized {
            return;
        }
        app.resumed(el);
        app.spawn_secondary_window(
            el,
            sagui_core::tree::NewWindowRequest {
                remember: None,
                title: "Detail".into(),
                size: Size::new(240., 160.),
                builder: Box::new(|tree| Probe::Secondary.build(tree)),
            },
        );
        app.spawn_popup_window(
            el,
            Box::new(|tree| Probe::Popup.build(tree)),
            PhysicalPosition::new(1, 1),
            false,
            false,
            false,
        );
        let main = app.main.window.as_ref().unwrap().id();
        let check = |app: &WinitAppHandler, expected: Theme| {
            assert_eq!(app.main.tree.theme(), expected, "main");
            assert_eq!(app.secondary_windows[0].tree.theme(), expected, "secondary");
            assert_eq!(app.tray_popups[0].tree.theme(), expected, "popup");
        };
        let child = app.secondary_windows[0].window().id();
        let popup = app.tray_popups[0].window().id();
        check(app, self.theme.get_untracked());
        for os in [
            crate::sys::window::Theme::Light,
            crate::sys::window::Theme::Dark,
        ] {
            for id in [main, child, popup] {
                app.window_event(el, id, WindowEvent::ThemeChanged(os));
                check(app, self.theme.get_untracked());
            }
        }
        // The title bar follows the theme's `dark` flag, not the OS.
        use crate::sys::window::Theme as Native;
        let window = app.main.window.as_ref().unwrap();
        assert_eq!(window.theme(), Some(Native::Light));
        assert_eq!(app.main.title_theme, Some(Native::Light));
        assert_eq!(app.secondary_windows[0].title_theme, Some(Native::Light));
        self.theme.set(marked().dark());
        app.request_reactive_redraws();
        check(app, marked().dark());
        assert_eq!(app.main.title_theme, Some(Native::Dark));
        assert_eq!(app.secondary_windows[0].title_theme, Some(Native::Dark));
        self.completed = true;
        el.exit();
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

struct ForcedModeCase {
    app: WinitAppHandler,
    completed: bool,
}

impl ApplicationHandler<TrayUserEvent> for ForcedModeCase {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let app = &mut self.app;
        if app.initialized {
            return;
        }
        app.resumed(el);
        let window = app.main.window.as_ref().unwrap();
        assert_eq!(window.theme(), Some(crate::sys::window::Theme::Dark));
        let id = window.id();
        for os in [
            crate::sys::window::Theme::Light,
            crate::sys::window::Theme::Dark,
        ] {
            app.window_event(el, id, WindowEvent::ThemeChanged(os));
            assert_eq!(app.main.tree.theme(), Theme::sagui().dark());
        }
        self.completed = true;
        el.exit();
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

struct ShutdownCase {
    app: WinitAppHandler,
    deadline: Instant,
}

impl ApplicationHandler<TrayUserEvent> for ShutdownCase {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let windowless = self.app.build_root.is_none();
        self.app.resumed(el);
        if windowless {
            assert!(
                el.exiting(),
                "windowless startup without a tray must not hang"
            );
        } else {
            assert_eq!(
                self.app.main.window.as_ref().unwrap().is_visible(),
                Some(false)
            );
        }
    }
    fn user_event(&mut self, el: &ActiveEventLoop, event: TrayUserEvent) {
        self.app.user_event(el, event);
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        assert!(Instant::now() < self.deadline, "shutdown request timed out");
        el.set_control_flow(ControlFlow::WaitUntil(self.deadline));
    }
}

#[test]
fn frame_retries_have_a_limit_and_occlusion_has_no_timer() {
    use sagui_core::render::FrameError;
    let mut tree = UiTree::new();
    let mut schedule = FrameSchedule::default();
    schedule.presented(Some(Duration::ZERO));
    assert!(schedule.deadline.is_some());
    for _ in 0..3 {
        schedule.failed(&FrameError::TargetLost, &mut tree);
        assert!(schedule.deadline.is_some());
    }
    schedule.failed(&FrameError::Retry("test"), &mut tree);
    assert!(schedule.deadline.is_none());
    schedule.presented(None);
    assert_eq!(schedule.failures, 0);
    schedule.failed(&FrameError::Failed("test"), &mut tree);
    assert!(schedule.deadline.is_none());
    schedule.failed(&FrameError::Occluded, &mut tree);
    assert!(!schedule.ready() && schedule.deadline.is_none());
}
