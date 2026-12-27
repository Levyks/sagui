//! Futures that answer on the UI thread, without a runtime.
//!
//! A future is polled where it was started. Its waker posts through the
//! [`UiDispatcher`], so this works on the desktop, on Android and in the browser.
//! [`set_spawner`] hands the futures to another executor instead, such as tokio's.
//! `load` and `task` of the widgets are built on [`start`].
use crate::platform::UiDispatcher;
#[cfg(not(target_arch = "wasm32"))]
use std::{any::Any, sync::Mutex};
use std::{
    cell::RefCell,
    future::Future,
    marker::PhantomData,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    pin::Pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

/// `Send` on native targets, where a future may run on another thread. Nothing
/// in the browser, where futures around `fetch` cannot move between threads.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + ?Sized> MaybeSend for T {}

/// `Send` on native targets, where a future may run on another thread. Nothing
/// in the browser, where futures around `fetch` cannot move between threads.
#[cfg(target_arch = "wasm32")]
pub trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSend for T {}

/// What [`set_spawner`] is given to run.
pub type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

type Spawner = Rc<dyn Fn(BoxFuture)>;

/// What is kept on the UI thread for a running future.
enum Slot {
    /// Polled here. `None` while it is being polled.
    Here {
        future: Option<Pin<Box<dyn Future<Output = ()>>>>,
        wake: Arc<Woken>,
    },
    /// Runs on a spawner; the answer comes back to this.
    #[cfg(not(target_arch = "wasm32"))]
    Away(Box<dyn FnOnce(Box<dyn Any + Send>)>),
}

thread_local! {
    static TASKS: RefCell<Vec<(usize, Slot)>> = const { RefCell::new(Vec::new()) };
    static SPAWNER: RefCell<Option<Spawner>> = const { RefCell::new(None) };
}

fn take_task(tasks: &mut Vec<(usize, Slot)>, id: usize) -> Option<Slot> {
    let pos = tasks.iter().position(|(k, _)| *k == id)?;
    Some(tasks.swap_remove(pos).1)
}

static NEXT: AtomicUsize = AtomicUsize::new(1);

/// Runs the futures of this thread's views somewhere else from now on. It is
/// what [`App::spawner`](crate::app::App::spawner) calls. Answers still arrive
/// on the UI thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn set_spawner(spawn: impl Fn(BoxFuture) + 'static) {
    SPAWNER.with(|spawner| *spawner.borrow_mut() = Some(Rc::new(spawn)));
}

/// Whether [`set_spawner`] was called on this thread, so that no answer can be
/// there when [`start`] returns.
pub fn has_spawner() -> bool {
    SPAWNER.with(|spawner| spawner.borrow().is_some())
}

/// A running future. Dropping it stops the future and forgets its answer.
#[must_use = "dropping a task stops it"]
pub struct Task {
    id: usize,
    #[cfg(not(target_arch = "wasm32"))]
    stop: Option<Arc<Stop>>,
    /// Belongs to the UI thread.
    local: PhantomData<Rc<()>>,
}

impl Drop for Task {
    fn drop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(stop) = &self.stop {
            stop.stop();
        }
        // Dropped outside the borrow: it may run code of the application, which
        // may write signals and start or stop other tasks.
        let slot = TASKS
            .try_with(|tasks| take_task(&mut tasks.borrow_mut(), self.id))
            .ok()
            .flatten();
        drop_quietly(slot);
    }
}

/// A panic in a destructor must not leave the caller half done.
fn drop_quietly<T>(value: T) {
    let _ = catch_unwind(AssertUnwindSafe(|| drop(value)));
}

/// Runs `future` and gives its answer to `done` on this thread, or `None` if the
/// future panicked. Without a spawner it is polled once right here, so a future
/// that is ready at once has called `done` before this returns, and there is no
/// task. Reads of signals in the future are not tracked.
pub fn start<F>(
    dispatcher: &UiDispatcher,
    future: F,
    done: impl FnOnce(Option<F::Output>) + 'static,
) -> Option<Task>
where
    F: Future + MaybeSend + 'static,
    F::Output: MaybeSend + 'static,
{
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(spawn) = SPAWNER.with(|spawner| spawner.borrow().clone()) {
        return Some(start_away(id, &spawn, dispatcher.clone(), future, done));
    }
    let future = Caught(Some(Box::pin(future)));
    let wake = Arc::new(Woken {
        id,
        dispatcher: dispatcher.clone(),
        queued: AtomicBool::new(false),
    });
    TASKS.with(|tasks| {
        let future = Some(Box::pin(async move { done(future.await) }) as _);
        tasks.borrow_mut().push((id, Slot::Here { future, wake }));
    });
    poll(id);
    TASKS
        .with(|tasks| tasks.borrow().iter().any(|(k, _)| *k == id))
        .then_some(Task {
            id,
            #[cfg(not(target_arch = "wasm32"))]
            stop: None,
            local: PhantomData,
        })
}

