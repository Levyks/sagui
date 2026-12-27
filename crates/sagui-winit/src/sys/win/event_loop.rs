//! The loop over the messages of the thread.

use super::application::ApplicationHandler;
use super::error::OsError;
use super::event::WindowEvent;
use super::theme;
use super::window::{MonitorHandle, Theme, Window, WindowAttributes, WindowId};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use web_time::Instant;
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Ole::OleInitialize;
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer,
    TIMER_ALL_ACCESS,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_MESSAGE, MSG,
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostMessageW,
    QS_ALLINPUT, RegisterClassExW, TranslateMessage, WM_APP, WM_PAINT, WM_QUIT, WNDCLASSEXW,
};

/// Posted to the loop's own window when there are user events.
const WAKE: u32 = WM_APP + 1;

/// When the loop turns next, if nothing happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlFlow {
    Poll,
    Wait,
    WaitUntil(Instant),
}

/// What the application is told.
pub(super) enum Happening {
    Resumed,
    Window(WindowId, WindowEvent),
    /// There are user events.
    User,
    Waiting,
    Exiting,
}

type Call = *mut dyn FnMut(Happening);

/// The loop of this thread. Windows calls a window's procedure from anywhere, also from
/// inside a call the application makes, so what happens goes through a queue.
struct Loop {
    /// The application, while it runs.
    call: Cell<Option<Call>>,
    queue: RefCell<VecDeque<Happening>>,
    /// Somebody further up is emptying the queue.
    telling: Cell<bool>,
    exit: Cell<bool>,
    flow: Cell<ControlFlow>,
    /// A panic cannot cross Windows. The loop raises it again.
    panic: RefCell<Option<Box<dyn Any + Send>>>,
}

thread_local! {
    static LOOP: Loop = const {
        Loop {
            call: Cell::new(None),
            queue: RefCell::new(VecDeque::new()),
            telling: Cell::new(false),
            exit: Cell::new(false),
            flow: Cell::new(ControlFlow::Wait),
            panic: RefCell::new(None),
        }
    };
}

/// Tells the application, now or as soon as what it is doing is done.
pub(super) fn tell(happening: Happening) {
    // Windows may still send something while the thread ends.
    let _ = LOOP.try_with(|this| {
        let Some(call) = this.call.get() else {
            return;
        };
        this.queue.borrow_mut().push_back(happening);
        if this.telling.replace(true) {
            return;
        }
        loop {
            let next = this.queue.borrow_mut().pop_front();
            let Some(next) = next else {
                break;
            };
            // SAFETY: `run` takes the pointer away before what it points to is gone, and
            // `telling` keeps this from being called within itself.
            let told = catch_unwind(AssertUnwindSafe(|| unsafe { (*call)(next) }));
            if let Err(panic) = told {
                *this.panic.borrow_mut() = Some(panic);
                this.exit.set(true);
                this.queue.borrow_mut().clear();
            }
        }
        this.telling.set(false);
    });
}

pub(super) fn window_event(id: WindowId, event: WindowEvent) {
    tell(Happening::Window(id, event));
}

/// The running loop, as the application sees it.
pub struct ActiveEventLoop(());

impl ActiveEventLoop {
    pub fn exit(&self) {
        LOOP.with(|this| this.exit.set(true));
    }

    pub fn exiting(&self) -> bool {
        LOOP.with(|this| this.exit.get())
    }

    pub fn set_control_flow(&self, flow: ControlFlow) {
        LOOP.with(|this| this.flow.set(flow));
    }

    pub fn control_flow(&self) -> ControlFlow {
        LOOP.with(|this| this.flow.get())
    }

    pub fn create_window(&self, attributes: WindowAttributes) -> Result<Window, OsError> {
        Window::new(attributes)
    }

    pub fn system_theme(&self) -> Option<Theme> {
        Some(theme::system())
    }

    pub fn available_monitors(&self) -> impl Iterator<Item = MonitorHandle> + use<> {
        MonitorHandle::all().into_iter()
    }

