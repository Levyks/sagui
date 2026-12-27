//! Renderers which stop working while their window is open.

use super::*;
use crate::backend::fault;
use crate::recovery::SLOW_RETRY;
use std::cell::RefCell;

const GDI: RenderBackend = RenderBackend::Gdi;
const SW: RenderBackend = RenderBackend::Software;

type Reports = Rc<RefCell<Vec<(&'static str, Option<String>)>>>;

/// Runs `check` on a new hidden application which has its main window.
struct Case<F: FnMut(&mut WinitAppHandler, &ActiveEventLoop)> {
    app: WinitAppHandler,
    check: F,
    completed: bool,
}

impl<F: FnMut(&mut WinitAppHandler, &ActiveEventLoop)> ApplicationHandler<TrayUserEvent>
    for Case<F>
{
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.app.initialized {
            return;
        }
        self.app.resumed(el);
        (self.check)(&mut self.app, el);
        self.completed = true;
        el.exit();
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn run(
    event_loop: &mut EventLoop<TrayUserEvent>,
    chain: &[RenderBackend],
    reports: &Reports,
    check: impl FnMut(&mut WinitAppHandler, &ActiveEventLoop),
) {
    let log = reports.clone();
    let config = AppConfig {
        on_backend: Some(Box::new(move |name, reason| {
            log.borrow_mut().push((name, reason.map(str::to_owned)));
        })),
        ..AppConfig::default()
    };
    let mut app = WinitAppHandler::new(
        config,
        Some(Box::new(|tree| Probe::Secondary.build(tree))),
        chain.to_vec(),
        event_loop.create_proxy(),
    );
    app.hidden = true;
    let mut case = Case {
        app,
        check,
        completed: false,
    };
    event_loop.run_app_on_demand(&mut case).unwrap();
    assert!(case.completed);
    drop(case);
    fault::clear();
}

/// Redraws the main window `times` times without waiting out the retry delays.
fn frames(app: &mut WinitAppHandler, el: &ActiveEventLoop, times: usize) {
    let id = app.main.window.as_ref().unwrap().id();
    for _ in 0..times {
        app.main.schedule.deadline = None;
        app.window_event(el, id, WindowEvent::RedrawRequested);
    }
}

pub(super) fn cases(event_loop: &mut EventLoop<TrayUserEvent>) {
    failure_at_start(event_loop);
    lost_device_recovers(event_loop);
    permanent_failure_moves_on(event_loop);
    all_backends_failing(event_loop);
    later_window_which_cannot_be_made(event_loop);
    #[cfg(has_d2d)]
    direct2d(event_loop);
}

fn start(name: &'static str) -> (&'static str, Option<String>) {
    (name, None)
}

fn because(name: &'static str, reason: &str) -> (&'static str, Option<String>) {
    (name, Some(reason.to_owned()))
}

struct Asks(Rc<Cell<Option<&'static str>>>);

impl Widget for Asks {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(128., 56.))
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn event(&mut self, cx: &mut Cx<'_>, _: &Event, _: Rect, _: NodeFlags) -> Propagation {
        self.0.set(cx.backend_name());
        Propagation::Stop
    }
}

const INJECTED: &str = "transient render failure: injected";

fn failure_at_start(event_loop: &mut EventLoop<TrayUserEvent>) {
    let reports = Reports::default();
    fault::fail_creation(GDI);
    run(event_loop, &[GDI, SW], &reports, |app, _| {
        assert_eq!(app.main.tree.backend_name(), Some("sw"));
    });
    assert_eq!(
        *reports.borrow(),
        [because("sw", "gdi failed to initialize")]
    );
}

fn lost_device_recovers(event_loop: &mut EventLoop<TrayUserEvent>) {
    let reports = Reports::default();
    run(event_loop, &[GDI, SW], &reports, |app, el| {
        // Three retries, then a new renderer, which fails once and draws.
        fault::fail_frames(GDI, 5);
        frames(app, el, 4);
        assert!(app.main.schedule.recreated.is_some());
        assert_eq!(app.main.schedule.failures, 0);
        let before = app.main.tree.performance_stats().frame_count;
        frames(app, el, 2);
        assert_eq!(app.main.tree.performance_stats().frame_count, before + 1);
        assert_eq!(app.main.tree.backend_name(), Some("gdi"));
        // Giving up again right away counts against the backend, and a resize
        // does not make the host forget.
        app.main.reset(false);
        fault::fail_frames(GDI, 4);
        frames(app, el, 4);
        assert_eq!(app.main.tree.backend_name(), Some("sw"));
    });
    assert_eq!(
        *reports.borrow(),
        [
            start("gdi"),
            because("sw", &format!("gdi failed: {INJECTED}"))
        ]
    );
}

fn permanent_failure_moves_on(event_loop: &mut EventLoop<TrayUserEvent>) {
    let reports = Reports::default();
    run(event_loop, &[GDI, SW], &reports, |app, el| {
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
        let id = app.main.window.as_ref().unwrap().id();
        // A click focuses the probe and opens a popup in the window.
        frames(app, el, 1);
        app.main.cursor_pos = Point::new(16., 16.);
        app.click_hidden(el, id);
        assert!(app.main.tree.has_open_popups());
        let focused = app.main.tree.focused();
        assert!(focused.is_some());

        fault::fail_frames(GDI, u32::MAX);
        frames(app, el, 8);
        assert_eq!(app.main.tree.backend_name(), Some("sw"));
        assert_eq!(app.secondary_windows[0].tree.backend_name(), Some("sw"));
        assert_eq!(app.tray_popups[0].tree.backend_name(), Some("sw"));
        assert_eq!(app.main.tree.focused(), focused);
        assert!(app.main.tree.has_open_popups());

        // Every window draws again with its new renderer.
        let ids = [
            app.secondary_windows[0].window().id(),
            app.tray_popups[0].window().id(),
        ];
        frames(app, el, 1);
        for id in ids {
            app.window_event(el, id, WindowEvent::RedrawRequested);
        }
        assert_eq!(app.main.schedule.failures, 0);
        assert_eq!(app.secondary_windows[0].schedule.failures, 0);
        assert_eq!(app.tray_popups[0].schedule.failures, 0);

        // A widget can ask which backend draws it.
        let asked = Rc::new(Cell::new(None));
        let answer = asked.clone();
        app.spawn_secondary_window(
            el,
            sagui_core::tree::NewWindowRequest {
                remember: None,
                title: "Ask".into(),
                size: Size::new(240., 160.),
                builder: Box::new(|tree| tree.insert_widget(Asks(answer), Default::default())),
            },
        );
        let asking = app.secondary_windows[1].window().id();
        app.window_event(el, asking, WindowEvent::RedrawRequested);
        app.secondary_windows[1].cursor_pos = Point::new(16., 16.);
        app.click_hidden(el, asking);
        assert_eq!(asked.get(), Some("sw"));
        app.tray_popups.clear();
        app.secondary_windows.clear();
    });
    assert_eq!(reports.borrow().len(), 2);
}

fn all_backends_failing(event_loop: &mut EventLoop<TrayUserEvent>) {
    let reports = Reports::default();
    let log = reports.clone();
    run(event_loop, &[GDI, SW], &reports, |app, el| {
        fault::fail_frames(GDI, u32::MAX);
        fault::fail_frames(SW, u32::MAX);
        frames(app, el, 30);
        assert_eq!(log.borrow().len(), 3, "{log:?}");
        assert_eq!(
            log.borrow()[2],
            because("sw", &format!("every render backend failed: {INJECTED}"))
        );
        // It waits, it does not spin.
        let wait = app.main.schedule.deadline.expect("keeps trying") - Instant::now();
        assert!(wait > SLOW_RETRY / 2 && wait <= SLOW_RETRY);
        assert!(!app.main.schedule.ready());

        fault::clear();
        frames(app, el, 1);
        assert_eq!(log.borrow().len(), 4, "{log:?}");
        assert_eq!(log.borrow()[3].1.as_deref(), Some("rendering works again"));
        assert_eq!(app.main.schedule.failures, 0);
    });
}

fn later_window_which_cannot_be_made(event_loop: &mut EventLoop<TrayUserEvent>) {
    let reports = Reports::default();
    run(event_loop, &[GDI, SW], &reports, |app, el| {
        fault::fail_creation(GDI);
        app.spawn_secondary_window(
            el,
            sagui_core::tree::NewWindowRequest {
                remember: None,
                title: "Detail".into(),
                size: Size::new(240., 160.),
                builder: Box::new(|tree| Probe::Secondary.build(tree)),
            },
        );
        let id = app.secondary_windows[0].window().id();
        app.window_event(el, id, WindowEvent::RedrawRequested);
        assert_eq!(app.main.tree.backend_name(), Some("sw"));
        assert_eq!(app.secondary_windows[0].tree.backend_name(), Some("sw"));
        app.secondary_windows.clear();
    });
}

/// The real Direct2D target is made a second time on the same window, then
/// left for GDI.
#[cfg(has_d2d)]
fn direct2d(event_loop: &mut EventLoop<TrayUserEvent>) {
    let reports = Reports::default();
    run(
        event_loop,
        &[RenderBackend::Direct2D, GDI],
        &reports,
        |app, el| {
            fault::fail_frames(RenderBackend::Direct2D, 4);
            frames(app, el, 4);
            let before = app.main.tree.performance_stats().frame_count;
            frames(app, el, 1);
            assert_eq!(app.main.tree.performance_stats().frame_count, before + 1);
            assert_eq!(app.main.tree.backend_name(), Some("d2d"));
            fault::fail_frames(RenderBackend::Direct2D, u32::MAX);
            frames(app, el, 8);
            assert_eq!(app.main.tree.backend_name(), Some("gdi"));
            let before = app.main.tree.performance_stats().frame_count;
            frames(app, el, 1);
            assert_eq!(app.main.tree.performance_stats().frame_count, before + 1);
        },
    );
}