/// Polls a task of this thread, if it is still there.
fn poll(id: usize) {
    let taken = TASKS
        .try_with(|tasks| {
            match tasks
                .borrow_mut()
                .iter_mut()
                .find(|(k, _)| *k == id)
                .map(|(_, v)| v)
            {
                Some(Slot::Here { future, wake }) => {
                    // A wake during the poll below asks for one more.
                    wake.queued.store(false, Ordering::Release);
                    future.take().map(|future| (future, wake.clone()))
                }
                _ => None,
            }
        })
        .ok()
        .flatten();
    let Some((mut future, wake)) = taken else {
        return;
    };
    let waker = Waker::from(wake);
    let result = catch_unwind(AssertUnwindSafe(|| {
        crate::reactive::untracked(|| future.as_mut().poll(&mut Context::from_waker(&waker)))
    }));
    match result {
        Ok(Poll::Pending) => {
            // Put back, unless the task was stopped while it ran.
            let stopped = TASKS.with(|tasks| {
                match tasks
                    .borrow_mut()
                    .iter_mut()
                    .find(|(k, _)| *k == id)
                    .map(|(_, v)| v)
                {
                    Some(Slot::Here { future: slot, .. }) => {
                        *slot = Some(future);
                        None
                    }
                    _ => Some(future),
                }
            });
            drop_quietly(stopped);
        }
        finished => {
            let slot = TASKS.with(|tasks| take_task(&mut tasks.borrow_mut(), id));
            drop_quietly(slot);
            drop_quietly(future);
            // Only `done` can panic here: the future itself is caught.
            if let Err(panic) = finished {
                resume_unwind(panic);
            }
        }
    }
}

/// The waker of a future polled on the UI thread.
struct Woken {
    id: usize,
    dispatcher: UiDispatcher,
    /// Whether a poll is already on its way.
    queued: AtomicBool,
}

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        if !self.queued.swap(true, Ordering::AcqRel) {
            let id = self.id;
            self.dispatcher.post(move || poll(id));
        }
    }
}

/// Answers `None` where the future panics, which the panic hook has reported.
struct Caught<F>(Option<Pin<Box<F>>>);

impl<F: Future> Future for Caught<F> {
    type Output = Option<F::Output>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Some(future) = self.0.as_mut() else {
            return Poll::Pending;
        };
        let result = catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx)));
        match result {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(value)) => {
                drop_quietly(self.0.take());
                Poll::Ready(Some(value))
            }
            Err(_) => {
                drop_quietly(self.0.take());
                Poll::Ready(None)
            }
        }
    }
}

/// Tells a future on a spawner that nobody wants its answer.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Stop {
    stopped: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Stop {
    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        let waker = self.waker.lock().unwrap().take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// The future given to a spawner.
#[cfg(not(target_arch = "wasm32"))]
struct Away<F: Future>
where
    F::Output: Send + 'static,
{
    future: Caught<F>,
    stop: Arc<Stop>,
    /// Gone once the answer is sent.
    reply: Option<(usize, UiDispatcher)>,
}

#[cfg(not(target_arch = "wasm32"))]
impl<F: Future> Away<F>
where
    F::Output: Send + 'static,
{
    fn send(&mut self, value: Option<F::Output>) {
        let Some((id, dispatcher)) = self.reply.take() else {
            return;
        };
        if !self.stop.stopped.load(Ordering::Acquire) {
            dispatcher.post(move || arrive(id, Box::new(value)));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl<F: Future> Future for Away<F>
where
    F::Output: Send + 'static,
{
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let stopped = {
            let mut waker = self.stop.waker.lock().unwrap();
            *waker = Some(cx.waker().clone());
            // Looked at under the lock, so that `stop` cannot slip between.
            self.stop.stopped.load(Ordering::Acquire)
        };
        if stopped {
            drop_quietly(self.future.0.take());
            return Poll::Ready(());
        }
        match Pin::new(&mut self.future).poll(cx) {
            Poll::Ready(value) => {
                self.send(value);
                Poll::Ready(())
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

/// An executor that drops a future it has not finished, as one that shuts down
/// does, must not leave the view waiting for ever.
#[cfg(not(target_arch = "wasm32"))]
impl<F: Future> Drop for Away<F>
where
    F::Output: Send + 'static,
{
    fn drop(&mut self) {
        self.send(None);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn start_away<F>(
    id: usize,
    spawn: &Spawner,
    dispatcher: UiDispatcher,
    future: F,
    done: impl FnOnce(Option<F::Output>) + 'static,
) -> Task
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let done: Box<dyn FnOnce(Box<dyn Any + Send>)> = Box::new(move |value| {
        if let Ok(value) = value.downcast::<Option<F::Output>>() {
            done(*value);
        }
    });
    TASKS.with(|tasks| tasks.borrow_mut().push((id, Slot::Away(done))));
    let stop = Arc::new(Stop::default());
    spawn(Box::pin(Away {
        future: Caught(Some(Box::pin(future))),
        stop: stop.clone(),
        reply: Some((id, dispatcher)),
    }));
    Task {
        id,
        stop: Some(stop),
        local: PhantomData,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn arrive(id: usize, value: Box<dyn Any + Send>) {
    let slot = TASKS
        .try_with(|tasks| take_task(&mut tasks.borrow_mut(), id))
        .ok()
        .flatten();
    if let Some(Slot::Away(done)) = slot {
        done(value);
    }
}