    pub fn primary_monitor(&self) -> Option<MonitorHandle> {
        Some(MonitorHandle::primary())
    }
}

/// What other threads and the loop share.
struct Mailbox<T> {
    events: Mutex<VecDeque<T>>,
    /// A wake is on its way.
    posted: AtomicBool,
    /// The loop's own window, or zero once it is gone.
    window: Mutex<isize>,
}

impl<T> Mailbox<T> {
    fn take(&self) -> VecDeque<T> {
        // First: what comes from here on posts again.
        self.posted.store(false, Ordering::Release);
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *events)
    }
}

/// Sends events to the loop from any thread.
pub struct EventLoopProxy<T: 'static>(Arc<Mailbox<T>>);

impl<T> Clone for EventLoopProxy<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// The loop is gone. The event comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventLoopClosed<T>(pub T);

impl<T> EventLoopProxy<T> {
    pub fn send_event(&self, event: T) -> Result<(), EventLoopClosed<T>> {
        // Held to the end, so that the window is there when it is written to.
        let window = self.0.window.lock().unwrap_or_else(PoisonError::into_inner);
        if *window == 0 {
            return Err(EventLoopClosed(event));
        }
        let mut events = self.0.events.lock().unwrap_or_else(PoisonError::into_inner);
        events.push_back(event);
        std::mem::drop(events);
        if !self.0.posted.swap(true, Ordering::AcqRel) {
            // SAFETY: a message without pointers to a window of this process.
            let posted = unsafe { PostMessageW(*window as HWND, WAKE, 0, 0) };
            if posted == 0 {
                // The queue of the thread is full: the next event tries again.
                self.0.posted.store(false, Ordering::Release);
            }
        }
        Ok(())
    }
}

pub struct EventLoop<T: 'static> {
    mailbox: Arc<Mailbox<T>>,
    /// High resolution, where Windows has them; else zero.
    timer: HANDLE,
}

impl<T: 'static> EventLoop<T> {
    pub fn with_user_event() -> TypedBuilder<T> {
        TypedBuilder(std::marker::PhantomData)
    }

    pub fn create_proxy(&self) -> EventLoopProxy<T> {
        EventLoopProxy(self.mailbox.clone())
    }

    pub fn set_control_flow(&self, flow: ControlFlow) {
        LOOP.with(|this| this.flow.set(flow));
    }

    pub fn run_app<A: ApplicationHandler<T>>(mut self, app: &mut A) -> Result<(), OsError> {
        self.run_app_on_demand(app)
    }

    /// [`run_app`](Self::run_app) that can be called again.
    pub fn run_app_on_demand<A: ApplicationHandler<T>>(
        &mut self,
        app: &mut A,
    ) -> Result<(), OsError> {
        let mailbox = self.mailbox.clone();
        run(self.timer, &mut |happening| {
            let event_loop = &ActiveEventLoop(());
            match happening {
                Happening::Resumed => app.resumed(event_loop),
                Happening::Window(id, event) => app.window_event(event_loop, id, event),
                Happening::User => {
                    for event in mailbox.take() {
                        app.user_event(event_loop, event);
                    }
                }
                Happening::Waiting => app.about_to_wait(event_loop),
                Happening::Exiting => app.exiting(event_loop),
            }
        });
        Ok(())
    }
}

impl<T> Drop for EventLoop<T> {
    fn drop(&mut self) {
        let mut window = self
            .mailbox
            .window
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the window `start` made on this thread.
        unsafe { DestroyWindow(*window as HWND) };
        *window = 0;
    }
}

/// See [`EventLoop::with_user_event`].
pub struct TypedBuilder<T>(std::marker::PhantomData<T>);

