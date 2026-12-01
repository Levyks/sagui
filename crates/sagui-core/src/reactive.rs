//! Thread-local arena-backed `Copy` reactive signals (`RwSignal<T>`).

use crate::id::SignalId;
pub use rustc_hash::FxHashSet;
use slotmap::SlotMap;
use std::any::Any;
use std::cell::RefCell;
use std::marker::PhantomData;

struct SignalEntry {
    value: Box<dyn Any>,
    version: u64,
}

#[derive(Default)]
struct ReactiveRuntime {
    signals: SlotMap<SignalId, SignalEntry>,
    /// Stack of currently-recording dependency sets (for reactive reads).
    tracking_stack: Vec<FxHashSet<SignalId>>,
    /// Monotonic counter incremented on every signal mutation (multi-window safe).
    global_epoch: u64,
}

thread_local! {
    static RUNTIME: RefCell<ReactiveRuntime> = RefCell::new(ReactiveRuntime::default());
}

/// A lightweight `Copy` handle to a reactive value stored in the thread-local runtime.
pub struct RwSignal<T: 'static> {
    id: SignalId,
    _marker: PhantomData<fn() -> T>,
}

impl<T: 'static> Clone for RwSignal<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for RwSignal<T> {}

impl<T: 'static> PartialEq for RwSignal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: 'static> Eq for RwSignal<T> {}

impl<T: 'static> std::fmt::Debug for RwSignal<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("RwSignal").field(&self.id).finish()
    }
}

impl<T: 'static> RwSignal<T> {
    /// Creates a new reactive signal initialized with `value`.
    pub fn new(value: T) -> Self {
        let id = RUNTIME.with(|rt| {
            rt.borrow_mut().signals.insert(SignalEntry {
                value: Box::new(value),
                version: 0,
            })
        });
        Self {
            id,
            _marker: PhantomData,
        }
    }

    #[inline]
    pub fn id(self) -> SignalId {
        self.id
    }

    /// Reads the value by reference and registers a reactive dependency if tracking is active.
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        RUNTIME.with(|rt| {
            let mut rt = rt.borrow_mut();
            if let Some(deps) = rt.tracking_stack.last_mut() {
                deps.insert(self.id);
            }
            let entry = rt
                .signals
                .get(self.id)
                .expect("RwSignal accessed after disposal");
            let val = entry
                .value
                .downcast_ref::<T>()
                .expect("RwSignal type mismatch");
            f(val)
        })
    }

    /// Clones and returns the current value, registering a reactive dependency if tracking is active.
    pub fn get(self) -> T
    where
        T: Clone,
    {
        self.with(Clone::clone)
    }

    /// Replaces the signal's value and marks it dirty.
    pub fn set(self, value: T) {
        self.update(|slot| *slot = value);
    }

    /// Mutates the signal's value in place and bumps the global reactive epoch.
    pub fn update(self, f: impl FnOnce(&mut T)) {
        RUNTIME.with(|rt| {
            let mut rt = rt.borrow_mut();
            let next_epoch = rt.global_epoch + 1;
            if let Some(entry) = rt.signals.get_mut(self.id) {
                let val = entry
                    .value
                    .downcast_mut::<T>()
                    .expect("RwSignal type mismatch");
                f(val);
                entry.version = next_epoch;
                rt.global_epoch = next_epoch;
            }
        });
    }
}

/// Runs `f` while recording every `SignalId` read during its execution.
pub fn track_reads<R>(f: impl FnOnce() -> R) -> (R, FxHashSet<SignalId>) {
    RUNTIME.with(|rt| rt.borrow_mut().tracking_stack.push(FxHashSet::default()));
    let result = f();
    let deps = RUNTIME.with(|rt| rt.borrow_mut().tracking_stack.pop().unwrap_or_default());
    (result, deps)
}

/// Returns the current global mutation epoch (monotonically increasing).
pub fn current_epoch() -> u64 {
    RUNTIME.with(|rt| rt.borrow().global_epoch)
}

/// Returns all signals whose version is strictly greater than `since_epoch` (non-destructive,
/// so multiple `UiTree` windows each see every update independently).
pub fn dirty_signals_since(since_epoch: u64) -> (u64, Vec<SignalId>) {
    RUNTIME.with(|rt| {
        let rt = rt.borrow();
        if rt.global_epoch <= since_epoch {
            return (rt.global_epoch, Vec::new());
        }
        let dirty = rt
            .signals
            .iter()
            .filter_map(|(id, entry)| (entry.version > since_epoch).then_some(id))
            .collect();
        (rt.global_epoch, dirty)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_copy_get_set_and_track() {
        let before = current_epoch();
        let count = RwSignal::new(10);
        let (text, deps) = track_reads(|| format!("count={}", count.get()));
        assert_eq!(text, "count=10");
        assert!(deps.contains(&count.id()));

        count.update(|v| *v += 5);
        assert_eq!(count.get(), 15);
        let (after, dirty) = dirty_signals_since(before);
        assert!(after > before);
        assert!(dirty.contains(&count.id()));
    }
}
