//! Frames and timers while Windows runs a message loop of its own. The loops
//! are only announced here, by the messages that start and end them, and
//! `about_to_wait` is kept from the handler as winit keeps it then. Nothing is
//! painted by Windows, so the frames seen are the ones the handler draws.

use super::*;
use crate::modal::{active, timer_runs};
use crate::sys::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SendMessageW, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE,
};

const FRAMES: u64 = 3;

fn send(window: &Window, message: u32) {
    let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
        panic!("not a Win32 window");
    };
    // SAFETY: a window of this thread.
    unsafe { SendMessageW(handle.hwnd.get() as _, message, 0, 0) };
}

fn debounce(tree: &mut UiTree) -> Rc<Cell<bool>> {
    let fired = Rc::new(Cell::new(false));
    let done = fired.clone();
    tree.mount(move |tree| {
        sagui_core::timer::debounce(Duration::from_millis(40), move || done.set(true)).call();
        ().build(tree)
    });
    fired
}

struct Case {
    app: WinitAppHandler,
    enter: u32,
    exit: u32,
    secondary: bool,
    frames: u64,
    /// The frames the tree had drawn when last looked.
    drawn: u64,
    fired: Rc<Cell<bool>>,
    /// After the loop: what must not run, and until when to look.
    after: Option<(Rc<Cell<bool>>, Instant)>,
    completed: bool,
    deadline: Instant,
}

impl Case {
    /// The window the frames are of.
    fn parts(&mut self) -> (&mut UiTree, &mut FrameSchedule, Arc<Window>) {
        match self.app.secondary_windows.first_mut() {
            Some(w) if self.secondary => (&mut w.tree, &mut w.schedule, w.window.clone().unwrap()),
            _ => (
                &mut self.app.main.tree,
                &mut self.app.main.schedule,
                self.app.main.window.clone().unwrap(),
            ),
        }
    }
}

impl ApplicationHandler<TrayUserEvent> for Case {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.app.initialized {
            return;
        }
        self.app.resumed(el);
        if self.secondary {
            self.app.spawn_secondary_window(
                el,
                sagui_core::tree::NewWindowRequest {
                    remember: None,
                    title: "Detail".into(),
                    size: Size::new(240., 160.),
                    builder: Box::new(|tree| Probe::Secondary.build(tree)),
                },
            );
        }
        // Every window is painted once, so that none has anything new to show.
        let main = self.app.main.window.clone().unwrap();
        let (_, _, window) = self.parts();
        for id in [main.id(), window.id()] {
            self.app.window_event(el, id, WindowEvent::RedrawRequested);
        }
        // A window that goes away never says its loop ended.
        send(&window, self.enter);
        assert!(active());
        self.app.about_to_wait(el);
        assert!(!active() && !timer_runs());

        send(&window, self.enter);
        // Nothing to come, so nothing to wake for.
        self.app.user_event(el, TrayUserEvent::ReactiveWake);
        assert!(!timer_runs());
        let (tree, schedule, _) = self.parts();
        let fired = debounce(tree);
        let drawn = tree.performance_stats().frame_count;
        schedule.presented(Some(Duration::ZERO));
        self.drawn = drawn;
        self.fired = fired;
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: TrayUserEvent) {
        self.app.user_event(el, event);
        if self.completed || self.after.is_some() {
            return;
        }
        let frames = self.frames;
        let last = self.drawn;
        let (tree, schedule, window) = self.parts();
        // The frames are drawn by the handler itself, on its timer.
        let drawn = tree.performance_stats().frame_count;
        if frames < FRAMES && drawn > last {
            if frames + 1 < FRAMES {
                schedule.presented(Some(Duration::ZERO));
            }
            (self.frames, self.drawn) = (frames + 1, drawn);
        }
        if self.frames == FRAMES && self.fired.get() {
            if self.secondary {
                // Closed while the loop still runs.
                self.app.send_ime(el, window.id(), "close");
                assert!(self.app.secondary_windows.is_empty());
            }
            let main = self.app.main.window.clone().unwrap();
            send(&main, self.exit);
            assert!(!active() && !timer_runs());
            let fired = debounce(&mut self.app.main.tree);
            self.app.main.schedule.presented(Some(Duration::ZERO));
            self.after = Some((fired, Instant::now() + Duration::from_millis(150)));
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.completed {
            return;
        }
        assert!(
            Instant::now() < self.deadline,
            "no frame or timer in the loop: {} frames, timer fired: {}",
            self.frames,
            self.fired.get()
        );
        let Some((fired, until)) = &self.after else {
            el.set_control_flow(ControlFlow::WaitUntil(self.deadline));
            return;
        };
        if Instant::now() < *until {
            el.set_control_flow(ControlFlow::WaitUntil(*until));
            return;
        }
        assert!(!fired.get() && self.app.main.schedule.deadline.is_some());
        assert!(!timer_runs());
        self.completed = true;
        self.app.user_event(el, TrayUserEvent::Shutdown);
    }
}

pub(super) fn cases(event_loop: &mut EventLoop<TrayUserEvent>) {
    for (enter, exit, secondary) in [
        (WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, false),
        (WM_ENTERMENULOOP, WM_EXITMENULOOP, true),
    ] {
        let mut app = WinitAppHandler::new(
            AppConfig::default(),
            Some(Box::new(|tree| Probe::Secondary.build(tree))),
            vec![RenderBackend::Software],
            event_loop.create_proxy(),
        );
        app.hidden = true;
        let mut case = Case {
            app,
            enter,
            exit,
            secondary,
            frames: 0,
            drawn: 0,
            fired: Default::default(),
            after: None,
            completed: false,
            deadline: Instant::now() + Duration::from_secs(10),
        };
        event_loop.run_app_on_demand(&mut case).unwrap();
        assert!(case.completed);
    }
}