impl<T: 'static> TypedBuilder<T> {
    /// Any thread may have a loop here.
    pub fn with_any_thread(&mut self, _: bool) -> &mut Self {
        self
    }

    pub fn build(&mut self) -> Result<EventLoop<T>, OsError> {
        let window = start()?;
        // SAFETY: no pointers but nulls. The handle lives as long as the process.
        let timer = unsafe {
            CreateWaitableTimerExW(
                std::ptr::null(),
                std::ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            )
        };
        Ok(EventLoop {
            mailbox: Arc::new(Mailbox {
                events: Mutex::default(),
                posted: AtomicBool::new(false),
                window: Mutex::new(window as isize),
            }),
            timer,
        })
    }
}

/// Prepares the process and the thread, and makes the window that user events wake.
fn start() -> Result<HWND, OsError> {
    let class = super::wide("sagui loop");
    // SAFETY: the strings live through the calls, and the procedure is a function.
    unsafe {
        // Fails when a manifest says so already.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Files are dropped through OLE.
        OleInitialize(null_mut());
        let instance = GetModuleHandleW(std::ptr::null());
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wake),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        });
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            null_mut(),
        );
        if window.is_null() {
            Err(OsError::last())
        } else {
            Ok(window)
        }
    }
}

unsafe extern "system" fn wake(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WAKE {
        tell(Happening::User);
        return 0;
    }
    // SAFETY: passes on what was given.
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// Turns the loop until the application asks to exit.
fn run(timer: HANDLE, call: &mut dyn FnMut(Happening)) {
    let this = |f: &dyn Fn(&Loop)| LOOP.with(f);
    // SAFETY: only the lifetime changes. `call` outlives its use: it is taken away below,
    // before this returns, and nothing here unwinds before that.
    let call: Call = unsafe { std::mem::transmute(call as *mut dyn FnMut(Happening)) };
    this(&|l| {
        l.exit.set(false);
        l.flow.set(ControlFlow::Wait);
        l.call.set(Some(call));
    });
    tell(Happening::Resumed);
    let exits = || LOOP.with(|l| l.exit.get());
    while !exits() {
        answer();
        if exits() {
            break;
        }
        tell(Happening::Waiting);
        if exits() {
            break;
        }
        pause(timer);
    }
    tell(Happening::Exiting);
    this(&|l| {
        l.call.set(None);
        l.queue.borrow_mut().clear();
    });
    let panic = LOOP.with(|l| l.panic.borrow_mut().take());
    if let Some(panic) = panic {
        resume_unwind(panic);
    }
}

/// Answers the messages there are. A window that draws all the time always has one more
/// to draw, so a drawn frame ends it: timers and other windows have their turn.
fn answer() {
    // SAFETY: a MSG is plain data, and the calls get one that is valid.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while !LOOP.with(|l| l.exit.get())
            && PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0
        {
            if message.message == WM_QUIT {
                LOOP.with(|l| l.exit.set(true));
                return;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
            if message.message == WM_PAINT {
                return;
            }
        }
    }
}

/// Waits for a message or for the time the application gave.
fn pause(timer: HANDLE) {
    let (mut handles, mut millis) = (0, INFINITE);
    match LOOP.with(|l| l.flow.get()) {
        ControlFlow::Wait => {}
        ControlFlow::Poll => return,
        ControlFlow::WaitUntil(at) => {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            // Relative times are negative, in steps of 100 ns.
            let due = -i64::try_from(left.as_nanos() / 100)
                .unwrap_or(i64::MAX)
                .max(1);
            // The wait below has the tick of the system, which is up to 16 ms.
            // SAFETY: `timer` is null or a timer, and `due` lives through the call.
            let set = !timer.is_null()
                && unsafe { SetWaitableTimer(timer, &due, 0, None, std::ptr::null(), 0) } != 0;
            if set {
                handles = 1;
            } else {
                millis = left.as_millis().min(u128::from(INFINITE - 2)) as u32 + 1;
            }
        }
    }
    // SAFETY: `handles` says how many of the one handle to read.
    unsafe {
        MsgWaitForMultipleObjectsEx(handles, &timer, millis, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}
