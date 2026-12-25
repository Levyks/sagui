//! Debounced and repeating callbacks on the tree clock. Real hosts and the headless virtual
//! clock drive the same queue, and an idle tree holds no armed timer at all.
use crate::reactive::{ReadSignal, on_cleanup};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use web_time::Duration;

type Callback = Box<dyn FnMut()>;

#[derive(Clone, Copy)]
enum Arm {
    Off,
    /// Called since the last tick. The deadline starts at the next one.
    Called,
    At(Duration),
}

struct Timer {
    delay: Duration,
    arm: Cell<Arm>,
    queued: Cell<bool>,
    disposed: Cell<bool>,
    callback: RefCell<Option<Callback>>,
    /// Set for an [`interval`]: it is armed again after each run, and waits
    /// while this says that the window is hidden.
    repeat: Option<Option<ReadSignal<bool>>>,
}

impl Timer {
    fn paused(&self) -> bool {
        matches!(self.repeat, Some(Some(hidden)) if hidden.get_untracked())
    }

    fn fire(&self) {
        // Stamped after the run, so a late one is followed by a whole delay,
        // never by the runs that were missed.
        self.arm.set(if self.repeat.is_some() {
            Arm::Called
        } else {
            Arm::Off
        });
        // Taken out so the callback may call, cancel or flush its own handle.
        let Some(mut callback) = self.callback.borrow_mut().take() else {
            return;
        };
        callback();
        if !self.disposed.get() {
            *self.callback.borrow_mut() = Some(callback);
        }
    }
}

/// The armed timers of one tree.
#[derive(Clone, Default)]
pub(crate) struct Timers(Rc<RefCell<Vec<Rc<Timer>>>>);

impl Timers {
    pub(crate) fn is_idle(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// Stamps new calls with `now`, runs what is due and returns the next deadline.
    pub(crate) fn tick(&self, now: Duration) -> Option<Duration> {
        if self.is_idle() {
            return None;
        }
        self.stamp(now);
        // Earliest first, ties in call order. Inserted by hand: there are only a
        // few timers, and a sort would be compiled for this alone.
        let mut due: Vec<(Duration, Rc<Timer>)> = Vec::new();
        for timer in self.0.borrow().iter() {
            if let Arm::At(at) = timer.arm.get()
                && at <= now
                && !timer.paused()
            {
                let after = due.partition_point(|(other, _)| *other <= at);
                due.insert(after, (at, timer.clone()));
            }
        }
        for (at, timer) in due {
            // An earlier callback may have cancelled or restarted this one.
            if matches!(timer.arm.get(), Arm::At(current) if current == at) {
                timer.fire();
            }
        }
        self.stamp(now);
        self.0.borrow_mut().retain(|timer| {
            let keep = !matches!(timer.arm.get(), Arm::Off);
            timer.queued.set(keep);
            keep
        });
        self.0
            .borrow()
            .iter()
            .filter_map(|timer| match timer.arm.get() {
                // A paused one must not wake the host again and again.
                Arm::At(at) if !timer.paused() => Some(at),
                _ => None,
            })
            .min()
    }

    fn stamp(&self, now: Duration) {
        for timer in self.0.borrow().iter() {
            if matches!(timer.arm.get(), Arm::Called) {
                timer.arm.set(Arm::At(now + timer.delay));
            }
        }
    }
}

/// A callback that runs once, after calls have stopped for a while.
///
/// Created by [`debounce`]. Clones share one timer.
#[derive(Clone)]
pub struct Debounced {
    timer: Rc<Timer>,
    timers: Timers,
}

impl Debounced {
    /// Starts the delay, or restarts it if the callback is already pending.
    pub fn call(&self) {
        if self.timer.disposed.get() {
            return;
        }
        self.timer.arm.set(Arm::Called);
        if !self.timer.queued.replace(true) {
            self.timers.0.borrow_mut().push(self.timer.clone());
        }
    }

    /// A timer for the tree itself, which no view scope cancels.
    pub(crate) fn detached(
        timers: Timers,
        delay: Duration,
        callback: impl FnMut() + 'static,
    ) -> Self {
        let timer = Rc::new(Timer {
            delay,
            arm: Cell::new(Arm::Off),
            queued: Cell::new(false),
            disposed: Cell::new(false),
            callback: RefCell::new(Some(Box::new(callback))),
            repeat: None,
        });
        Self { timer, timers }
    }

    /// Forgets a pending call.
    pub fn cancel(&self) {
        self.timer.arm.set(Arm::Off);
    }

    /// Runs a pending call now. Does nothing when no call is pending.
    pub fn flush(&self) {
        if !matches!(self.timer.arm.get(), Arm::Off) {
            self.timer.fire();
        }
    }
}

/// Runs `callback` once, `delay` after the latest [`Debounced::call`].
///
/// The delay is measured on the tree's clock, from the first tick after the
/// call, so headless tests drive it with virtual time. Nothing is scheduled
/// until the first call. Removing the view that created it cancels it.
///
/// # Panics
///
/// Panics outside a mounted view.
pub fn debounce(delay: Duration, callback: impl FnMut() + 'static) -> Debounced {
    start(delay, Box::new(callback), None, "debounce")
}

/// Runs `callback` every `duration`, for as long as the view that made it is
/// there.
///
/// The time is measured on the tree's clock, from the first tick after the call,
/// so headless tests drive it with virtual time. While the window is minimised
/// or the page hidden it does not run; seen again, it runs once if it is due,
/// however many periods passed. A late run is followed by a whole `duration`.
///
/// ```
/// use sagui_core::{reactive::signal, timer::interval};
/// use std::time::Duration;
///
/// // Called while a view is being built.
/// fn clock() {
///     let ticks = signal(0);
///     interval(Duration::from_secs(1), move || ticks.update(|n| *n += 1));
/// }
/// ```
///
/// # Panics
///
/// Panics outside a mounted view.
pub fn interval(duration: Duration, callback: impl FnMut() + 'static) {
    let hidden = crate::host::window_hidden();
    // Zero would run on every tick without end.
    let duration = duration.max(Duration::from_millis(1));
    start(duration, Box::new(callback), Some(hidden), "interval").call();
}

fn start(
    delay: Duration,
    callback: Callback,
    repeat: Option<Option<ReadSignal<bool>>>,
    what: &str,
) -> Debounced {
    let Some(timers) = crate::host::timers() else {
        panic!("create {what}() while a view is mounted");
    };
    let timer = Rc::new(Timer {
        delay,
        arm: Cell::new(Arm::Off),
        queued: Cell::new(false),
        disposed: Cell::new(false),
        callback: RefCell::new(Some(callback)),
        repeat,
    });
    let owned = Rc::downgrade(&timer);
    let registered = on_cleanup(move || {
        if let Some(timer) = owned.upgrade() {
            timer.disposed.set(true);
            timer.arm.set(Arm::Off);
            let callback = timer.callback.borrow_mut().take();
            drop(callback);
        }
    });
    assert!(registered, "create {what}() while a view is mounted");
    Debounced { timer, timers }
}
