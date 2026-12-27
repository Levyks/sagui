//! The loop. A browser cannot be waited in, so it turns once for every event, timer and
//! frame of the page, inside the browser's own call.

use super::application::ApplicationHandler;
use super::error::OsError;
use super::event::WindowEvent;
use super::window::{Theme, Window, WindowAttributes, WindowId};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_time::Instant;

/// How often a turn begins anew because of what it did itself, before the page has its
/// turn too.
const PASSES: usize = 4;

/// When the loop turns next, if nothing happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlFlow {
    Poll,
    Wait,
    WaitUntil(Instant),
}

/// What the application is told.
enum Happening {
    Resumed,
    Window(WindowEvent),
    /// There are user events.
    User,
    Waiting,
    Exiting,
}

type App = Box<dyn FnMut(Happening)>;

/// The loop of this module, which has one application.
struct Loop {
    /// The application, while it runs.
    call: RefCell<Option<App>>,
    queue: RefCell<VecDeque<WindowEvent>>,
    /// Somebody further up turns the loop: an event may cause another at once, as when
    /// the application moves the focus.
    turning: Cell<bool>,
    /// There are user events, and a turn for them is on its way.
    posted: Cell<bool>,
    /// The one loop was made.
    made: Cell<bool>,
    exit: Cell<bool>,
    flow: Cell<ControlFlow>,
    timer: Cell<Option<i32>>,
    /// What a timer and a microtask call.
    turn: Closure<dyn FnMut()>,
}

thread_local! {
    static LOOP: Loop = Loop {
        call: RefCell::default(),
        queue: RefCell::default(),
        turning: Cell::new(false),
        posted: Cell::new(false),
        made: Cell::new(false),
        exit: Cell::new(false),
        flow: Cell::new(ControlFlow::Wait),
        timer: Cell::new(None),
        turn: Closure::new(turn),
    };
}

/// Queues an event for the next [`turn`].
pub(crate) fn push(event: WindowEvent) {
    LOOP.with(|this| {
        if !this.exit.get() {
            this.queue.borrow_mut().push_back(event);
        }
    });
}

/// Tells the application what there is, unless that is being done further up.
pub(crate) fn turn() {
    LOOP.with(|this| this.turn());
}

/// Tells the application at once.
pub(crate) fn tell(event: WindowEvent) {
    push(event);
    turn();
}

impl Loop {
    fn turn(&self) {
        if self.turning.get() || self.call.borrow().is_none() {
            return;
        }
        self.turning.set(true);
        if let Some(app) = &mut *self.call.borrow_mut() {
            for _ in 0..PASSES {
                while !self.exit.get()
                    && let Some(event) = self.next()
                {
                    app(Happening::Window(event));
                }
                if !self.exit.get() && self.posted.take() {
                    app(Happening::User);
                }
                if !self.exit.get() {
                    app(Happening::Waiting);
                }
                if self.exit.get() || !self.busy() {
                    break;
                }
            }
            if self.exit.get() {
                app(Happening::Exiting);
            }
        }
        if self.exit.get() {
            // Removes what it has in the page, whose events find nobody.
            self.call.take();
        }
        self.wait();
        self.turning.set(false);
    }

    fn next(&self) -> Option<WindowEvent> {
        self.queue.borrow_mut().pop_front()
    }

    fn busy(&self) -> bool {
        self.posted.get() || !self.queue.borrow().is_empty()
    }

    /// Sets the timer for the time the application gave.
    fn wait(&self) {
        let Some(window) = web_sys::window() else {
            return;
        };
        if let Some(timer) = self.timer.take() {
            window.clear_timeout_with_handle(timer);
        }
        let millis = match self.flow.get() {
            _ if self.exit.get() => return,
            _ if self.busy() => 0,
            ControlFlow::Wait => return,
            ControlFlow::Poll => 0,
            // Up, or the timer fires too early and once more.
            ControlFlow::WaitUntil(at) => {
                let left = at.saturating_duration_since(Instant::now());
                (left.as_secs_f64() * 1000.0).ceil() as i32
            }
        };
        let timer = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            self.turn.as_ref().unchecked_ref(),
            millis,
        );
        self.timer.set(timer.ok());
    }
}

/// The running loop, as the application sees it.
pub struct ActiveEventLoop(());

impl ActiveEventLoop {
    pub fn exit(&self) {
        LOOP.with(|this| this.exit.set(true));
    }

    pub fn set_control_flow(&self, flow: ControlFlow) {
        LOOP.with(|this| this.flow.set(flow));
    }

    pub fn create_window(&self, attributes: WindowAttributes) -> Result<Window, OsError> {
        Window::new(attributes)
    }

    pub fn system_theme(&self) -> Option<Theme> {
        super::window::dark_query().map(|query| super::window::theme(&query))
    }
}

type Mailbox<T> = Arc<Mutex<VecDeque<T>>>;

/// Sends events to the loop.
pub struct EventLoopProxy<T: 'static>(Mailbox<T>);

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
        LOOP.with(|this| {
            if this.exit.get() {
                return Err(EventLoopClosed(event));
            }
            let mut events = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            events.push_back(event);
            drop(events);
            // A turn looks for them itself, and so does the first.
            if !this.posted.replace(true)
                && !this.turning.get()
                && let Some(window) = web_sys::window()
            {
                window.queue_microtask(this.turn.as_ref().unchecked_ref());
            }
            Ok(())
        })
    }
}

pub struct EventLoop<T: 'static>(Mailbox<T>);

impl<T: 'static> EventLoop<T> {
    pub fn with_user_event() -> TypedBuilder<T> {
        TypedBuilder(std::marker::PhantomData)
    }

    pub fn create_proxy(&self) -> EventLoopProxy<T> {
        EventLoopProxy(self.0.clone())
    }

    pub fn set_control_flow(&self, flow: ControlFlow) {
        LOOP.with(|this| this.flow.set(flow));
    }

    /// Runs `app` for as long as the page is there, and returns at once.
    pub fn spawn_app<A: ApplicationHandler<T> + 'static>(self, mut app: A) {
        let call = move |happening| {
            let event_loop = &ActiveEventLoop(());
            match happening {
                Happening::Resumed => app.resumed(event_loop),
                Happening::Window(event) => app.window_event(event_loop, WindowId, event),
                Happening::User => {
                    let events =
                        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
                    for event in events {
                        app.user_event(event_loop, event);
                    }
                }
                Happening::Waiting => app.about_to_wait(event_loop),
                Happening::Exiting => app.exiting(event_loop),
            }
        };
        LOOP.with(|this| {
            this.turning.set(true);
            this.call.borrow_mut().insert(Box::new(call))(Happening::Resumed);
            this.turning.set(false);
            this.turn();
        });
    }
}

/// See [`EventLoop::with_user_event`].
pub struct TypedBuilder<T>(std::marker::PhantomData<T>);

impl<T: 'static> TypedBuilder<T> {
    pub fn build(&mut self) -> Result<EventLoop<T>, OsError> {
        if LOOP.with(|this| this.made.replace(true)) {
            return Err(OsError("a WebAssembly instance runs one application"));
        }
        Ok(EventLoop(Mailbox::default()))
    }
}
