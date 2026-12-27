//! Thread-local arena-backed `Copy` reactive signals (`RwSignal<T>`, `ReadSignal<T>`,
//! `WriteSignal<T>`, `Memo<T>`, `Effect`, `SignalSlice<S, T>`, and `ValidatedSignal<T>`).

use crate::localization::{Localization, Message};

mod binding;
pub use binding::{Bind, Binding, FormModel, Store, store};

use crate::id::SignalId;
pub use rustc_hash::FxHashSet;
use slotmap::{Key, KeyData, SlotMap, new_key_type};
use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::{Rc, Weak};

new_key_type! {
    /// Arena key for a registered reactive [`Effect`].
    pub struct EffectId;
}

const MAX_DIRTY_LOG: usize = 4096;
const MAX_EFFECT_ROUNDS: usize = 100;

#[derive(Default)]
struct Pending {
    queue: VecDeque<KeyData>,
    live: crate::map::Set<KeyData>,
}

impl Pending {
    fn push(&mut self, key: KeyData) {
        if self.live.insert(key) {
            self.queue.push_back(key);
        }
    }

    fn pop(&mut self) -> Option<KeyData> {
        self.queue.pop_front().inspect(|key| {
            self.live.remove(key);
        })
    }

    fn remove(&mut self, key: KeyData) {
        if self.live.remove(&key) {
            self.queue.retain(|&pending| pending != key);
        }
    }
}

#[inline(never)]
fn replace_edges(
    index: &mut crate::map::Map<SignalId, crate::map::Set<KeyData>>,
    dependent: KeyData,
    previous: &FxHashSet<SignalId>,
    next: &FxHashSet<SignalId>,
) {
    for source in previous.difference(next) {
        if let Some(edges) = index.get_mut(source) {
            edges.remove(&dependent);
            if edges.is_empty() {
                index.remove(source);
            }
        }
    }
    for source in next.difference(previous) {
        index.or_default(*source).insert(dependent);
    }
}

type SignalValue = Rc<RefCell<dyn Any>>;
type MemoCompute = crate::held::BoxFn<dyn FnMut(&mut dyn Any) -> bool>;

enum SignalKind {
    State,
    Memo {
        compute: Option<MemoCompute>,
        deps: FxHashSet<SignalId>,
        last_checked_epoch: u64,
    },
}

struct SignalEntry {
    value: SignalValue,
    kind: SignalKind,
    version: u64,
}

struct EffectEntry {
    callback: crate::held::BoxFn<dyn FnMut()>,
    deps: FxHashSet<SignalId>,
}

#[derive(Default)]
struct ReactiveRuntime {
    signals: SlotMap<SignalId, SignalEntry>,
    effects: SlotMap<EffectId, EffectEntry>,
    observers: crate::map::Map<SignalId, Vec<Weak<dyn Fn()>>>,
    write_observers: Vec<Weak<dyn Fn()>>,
    memo_dependents: crate::map::Map<SignalId, crate::map::Set<KeyData>>,
    effect_dependents: crate::map::Map<SignalId, crate::map::Set<KeyData>>,
    pending_memos: Pending,
    pending_effects: Pending,
    refreshing_memos: FxHashSet<SignalId>,
    flushing_effects: bool,
    /// Stack of currently-recording dependency sets (for reactive reads).
    tracking_stack: Vec<FxHashSet<SignalId>>,
    /// The signal in the last of these sets that was read last. A filter reads the same
    /// one for every row.
    last_read: Option<SignalId>,
    /// Monotonic counter incremented on every signal mutation (multi-window safe).
    global_epoch: u64,
    /// Bounded `(epoch, SignalId)` mutation ring for `O(changed)` dirty queries.
    dirty_log: VecDeque<(u64, SignalId)>,
    /// Minimum epoch retained in `dirty_log`. Queries older than this fall back to scanning.
    dirty_log_floor: u64,
}

impl ReactiveRuntime {
    #[inline(never)]
    fn record_mutation(&mut self, id: SignalId) -> u64 {
        let next_epoch = self.global_epoch + 1;
        self.global_epoch = next_epoch;
        if self.dirty_log.len() >= MAX_DIRTY_LOG
            && let Some((evicted_epoch, _)) = self.dirty_log.pop_front()
        {
            self.dirty_log_floor = evicted_epoch;
        }
        self.dirty_log.push_back((next_epoch, id));
        if let Some(dependents) = self.memo_dependents.get(&id) {
            for &dependent in dependents {
                self.pending_memos.push(dependent);
            }
        }
        if let Some(dependents) = self.effect_dependents.get(&id) {
            for &dependent in dependents {
                self.pending_effects.push(dependent);
            }
        }
        next_epoch
    }
}

thread_local! {
    static RUNTIME: RefCell<ReactiveRuntime> = RefCell::new(ReactiveRuntime::default());
}

// The Rc marker keeps arena identities on their owning thread without storing
// or cloning any Rc. Preserve the variance of the handle's payload.
type LocalRead<T> = PhantomData<(Rc<()>, fn() -> T)>;
type LocalWrite<T> = PhantomData<(Rc<()>, fn(T))>;

/// A lightweight `Copy` read/write handle to a reactive value stored in the thread-local runtime.
///
/// # Panics
///
/// Reading or writing it panics once the scope that made it is gone, writing it
/// while it is being read, and reading it inside its own update. A write panics
/// also when the effects it starts keep writing and never settle.
pub struct RwSignal<T: 'static> {
    id: SignalId,
    _marker: LocalRead<T>,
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

/// A lightweight `Copy` read-only handle to a reactive value.
///
/// # Panics
///
/// Reading it panics once the scope that made the signal is gone, and inside an
/// update of that signal.
pub struct ReadSignal<T: 'static> {
    id: SignalId,
    _marker: LocalRead<T>,
}

impl<T: 'static> Clone for ReadSignal<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for ReadSignal<T> {}

impl<T: 'static> PartialEq for ReadSignal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: 'static> Eq for ReadSignal<T> {}

impl<T: 'static> std::fmt::Debug for ReadSignal<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ReadSignal").field(&self.id).finish()
    }
}

/// A lightweight `Copy` write-only handle to a reactive value.
///
/// # Panics
///
/// Writing panics once the scope that made the signal is gone, while it is being
/// read, and when the effects it starts never settle.
pub struct WriteSignal<T: 'static> {
    id: SignalId,
    _marker: LocalWrite<T>,
}

impl<T: 'static> Clone for WriteSignal<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for WriteSignal<T> {}

impl<T: 'static> PartialEq for WriteSignal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: 'static> Eq for WriteSignal<T> {}

impl<T: 'static> std::fmt::Debug for WriteSignal<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("WriteSignal").field(&self.id).finish()
    }
}

/// A cached, derived reactive value that recomputes lazily only when its upstream dependencies change.
///
/// # Panics
///
/// Reading it panics once its scope is gone, and when memos depend on each other
/// in a circle.
pub struct Memo<T: 'static> {
    id: SignalId,
    _marker: LocalRead<T>,
}

impl<T: 'static> Clone for Memo<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for Memo<T> {}

impl<T: 'static> PartialEq for Memo<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: 'static> Eq for Memo<T> {}

impl<T: 'static> std::fmt::Debug for Memo<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Memo").field(&self.id).finish()
    }
}

/// Handle to a reactive side-effect registered in the runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    id: EffectId,
    local: PhantomData<Rc<()>>,
}

impl Effect {
    /// Creates and immediately runs a reactive effect, tracking all signals read inside `f`.
    /// Whenever any tracked signal mutates, `flush_effects()` re-runs `f`.
    ///
    /// That happens before any view is rebuilt, so an effect made by a row or a
    /// branch runs once more after the data behind it has gone: there, read a list
    /// with `.get(i)`, not `[i]`.
    pub fn new(mut f: impl FnMut() + 'static) -> Self {
        let (_, deps) = track_reads(&mut f);
        Self::register(crate::held::BoxFn::new(Box::new(f)), deps)
    }

    fn register(callback: crate::held::BoxFn<dyn FnMut()>, deps: FxHashSet<SignalId>) -> Self {
        let id = RUNTIME.with(|rt| {
            let mut runtime = rt.borrow_mut();
            let id = runtime.effects.insert(EffectEntry {
                callback,
                deps: deps.clone(),
            });
            replace_edges(
                &mut runtime.effect_dependents,
                id.data(),
                &FxHashSet::default(),
                &deps,
            );
            id
        });
        let effect = Self {
            id,
            local: PhantomData,
        };
        with_owner(|owner| owner.effects.push(effect));
        effect
    }

    /// Disposes the effect so it will no longer run on future signal updates.
    pub fn dispose(self) {
        let removed = RUNTIME.with(|rt| {
            let mut runtime = rt.borrow_mut();
            let removed = runtime.effects.remove(self.id)?;
            runtime.pending_effects.remove(self.id.data());
            replace_edges(
                &mut runtime.effect_dependents,
                self.id.data(),
                &removed.deps,
                &FxHashSet::default(),
            );
            Some(removed)
        });
        drop(removed);
    }
}

struct EffectFlush;

impl Drop for EffectFlush {
    fn drop(&mut self) {
        RUNTIME.with(|rt| rt.borrow_mut().flushing_effects = false);
    }
}

/// Refreshes derived values and runs pending effects until they stabilize.
///
/// Writes within one batch coalesce per effect. Effects that write signals can enqueue
/// another round. A feedback loop that exceeds the round limit panics with a diagnostic.
pub fn flush_effects() {
    if BATCH.get() > 0 {
        return;
    }
    let already_flushing =
        RUNTIME.with(|rt| std::mem::replace(&mut rt.borrow_mut().flushing_effects, true));
    if already_flushing {
        return;
    }
    let _flush = EffectFlush;
    for _ in 0..MAX_EFFECT_ROUNDS {
        settle_memos();
        let count = RUNTIME.with(|rt| rt.borrow().pending_effects.queue.len());
        if count == 0 {
            return;
        }

        for _ in 0..count {
            settle_memos();
            let next = RUNTIME.with(|rt| {
                let mut runtime = rt.borrow_mut();
                let id = EffectId::from(runtime.pending_effects.pop()?);
                let effect = runtime.effects.get_mut(id)?;
                let callback = std::mem::replace(
                    &mut effect.callback,
                    crate::held::BoxFn::new(Box::new(|| {})),
                );
                Some((id, callback))
            });
            let Some((id, mut callback)) = next else {
                continue;
            };
            let result = catch_unwind(AssertUnwindSafe(|| track_reads(&mut *callback)));
            RUNTIME.with(|rt| {
                let mut runtime = rt.borrow_mut();
                let Some(entry) = runtime.effects.get_mut(id) else {
                    return;
                };
                entry.callback = callback;
                if let Ok(((), deps)) = &result {
                    let previous = std::mem::replace(&mut entry.deps, deps.clone());
                    replace_edges(&mut runtime.effect_dependents, id.data(), &previous, deps);
                }
            });
            if let Err(panic) = result {
                resume_unwind(panic);
            }
        }
    }

    settle_memos();
    assert!(
        RUNTIME.with(|rt| rt.borrow().pending_effects.queue.is_empty()),
        "Sagui reactive effects did not stabilize after {MAX_EFFECT_ROUNDS} rounds",
    );
}

impl<T: 'static> RwSignal<T> {
    /// Creates a new reactive signal initialized with `value`.
    pub fn new(value: T) -> Self {
        Self {
            id: insert_signal(Rc::new(RefCell::new(value)), SignalKind::State, 0),
            _marker: PhantomData,
        }
    }

    #[inline]
    pub fn id(self) -> SignalId {
        self.id
    }

    /// Tracked revision for detecting model changes without cloning the value.
    pub fn revision(self) -> u64 {
        self.with(|_| RUNTIME.with(|rt| rt.borrow().signals[self.id].version))
    }

    pub fn is_alive(self) -> bool {
        RUNTIME.with(|rt| rt.borrow().signals.contains_key(self.id))
    }
    /// Writes only when equality changes. Plain set always notifies.
    #[inline(never)]
    pub fn set_if_changed(self, value: T) -> bool
    where
        T: PartialEq,
    {
        if untracked(|| self.with(|v| *v == value)) {
            return false;
        }
        self.set(value);
        true
    }

    /// Splits this signal into `(ReadSignal<T>, WriteSignal<T>)`.
    #[inline]
    pub fn split(self) -> (ReadSignal<T>, WriteSignal<T>) {
        (self.read_only(), self.write_only())
    }

    /// Returns a read-only handle to this signal.
    #[inline]
    pub fn read_only(self) -> ReadSignal<T> {
        ReadSignal {
            id: self.id,
            _marker: PhantomData,
        }
    }

    /// Returns a write-only handle to this signal.
    #[inline]
    pub fn write_only(self) -> WriteSignal<T> {
        WriteSignal {
            id: self.id,
            _marker: PhantomData,
        }
    }

    /// Reads the value by reference and registers a reactive dependency if tracking is active.
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        read_signal_with(self.id, f)
    }

    /// Reads the value in place without registering a reactive dependency.
    pub fn with_untracked<R>(self, f: impl FnOnce(&T) -> R) -> R {
        untracked(|| self.with(f))
    }

    /// Clones and returns the current value, registering a reactive dependency if tracking is active.
    pub fn get(self) -> T
    where
        T: Clone,
    {
        get_signal(self.id)
    }

    /// Reads the value without registering a reactive dependency.
    pub fn get_untracked(self) -> T
    where
        T: Clone,
    {
        untracked(|| self.get())
    }

    /// Replaces the signal's value and marks it dirty.
    pub fn set(self, value: T) {
        set_signal(self.id, value);
    }

    /// Mutates the signal's value in place and bumps the global reactive epoch.
    pub fn update(self, f: impl FnOnce(&mut T)) {
        write_signal_update(self.id, f);
    }

    /// Creates a two-way reactive lens (`SignalSlice`) into a nested field of `T`.
    pub fn slice<F: 'static>(
        self,
        get: fn(&T) -> &F,
        get_mut: fn(&mut T) -> &mut F,
    ) -> SignalSlice<T, F> {
        SignalSlice {
            source: self,
            get,
            get_mut,
        }
    }
}

/// Owns signals, memos, and effects whose lifetime is shorter than the UI thread.
///
/// Keep the scope alive while its handles are in use. Dropping it disposes effects
/// and releases values and dependencies. Accessing a released handle panics.
#[derive(Default)]
pub struct ReactiveScope {
    signals: Vec<SignalId>,
    effects: Vec<Effect>,
    cleanup: Vec<Box<dyn FnOnce()>>,
    _thread: PhantomData<Rc<()>>,
}

thread_local! {
    static OWNERS: RefCell<Vec<ReactiveScope>> = const { RefCell::new(Vec::new()) };
    static BATCH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn with_owner(f: impl FnOnce(&mut ReactiveScope)) {
    OWNERS.with(|owners| {
        if let Some(owner) = owners.borrow_mut().last_mut() {
            f(owner);
        }
    });
}

/// Create local, copyable state owned by the current mount.
///
/// ```compile_fail
/// let s=sagui_core::reactive::signal(1);
/// std::thread::spawn(move || s.get());
/// ```
/// ```compile_fail
/// fn sync<T: Sync>() {}
/// sync::<sagui_core::reactive::ReadSignal<u32>>();
/// ```
pub fn signal<T: 'static>(value: T) -> RwSignal<T> {
    RwSignal::new(value)
}
pub type Signal<T> = RwSignal<T>;

/// A value computed from signals, computed again only when one of them changes. The
/// short form of [`Memo::new`].
///
/// A memo is computed again as soon as a signal it reads changes, before any view
/// is rebuilt. One made by a row or a branch therefore runs once more after the
/// data behind it has gone: there, read a list with `.get(i)`, not `[i]`, and do
/// not `unwrap` an option that the view is shown for.
///
/// ```
/// use sagui_core::reactive::{memo, signal};
/// let price = signal(3);
/// let doubled = memo(move || price.get() * 2);
/// price.set(5);
/// assert_eq!(doubled.get(), 10);
/// ```
pub fn memo<T: PartialEq + 'static>(compute: impl FnMut() -> T + 'static) -> Memo<T> {
    Memo::new(compute)
}

/// Coalesce effects through the outermost batch, even for nested batches.
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    BATCH.set(BATCH.get() + 1);
    let result = catch_unwind(AssertUnwindSafe(f));
    BATCH.set(BATCH.get() - 1);
    let result = result.unwrap_or_else(|e| resume_unwind(e));
    if BATCH.get() == 0 {
        flush_effects();
    }
    result
}

/// Register a callback on the current mounted component. Returns false outside a scope.
pub fn on_cleanup(f: impl FnOnce() + 'static) -> bool {
    let mut registered = false;
    with_owner(|owner| {
        owner.cleanup.push(Box::new(f));
        registered = true;
    });
    registered
}

impl ReactiveScope {
    /// Collect all allocations in this builder. Nested mounts own their own resources.
    pub fn run<R>(&mut self, f: impl FnOnce() -> R) -> R {
        OWNERS.with(|owners| owners.borrow_mut().push(Self::default()));
        let result = catch_unwind(AssertUnwindSafe(f));
        let mut child = OWNERS.with(|owners| owners.borrow_mut().pop().unwrap());
        match result {
            Ok(value) => {
                self.signals.append(&mut child.signals);
                self.effects.append(&mut child.effects);
                self.cleanup.append(&mut child.cleanup);
                value
            }
            Err(e) => {
                drop(child);
                resume_unwind(e)
            }
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn signal<T: 'static>(&mut self, value: T) -> RwSignal<T> {
        self.run(|| RwSignal::new(value))
    }

    pub fn memo<T: PartialEq + 'static>(
        &mut self,
        compute: impl FnMut() -> T + 'static,
    ) -> Memo<T> {
        self.run(|| Memo::new(compute))
    }

    /// [`Effect::new`] owned by this scope. It too runs before views are rebuilt:
    /// read a list that may shrink with `.get(i)`.
    pub fn effect(&mut self, callback: impl FnMut() + 'static) -> Effect {
        self.run(|| Effect::new(callback))
    }
}

impl Drop for ReactiveScope {
    fn drop(&mut self) {
        for f in self.cleanup.drain(..).rev() {
            f();
        }
        let _ = RUNTIME.try_with(|_| {
            for effect in self.effects.drain(..).rev() {
                effect.dispose();
            }
            for signal in self.signals.drain(..).rev() {
                dispose_signal(signal);
            }
        });
    }
}

fn dispose_signal(id: SignalId) {
    let removed = RUNTIME.with(|rt| {
        let mut runtime = rt.borrow_mut();
        let removed = runtime.signals.remove(id)?;
        if let SignalKind::Memo { deps, .. } = &removed.kind {
            replace_edges(
                &mut runtime.memo_dependents,
                id.data(),
                deps,
                &FxHashSet::default(),
            );
        }
        if let Some(memos) = runtime.memo_dependents.remove(&id) {
            for memo in memos {
                if let Some(SignalEntry {
                    kind: SignalKind::Memo { deps, .. },
                    ..
                }) = runtime.signals.get_mut(SignalId::from(memo))
                {
                    deps.remove(&id);
                }
            }
        }
        if let Some(effects) = runtime.effect_dependents.remove(&id) {
            for effect in effects {
                if let Some(effect) = runtime.effects.get_mut(EffectId::from(effect)) {
                    effect.deps.remove(&id);
                }
            }
        }
        runtime.observers.remove(&id);
        runtime.pending_memos.remove(id.data());
        Some(removed)
    });
    drop(removed);
}

/// Keeps an immediate signal observer registered until dropped.
pub struct SignalObserver {
    signal: Option<SignalId>,
    callback: Rc<dyn Fn()>,
}

impl Drop for SignalObserver {
    fn drop(&mut self) {
        let observer = Rc::downgrade(&self.callback);
        let _ = RUNTIME.try_with(|rt| {
            let Ok(mut runtime) = rt.try_borrow_mut() else {
                return;
            };
            let retain =
                |other: &Weak<dyn Fn()>| !observer.ptr_eq(other) && other.strong_count() != 0;
            if let Some(signal) = self.signal {
                if let Some(observers) = runtime.observers.get_mut(&signal) {
                    observers.retain(retain);
                    if observers.is_empty() {
                        runtime.observers.remove(&signal);
                    }
                }
            } else {
                runtime.write_observers.retain(retain);
            }
        });
    }
}

/// Observes committed state writes on this thread. Platform hosts can use this to
/// enqueue a coalesced wake while their event loop is idle. The observer is scoped
/// to the returned guard.
pub fn observe_writes(callback: impl Fn() + 'static) -> SignalObserver {
    let callback: Rc<dyn Fn()> = Rc::new(callback);
    RUNTIME.with(|rt| {
        let mut runtime = rt.borrow_mut();
        runtime
            .write_observers
            .retain(|observer| observer.strong_count() != 0);
        runtime.write_observers.push(Rc::downgrade(&callback));
    });
    SignalObserver {
        signal: None,
        callback,
    }
}

impl<T: 'static> ReadSignal<T> {
    /// Tracked revision for detecting changes without cloning the value.
    pub fn revision(self) -> u64 {
        self.with(|_| RUNTIME.with(|rt| rt.borrow().signals[self.id].version))
    }

    pub fn is_alive(self) -> bool {
        RUNTIME.with(|rt| rt.borrow().signals.contains_key(self.id))
    }

    /// Registers a callback for writes to this state signal. The callback runs synchronously
    /// after releasing the runtime borrow, so it can wake a waiting event loop. The returned
    /// guard must be retained to keep observing the signal.
    pub fn observe(self, callback: impl Fn() + 'static) -> SignalObserver {
        let callback: Rc<dyn Fn()> = Rc::new(callback);
        RUNTIME.with(|rt| {
            let mut runtime = rt.borrow_mut();
            let observers = runtime.observers.or_default(self.id);
            observers.retain(|observer| observer.strong_count() != 0);
            observers.push(Rc::downgrade(&callback));
        });
        SignalObserver {
            signal: Some(self.id),
            callback,
        }
    }

    #[inline]
    pub fn id(self) -> SignalId {
        self.id
    }

    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        read_signal_with(self.id, f)
    }

    /// Reads the value in place without registering a reactive dependency.
    pub fn with_untracked<R>(self, f: impl FnOnce(&T) -> R) -> R {
        untracked(|| self.with(f))
    }

    pub fn get(self) -> T
    where
        T: Clone,
    {
        get_signal(self.id)
    }

    /// Reads the value without registering a reactive dependency.
    pub fn get_untracked(self) -> T
    where
        T: Clone,
    {
        untracked(|| self.get())
    }
}

impl<T: 'static> WriteSignal<T> {
    #[inline]
    pub fn id(self) -> SignalId {
        self.id
    }

    pub fn set(self, value: T) {
        set_signal(self.id, value);
    }

    pub fn update(self, f: impl FnOnce(&mut T)) {
        write_signal_update(self.id, f);
    }
}

impl<T: PartialEq + 'static> Memo<T> {
    /// Creates a cached derived signal that recomputes only when its read dependencies change.
    /// See [`memo`] for what that means in a row of a list.
    pub fn new(mut compute: impl FnMut() -> T + 'static) -> Self {
        let (initial, deps) = track_reads(&mut compute);
        let epoch = current_epoch();
        let boxed_compute: MemoCompute = crate::held::BoxFn::new(Box::new(move |slot| {
            let next = compute();
            let current = slot.downcast_mut::<T>().expect("Memo type mismatch");
            if *current != next {
                *current = next;
                true
            } else {
                false
            }
        }));
        Self {
            id: insert_memo(Rc::new(RefCell::new(initial)), boxed_compute, deps, epoch),
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> Memo<T> {
    #[inline]
    pub fn id(self) -> SignalId {
        self.id
    }

    /// Reads the memoized value (recomputing lazily if any upstream signal changed).
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        refresh_memo_if_needed(self.id);
        read_signal_with(self.id, f)
    }

    /// Reads the value in place without registering a reactive dependency.
    pub fn with_untracked<R>(self, f: impl FnOnce(&T) -> R) -> R {
        untracked(|| self.with(f))
    }

    /// Clones and returns the memoized value.
    pub fn get(self) -> T
    where
        T: Clone,
    {
        get_memo(self.id)
    }

    /// Reads the value without registering a reactive dependency.
    pub fn get_untracked(self) -> T
    where
        T: Clone,
    {
        untracked(|| self.get())
    }

    /// Tracked revision for detecting changes without cloning the value.
    pub fn revision(self) -> u64 {
        self.with(|_| RUNTIME.with(|rt| rt.borrow().signals[self.id].version))
    }

    pub fn is_alive(self) -> bool {
        RUNTIME.with(|rt| rt.borrow().signals.contains_key(self.id))
    }
}

/// A two-way reactive lens into a field `F` of a struct stored in `RwSignal<S>`.
/// Equivalent to MewUI's `BindingPath<TRoot, TValue>`.
pub struct SignalSlice<S: 'static, F: 'static> {
    source: RwSignal<S>,
    get: fn(&S) -> &F,
    get_mut: fn(&mut S) -> &mut F,
}

impl<S: 'static, F: 'static> Clone for SignalSlice<S, F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S: 'static, F: 'static> Copy for SignalSlice<S, F> {}

impl<S: 'static, F: 'static> SignalSlice<S, F> {
    pub fn with<R>(self, f: impl FnOnce(&F) -> R) -> R {
        self.source.with(|root| f((self.get)(root)))
    }

    pub fn get(self) -> F
    where
        F: Clone,
    {
        self.with(Clone::clone)
    }

    pub fn set(self, value: F) {
        self.source.update(|root| *(self.get_mut)(root) = value);
    }

    pub fn update(self, f: impl FnOnce(&mut F)) {
        self.source.update(|root| f((self.get_mut)(root)));
    }

    /// [`set`](Self::set) for bindings: one copy of the write for the struct,
    /// not one for each of its fields.
    fn set_field(self, value: F) {
        let mut value = Some(value);
        write_dyn(self.source, &mut |root| {
            if let Some(value) = value.take() {
                *(self.get_mut)(root) = value;
            }
        });
    }
}

fn write_dyn<S: 'static>(source: RwSignal<S>, f: &mut dyn FnMut(&mut S)) {
    source.update(f);
}

/// Words an error for the locale in use.
type Localize = std::sync::Arc<dyn Fn(&Localization) -> String + Send + Sync>;

/// Validation error associated with a form input or [`ValidatedSignal`].
///
/// An error is plain text, a built-in [`Message`], or text worded from the locale
/// by a closure. Strings and `Message`s convert into it.
#[derive(Clone)]
#[non_exhaustive]
pub struct ValidationError {
    /// The text as given. The English wording for a message key, and empty for
    /// an error worded by a closure: use [`message_in`](Self::message_in) there.
    pub message: String,
    /// The built-in message this error stands for, translated when shown.
    pub key: Option<Message>,
    localize: Option<Localize>,
}

impl ValidationError {
    /// An error shown exactly as written.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            key: None,
            localize: None,
        }
    }

    /// A built-in message, shown in the locale of the tree.
    pub fn keyed(key: Message) -> Self {
        Self {
            message: key.default_text().unwrap_or_default().to_owned(),
            key: Some(key),
            localize: None,
        }
    }

    /// Text worded each time it is shown, for the app's own translations.
    pub fn localized(text: impl Fn(&Localization) -> String + Send + Sync + 'static) -> Self {
        Self {
            message: String::new(),
            key: None,
            localize: Some(std::sync::Arc::new(text)),
        }
    }

    /// The text to show in `locale`.
    pub fn message_in(&self, locale: &Localization) -> String {
        match (&self.localize, self.key) {
            (Some(text), _) => text(locale),
            (None, Some(key)) => locale.message(key).to_owned(),
            (None, None) => self.message.clone(),
        }
    }
}

impl PartialEq for ValidationError {
    fn eq(&self, other: &Self) -> bool {
        self.message == other.message
            && self.key == other.key
            && match (&self.localize, &other.localize) {
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
    }
}
impl Eq for ValidationError {}

impl std::fmt::Debug for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValidationError")
            .field("message", &self.message)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl From<String> for ValidationError {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}
impl From<&str> for ValidationError {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}
impl From<Message> for ValidationError {
    fn from(key: Message) -> Self {
        Self::keyed(key)
    }
}

type Validator<T> = Rc<dyn Fn(&T) -> Result<(), ValidationError>>;

/// A reactive value paired with a live validator and derived `Option<ValidationError>`.
#[derive(Clone)]
pub struct ValidatedSignal<T: Clone + 'static> {
    value: RwSignal<T>,
    error: Memo<Option<ValidationError>>,
    validator: Validator<T>,
}

impl<T: Clone + 'static> ValidatedSignal<T> {
    /// A value with a rule. The error may be a `&str`, a `String`, a
    /// [`Message`] or a [`ValidationError`].
    pub fn new<E: Into<ValidationError>>(
        initial: T,
        validator: impl Fn(&T) -> Result<(), E> + 'static,
    ) -> Self {
        let value = RwSignal::new(initial);
        let validator: Validator<T> = Rc::new(move |value| validator(value).map_err(Into::into));
        let error = {
            let validator = validator.clone();
            Memo::new(move || {
                let current = value.get();
                validator(&current).err()
            })
        };
        Self {
            value,
            error,
            validator,
        }
    }

    pub fn signal(&self) -> RwSignal<T> {
        self.value
    }

    pub fn error_signal(&self) -> Memo<Option<ValidationError>> {
        self.error
    }

    pub fn get(&self) -> T {
        self.value.get()
    }

    /// Writes a new model value. Validation is derived from the same write automatically.
    pub fn set(&self, next: T) {
        self.value.set(next);
    }

    pub fn validate(&self) -> bool {
        let current = self.value.get();
        (self.validator)(&current).is_ok()
    }

    pub fn is_valid(&self) -> bool {
        self.error.with(|e| e.is_none())
    }
}

/// Either a static value or a reactive closure producing `T`.
pub enum ReactiveProp<T: 'static> {
    Static(T),
    Dynamic(crate::held::RcFn<dyn Fn() -> T>),
}

impl<T: Clone + 'static> Clone for ReactiveProp<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Static(value) => Self::Static(value.clone()),
            Self::Dynamic(read) => Self::Dynamic(read.clone()),
        }
    }
}

impl<T: 'static> ReactiveProp<T> {
    /// One that calls `read` each time it is evaluated.
    pub fn dynamic(read: impl Fn() -> T + 'static) -> Self {
        Self::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(read)))
    }
}

impl<T: Clone + 'static> ReactiveProp<T> {
    pub fn eval(&self) -> T {
        match self {
            Self::Static(v) => v.clone(),
            Self::Dynamic(f) => f(),
        }
    }

    /// Maps both constant and reactive inputs without subscribing to constant values.
    pub fn map<U: 'static>(self, map: impl Fn(T) -> U + 'static) -> ReactiveProp<U> {
        match self {
            Self::Static(value) => ReactiveProp::Static(map(value)),
            Self::Dynamic(read) => ReactiveProp::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(
                move || map(read()),
            ))),
        }
    }

    /// Updates an effective value and returns whether it changed. Call during a tracked read.
    pub fn update(&self, cached: &mut T) -> bool
    where
        T: PartialEq,
    {
        let value = self.eval();
        if *cached == value {
            return false;
        }
        *cached = value;
        true
    }

    pub fn is_dynamic(&self) -> bool {
        matches!(self, Self::Dynamic(_))
    }
}

/// Cloneable shared reactive input used when the same source must be observed by
/// multiple mounted surfaces (for example a combo box and its open dropdown).
/// UI values are single-threaded, so dynamic reads are shared with `Rc`.
pub enum SharedReactive<T> {
    Static(T),
    Dynamic(std::rc::Rc<dyn Fn() -> T + 'static>),
}

impl<T: Clone> Clone for SharedReactive<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Static(value) => Self::Static(value.clone()),
            Self::Dynamic(f) => Self::Dynamic(f.clone()),
        }
    }
}

impl<T> SharedReactive<T> {
    pub fn eval(&self) -> T
    where
        T: Clone,
    {
        match self {
            Self::Static(value) => value.clone(),
            Self::Dynamic(read) => read(),
        }
    }

    pub fn dynamic(read: impl Fn() -> T + 'static) -> Self {
        Self::Dynamic(std::rc::Rc::new(read))
    }
}

/// Ergonomic conversion into a [`ReactiveProp<T>`] from static values, signals, memos, or closures.
pub trait IntoReactive<T: 'static> {
    fn into_reactive(self) -> ReactiveProp<T>;
}

macro_rules! impl_static_reactive {
    ($($t:ty),+ $(,)?) => {
        $(
            impl IntoReactive<$t> for $t {
                fn into_reactive(self) -> ReactiveProp<$t> {
                    ReactiveProp::Static(self)
                }
            }
        )+
    };
}

macro_rules! numeric_dimensions {
    ($($ty:ty),*)=>{$(
        impl IntoReactive<f64> for $ty{
            fn into_reactive(self)->ReactiveProp<f64>{ReactiveProp::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(move||self.get() as f64)))}
        }
        impl IntoReactive<crate::geometry::Insets> for $ty{
            fn into_reactive(self)->ReactiveProp<crate::geometry::Insets>{ReactiveProp::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(move||crate::geometry::Insets::uniform(self.get() as f64))))}
        }
    )*}
}
numeric_dimensions!(
    RwSignal<i32>,
    ReadSignal<i32>,
    Memo<i32>,
    RwSignal<f32>,
    ReadSignal<f32>,
    Memo<f32>
);
impl IntoReactive<f64> for f32 {
    fn into_reactive(self) -> ReactiveProp<f64> {
        ReactiveProp::Static(self as f64)
    }
}
impl IntoReactive<crate::geometry::Insets> for (i32, i32) {
    fn into_reactive(self) -> ReactiveProp<crate::geometry::Insets> {
        ReactiveProp::Static((self.0 as f64, self.1 as f64).into())
    }
}
impl IntoReactive<crate::geometry::Insets> for (i32, i32, i32, i32) {
    fn into_reactive(self) -> ReactiveProp<crate::geometry::Insets> {
        ReactiveProp::Static((self.0 as f64, self.1 as f64, self.2 as f64, self.3 as f64).into())
    }
}
impl IntoReactive<f64> for i32 {
    fn into_reactive(self) -> ReactiveProp<f64> {
        ReactiveProp::Static(self as f64)
    }
}
impl IntoReactive<crate::geometry::Insets> for i32 {
    fn into_reactive(self) -> ReactiveProp<crate::geometry::Insets> {
        ReactiveProp::Static(crate::geometry::Insets::uniform(self as f64))
    }
}
impl_static_reactive!(
    bool,
    char,
    f32,
    f64,
    i16,
    i32,
    i64,
    u8,
    u16,
    u32,
    u64,
    usize,
    String,
    crate::geometry::Insets,
    crate::style::Alignment,
    crate::style::ThemeMode,
    crate::tree::CursorType,
    crate::color::Color,
    crate::style::FontFamily,
    crate::style::FontWeight,
    crate::render::ImageData,
);

impl<T: 'static> IntoReactive<Option<T>> for Option<T> {
    fn into_reactive(self) -> ReactiveProp<Option<T>> {
        ReactiveProp::Static(self)
    }
}

impl<T: 'static> IntoReactive<Vec<T>> for Vec<T> {
    fn into_reactive(self) -> ReactiveProp<Vec<T>> {
        ReactiveProp::Static(self)
    }
}

macro_rules! impl_insets_reactive {
    ($($t:ty),+ $(,)?) => {$(
        impl IntoReactive<crate::geometry::Insets> for $t {
            fn into_reactive(self) -> ReactiveProp<crate::geometry::Insets> {
                ReactiveProp::Static(self.into())
            }
        }
    )+};
}

impl_insets_reactive!(f64, (f64, f64), (f64, f64, f64, f64));

impl<T: 'static> IntoReactive<T> for ReactiveProp<T> {
    fn into_reactive(self) -> ReactiveProp<T> {
        self
    }
}

impl IntoReactive<String> for &str {
    fn into_reactive(self) -> ReactiveProp<String> {
        ReactiveProp::Static(self.to_string())
    }
}

impl IntoReactive<String> for &String {
    fn into_reactive(self) -> ReactiveProp<String> {
        ReactiveProp::Static(self.clone())
    }
}

impl IntoReactive<String> for Box<str> {
    fn into_reactive(self) -> ReactiveProp<String> {
        ReactiveProp::Static(self.into())
    }
}

impl IntoReactive<String> for std::borrow::Cow<'_, str> {
    fn into_reactive(self) -> ReactiveProp<String> {
        ReactiveProp::Static(self.into_owned())
    }
}

impl<T: Clone + 'static> IntoReactive<T> for RwSignal<T> {
    fn into_reactive(self) -> ReactiveProp<T> {
        ReactiveProp::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(move || self.get())))
    }
}

impl<T: Clone + 'static> IntoReactive<T> for ReadSignal<T> {
    fn into_reactive(self) -> ReactiveProp<T> {
        ReactiveProp::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(move || self.get())))
    }
}

impl<T: Clone + 'static> IntoReactive<T> for Memo<T> {
    fn into_reactive(self) -> ReactiveProp<T> {
        ReactiveProp::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(move || self.get())))
    }
}

impl<T: 'static, F: Fn() -> T + 'static> IntoReactive<T> for F {
    fn into_reactive(self) -> ReactiveProp<T> {
        ReactiveProp::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(self)))
    }
}

// Everything that does not need the value's type lives in the functions below,
// which are compiled once, and not for every signal type in an application.

/// Stores a new signal in the current scope.
#[inline(never)]
fn insert_signal(value: SignalValue, kind: SignalKind, version: u64) -> SignalId {
    let id = RUNTIME.with(|rt| {
        rt.borrow_mut().signals.insert(SignalEntry {
            value,
            kind,
            version,
        })
    });
    with_owner(|owner| owner.signals.push(id));
    id
}

#[inline(never)]
fn insert_memo(
    value: SignalValue,
    compute: MemoCompute,
    deps: FxHashSet<SignalId>,
    epoch: u64,
) -> SignalId {
    let id = insert_signal(
        value,
        SignalKind::Memo {
            compute: Some(compute),
            deps: deps.clone(),
            last_checked_epoch: epoch,
        },
        epoch,
    );
    RUNTIME.with(|rt| {
        replace_edges(
            &mut rt.borrow_mut().memo_dependents,
            id.data(),
            &FxHashSet::default(),
            &deps,
        );
    });
    id
}

/// Records the read and hands out the value.
#[inline(never)]
fn tracked_value(id: SignalId) -> SignalValue {
    RUNTIME.with(|rt| {
        let mut runtime = rt.borrow_mut();
        if runtime.last_read != Some(id)
            && let Some(deps) = runtime.tracking_stack.last_mut()
        {
            deps.insert(id);
            runtime.last_read = Some(id);
        }
        runtime
            .signals
            .get(id)
            .expect("Signal accessed after disposal")
            .value
            .clone()
    })
}

fn read_signal_with<T: 'static, R>(id: SignalId, f: impl FnOnce(&T) -> R) -> R {
    let (mut f, mut result) = (Some(f), None);
    read_shared(id, &mut |value| {
        let value = value.downcast_ref::<T>().unwrap_or_else(|| wrong_type());
        result = f.take().map(|f| f(value));
    });
    result.unwrap_or_else(|| wrong_type())
}

#[inline(never)]
fn read_shared(id: SignalId, f: &mut dyn FnMut(&dyn Any)) {
    let value = tracked_value(id);
    f(&*borrow_value(&value));
}

#[inline(never)]
fn get_signal<T: Clone + 'static>(id: SignalId) -> T {
    read_signal_with(id, Clone::clone)
}

#[inline(never)]
fn get_memo<T: Clone + 'static>(id: SignalId) -> T {
    refresh_memo_if_needed(id);
    read_signal_with(id, Clone::clone)
}

#[inline(never)]
fn set_signal<T: 'static>(id: SignalId, value: T) {
    let mut value = Some(value);
    write_shared(id, &mut |slot| {
        let slot = slot.downcast_mut::<T>().unwrap_or_else(|| wrong_type());
        if let Some(v) = value.take() {
            *slot = v;
        }
    });
}

#[inline(never)]
fn borrow_value(value: &SignalValue) -> std::cell::Ref<'_, dyn Any> {
    value
        .try_borrow()
        .unwrap_or_else(|_| panic!("Sagui: cannot read a signal inside its own update"))
}

#[cold]
#[inline(never)]
fn wrong_type() -> ! {
    panic!("Signal type mismatch")
}

/// The live observers of a write to `id`.
#[cold]
#[inline(never)]
fn observers_of(runtime: &mut ReactiveRuntime, id: SignalId) -> Vec<Weak<dyn Fn()>> {
    runtime
        .write_observers
        .retain(|observer| observer.strong_count() != 0);
    let mut callbacks = runtime.write_observers.clone();
    if let Some(observers) = runtime.observers.get_mut(&id) {
        observers.retain(|observer| observer.strong_count() != 0);
        callbacks.extend_from_slice(observers);
    }
    callbacks
}

fn write_signal_update<T: 'static>(id: SignalId, f: impl FnOnce(&mut T)) {
    // A shell: every type and every closure would get a copy of the rest.
    let mut f = Some(f);
    write_shared(id, &mut |value| {
        let value = value.downcast_mut::<T>().unwrap_or_else(|| wrong_type());
        if let Some(f) = f.take() {
            f(value);
        }
    });
}

#[inline(never)]
fn write_shared(id: SignalId, f: &mut dyn FnMut(&mut dyn Any)) {
    let value = RUNTIME.with(|rt| {
        let runtime = rt.borrow();
        assert!(
            runtime.refreshing_memos.is_empty(),
            "Sagui memo computations cannot write signals"
        );
        let entry = runtime
            .signals
            .get(id)
            .expect("Signal accessed after disposal");
        assert!(
            matches!(entry.kind, SignalKind::State),
            "Cannot write a memo"
        );
        entry.value.clone()
    });
    let result = {
        let mut value = value
            .try_borrow_mut()
            .expect("Sagui: finish reading this signal before writing to it");
        catch_unwind(AssertUnwindSafe(|| f(&mut *value)))
    };
    let callbacks = RUNTIME.with(|rt| {
        let mut runtime = rt.borrow_mut();
        let next_epoch = runtime.record_mutation(id);
        if let Some(entry) = runtime.signals.get_mut(id) {
            entry.version = next_epoch;
        }
        if runtime.write_observers.is_empty() && runtime.observers.is_empty() {
            Vec::new()
        } else {
            observers_of(&mut runtime, id)
        }
    });
    if let Err(panic) = result {
        resume_unwind(panic);
    }
    for observer in callbacks {
        if let Some(callback) = observer.upgrade() {
            callback();
        }
    }
}

struct MemoRefresh(SignalId);

impl Drop for MemoRefresh {
    fn drop(&mut self) {
        RUNTIME.with(|rt| rt.borrow_mut().refreshing_memos.remove(&self.0));
    }
}

fn settle_memos() {
    while let Some(id) = RUNTIME.with(|rt| rt.borrow_mut().pending_memos.pop()) {
        refresh_memo_if_needed(SignalId::from(id));
    }
}

#[inline(never)]
fn refresh_memo_if_needed(id: SignalId) {
    // Check whether any upstream dependency changed since `last_checked_epoch`.
    let (deps_to_check, last_checked) = RUNTIME.with(|rt| {
        let rt = rt.borrow();
        let Some(entry) = rt.signals.get(id) else {
            return (Vec::new(), 0);
        };
        match &entry.kind {
            SignalKind::Memo {
                deps,
                last_checked_epoch,
                ..
            } => {
                if rt.global_epoch <= *last_checked_epoch {
                    return (Vec::new(), *last_checked_epoch);
                }
                (deps.iter().copied().collect(), *last_checked_epoch)
            }
            SignalKind::State => (Vec::new(), 0),
        }
    });
    if deps_to_check.is_empty() {
        return;
    }

    assert!(
        RUNTIME.with(|rt| rt.borrow_mut().refreshing_memos.insert(id)),
        "Cycle in Sagui memo dependencies",
    );
    let _refresh = MemoRefresh(id);

    // Recursively refresh any upstream memos first.
    for dep in &deps_to_check {
        let is_memo = RUNTIME.with(|rt| {
            rt.borrow()
                .signals
                .get(*dep)
                .is_some_and(|e| matches!(e.kind, SignalKind::Memo { .. }))
        });
        if is_memo {
            refresh_memo_if_needed(*dep);
        }
    }

    let any_dirty = RUNTIME.with(|rt| {
        let rt = rt.borrow();
        deps_to_check.iter().any(|dep| {
            rt.signals
                .get(*dep)
                .is_some_and(|e| e.version > last_checked)
        })
    });
    if !any_dirty {
        RUNTIME.with(|rt| {
            let mut rt = rt.borrow_mut();
            let epoch = rt.global_epoch;
            if let Some(entry) = rt.signals.get_mut(id)
                && let SignalKind::Memo {
                    last_checked_epoch, ..
                } = &mut entry.kind
            {
                *last_checked_epoch = epoch;
            }
        });
        return;
    }

    // Invoke the computation outside the arena borrow so it may read other signals.
    let taken = RUNTIME.with(|rt| {
        let mut runtime = rt.borrow_mut();
        let entry = runtime.signals.get_mut(id)?;
        let SignalKind::Memo { compute, .. } = &mut entry.kind else {
            return None;
        };
        Some((
            entry.value.clone(),
            compute.take().expect("Memo is already computing"),
        ))
    });
    let Some((value, mut compute)) = taken else {
        return;
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        track_reads(|| compute(&mut *value.borrow_mut()))
    }));

    RUNTIME.with(|rt| {
        let mut runtime = rt.borrow_mut();
        let changed = matches!(&result, Ok((true, _)));
        let epoch = if changed {
            runtime.record_mutation(id)
        } else {
            runtime.global_epoch
        };
        if let Some(entry) = runtime.signals.get_mut(id) {
            if changed {
                entry.version = epoch;
            }
            if let SignalKind::Memo {
                compute: slot_compute,
                deps: slot_deps,
                last_checked_epoch,
            } = &mut entry.kind
            {
                *slot_compute = Some(compute);
                if let Ok((_, new_deps)) = &result {
                    *last_checked_epoch = epoch;
                    let previous = std::mem::replace(slot_deps, new_deps.clone());
                    replace_edges(&mut runtime.memo_dependents, id.data(), &previous, new_deps);
                }
            }
        }
    });
    if let Err(panic) = result {
        RUNTIME.with(|rt| rt.borrow_mut().pending_memos.push(id.data()));
        resume_unwind(panic);
    }
}

struct ReadTracking(bool);

impl ReadTracking {
    fn start() -> Self {
        RUNTIME.with(|rt| {
            let mut runtime = rt.borrow_mut();
            runtime.tracking_stack.push(FxHashSet::default());
            runtime.last_read = None;
        });
        Self(true)
    }

    fn stop() -> FxHashSet<SignalId> {
        RUNTIME.with(|rt| {
            let mut runtime = rt.borrow_mut();
            runtime.last_read = None;
            runtime.tracking_stack.pop().unwrap_or_default()
        })
    }

    fn finish(mut self) -> FxHashSet<SignalId> {
        self.0 = false;
        Self::stop()
    }
}

impl Drop for ReadTracking {
    fn drop(&mut self) {
        if self.0 {
            Self::stop();
        }
    }
}

/// Runs f while recording every SignalId read during its execution.
pub fn track_reads<R>(f: impl FnOnce() -> R) -> (R, FxHashSet<SignalId>) {
    // A shell, like those below: every closure would get a copy of the rest.
    let (mut f, mut result) = (Some(f), None);
    let reads = track_shared(&mut || result = f.take().map(|f| f()));
    (result.unwrap_or_else(|| wrong_type()), reads)
}

#[inline(never)]
fn track_shared(f: &mut dyn FnMut()) -> FxHashSet<SignalId> {
    let tracking = ReadTracking::start();
    f();
    tracking.finish()
}

/// Records `ids`, read inside a nested [`track_reads`], as read by the enclosing
/// evaluation too.
#[doc(hidden)]
pub fn track_again(ids: &FxHashSet<SignalId>) {
    RUNTIME.with(|rt| {
        if let Some(deps) = rt.borrow_mut().tracking_stack.last_mut() {
            deps.extend(ids);
        }
    });
}

/// Runs f without recording any reactive dependencies on the enclosing evaluation.
pub fn untracked<R>(f: impl FnOnce() -> R) -> R {
    let (mut f, mut result) = (Some(f), None);
    untracked_shared(&mut || result = f.take().map(|f| f()));
    result.unwrap_or_else(|| wrong_type())
}

#[inline(never)]
fn untracked_shared(f: &mut dyn FnMut()) {
    let _tracking = ReadTracking::start();
    f();
}

/// Returns the current global mutation epoch (monotonically increasing).
pub fn current_epoch() -> u64 {
    RUNTIME.with(|rt| rt.borrow().global_epoch)
}

/// Checks whether a previously tracked dependency changed after the supplied epoch.
pub fn dependencies_changed_since(dependencies: &FxHashSet<SignalId>, epoch: u64) -> bool {
    RUNTIME.with(|rt| {
        let runtime = rt.borrow();
        dependencies.iter().any(|id| {
            runtime
                .signals
                .get(*id)
                .is_none_or(|entry| entry.version > epoch)
        })
    })
}

/// Refreshes affected memos and returns all signals that changed after the supplied epoch.
///
/// The change log is shared by every tree. A tree that falls behind the retained log
/// reads current signal versions once to catch up.
pub fn dirty_signals_since(since_epoch: u64) -> (u64, Vec<SignalId>) {
    settle_memos();
    RUNTIME.with(|rt| {
        let runtime = rt.borrow();
        let epoch = runtime.global_epoch;
        if epoch <= since_epoch {
            return (epoch, Vec::new());
        }

        let dirty = if since_epoch >= runtime.dirty_log_floor {
            let start = runtime
                .dirty_log
                .partition_point(|(epoch, _)| *epoch <= since_epoch);
            runtime
                .dirty_log
                .iter()
                .skip(start)
                .map(|(_, id)| *id)
                .collect::<FxHashSet<_>>()
                .into_iter()
                .collect()
        } else {
            runtime
                .signals
                .iter()
                .filter_map(|(id, entry)| (entry.version > since_epoch).then_some(id))
                .collect()
        };
        (epoch, dirty)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_scopes_removes_pending_work_and_runtime_edges() {
        let source = RwSignal::new(0);
        let baseline = RUNTIME.with(|rt| {
            let runtime = rt.borrow();
            (runtime.signals.len(), runtime.effects.len())
        });
        let runs = Rc::new(Cell::new(0));
        for value in 1..30 {
            let mut scope = ReactiveScope::new();
            let local = scope.signal(value);
            let memo = scope.memo(move || source.get() + local.get());
            let runs = runs.clone();
            scope.effect(move || {
                memo.get();
                runs.set(runs.get() + 1);
            });
            source.set(value);
            drop(scope);

            RUNTIME.with(|rt| {
                let runtime = rt.borrow();
                assert_eq!((runtime.signals.len(), runtime.effects.len()), baseline);
                assert!(runtime.memo_dependents.is_empty());
                assert!(runtime.effect_dependents.is_empty());
                assert!(runtime.pending_memos.queue.is_empty());
                assert!(runtime.pending_effects.queue.is_empty());
            });
        }
        flush_effects();
        assert_eq!(runs.get(), 29);
    }

    #[test]
    fn observer_reads_committed_signal_immediately_until_dropped() {
        let signal = RwSignal::new(1);
        let seen = Rc::new(std::cell::Cell::new(0));
        let observer = signal.read_only().observe({
            let seen = seen.clone();
            move || seen.set(signal.get())
        });
        signal.write_only().set(2);
        assert_eq!(seen.get(), 2);
        drop(observer);
        signal.set(3);
        assert_eq!(seen.get(), 2);
    }
    use std::cell::Cell;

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

    #[test]
    fn read_write_split_and_memo() {
        let base = RwSignal::new(3);
        let (read, write) = base.split();
        let doubled = Memo::new(move || read.get() * 2);
        assert_eq!(doubled.get(), 6);

        let before = current_epoch();
        write.set(10);
        assert_eq!(doubled.get(), 20);
        let (_, dirty) = dirty_signals_since(before);
        assert!(dirty.contains(&base.id()));
        assert!(dirty.contains(&doubled.id()));
    }

    #[test]
    fn effect_reruns_on_dependency_change() {
        let sig = RwSignal::new(1);
        let observed = Rc::new(Cell::new(0));
        let obs2 = observed.clone();
        let eff = Effect::new(move || {
            obs2.set(sig.get() * 10);
        });
        assert_eq!(observed.get(), 10);
        sig.set(4);
        flush_effects();
        assert_eq!(observed.get(), 40);
        eff.dispose();
        sig.set(9);
        flush_effects();
        assert_eq!(observed.get(), 40);
    }

    #[test]
    fn derived_graph_settles_diamonds_and_effect_writes_in_one_flush() {
        let source = RwSignal::new(0);
        let derived_left = Memo::new(move || source.get() * 3);
        let derived_right = Memo::new(move || source.get() * 7);
        let final_value = Memo::new(move || derived_left.get() + derived_right.get());
        let unchanged = Memo::new(move || final_value.get() % 10);
        let output = RwSignal::new(0);
        let effect_values = Rc::new(RefCell::new(Vec::new()));
        let producer = Effect::new(move || output.set(final_value.get()));
        let observer = Effect::new({
            let effect_values = effect_values.clone();
            move || effect_values.borrow_mut().push(output.get())
        });
        let epoch = current_epoch();
        source.set(1);
        source.set(2);
        flush_effects();

        let (settled_epoch, dirty) = dirty_signals_since(epoch);
        assert!(dirty.contains(&final_value.id()));
        assert!(!dirty.contains(&unchanged.id()));
        assert_eq!(effect_values.borrow().as_slice(), &[0, 20]);
        let (second_tree_epoch, second_tree_dirty) = dirty_signals_since(epoch);
        assert_eq!(settled_epoch, second_tree_epoch);
        assert!(second_tree_dirty.contains(&final_value.id()));
        producer.dispose();
        observer.dispose();
    }

    #[test]
    fn memo_dependencies_follow_active_branch() {
        let branch = RwSignal::new(true);
        let old = RwSignal::new(5);
        let new = RwSignal::new(8);
        let evaluations = Rc::new(Cell::new(0));
        let memo = Memo::new({
            let evaluations = evaluations.clone();
            move || {
                evaluations.set(evaluations.get() + 1);
                if branch.get() { old.get() } else { new.get() }
            }
        });
        branch.set(false);
        flush_effects();
        assert_eq!(memo.get(), 8);
        old.set(6);
        flush_effects();
        assert_eq!(evaluations.get(), 2);
        new.set(9);
        flush_effects();
        assert_eq!(memo.get(), 9);
        assert_eq!(evaluations.get(), 3);
    }

    #[test]
    fn tracked_evaluation_recovers_after_memo_panics() {
        let source = RwSignal::new(0);
        let memo = Memo::new(move || match source.get() {
            1 => panic!("memo failure"),
            value => value,
        });
        source.set(1);
        assert!(catch_unwind(AssertUnwindSafe(flush_effects)).is_err());
        let other = RwSignal::new(7);
        let (_, dependencies) = track_reads(|| other.get());
        assert_eq!(dependencies, FxHashSet::from_iter([other.id()]));
        source.set(2);
        flush_effects();
        assert_eq!(memo.get(), 2);
    }

    #[test]
    fn signal_value_callbacks_can_read_and_write_other_signals() {
        let a = RwSignal::new(2);
        let b = RwSignal::new(3);
        let c = Memo::new(move || a.with(|a| b.with(|b| a + b)));
        assert_eq!(c.get(), 5);
        a.update(|a| {
            *a += b.get();
            b.update(|b| *b *= 2);
        });
        assert_eq!(c.get(), 11);
    }

    #[test]
    fn observer_removed_by_an_earlier_callback_does_not_fire() {
        let source = RwSignal::new(0);
        let other = Rc::new(RefCell::new(None));
        let called = Rc::new(Cell::new(false));
        let _first = source.read_only().observe({
            let other = other.clone();
            move || drop(other.borrow_mut().take())
        });
        *other.borrow_mut() = Some(source.read_only().observe({
            let called = called.clone();
            move || called.set(true)
        }));
        source.set(1);
        assert!(!called.get());
    }

    #[test]
    fn host_write_observer_receives_updates_from_any_signal() {
        let first = RwSignal::new(0);
        let second = RwSignal::new(0);
        let observations = Rc::new(RefCell::new(Vec::new()));
        let guard = observe_writes({
            let observations = observations.clone();
            move || observations.borrow_mut().push((first.get(), second.get()))
        });
        first.set(1);
        second.set(2);
        drop(guard);
        first.set(3);
        assert_eq!(observations.borrow().as_slice(), &[(1, 0), (1, 2)]);
    }

    #[test]
    fn slice_and_validated_signal() {
        #[derive(Clone)]
        struct Form {
            name: String,
        }
        let form = RwSignal::new(Form { name: "Ada".into() });
        let name = form.slice(|f| &f.name, |f| &mut f.name);
        assert_eq!(name.get(), "Ada");
        name.set("Grace".into());
        assert_eq!(form.get().name, "Grace");

        let email = ValidatedSignal::new(String::new(), |s| {
            if s.contains('@') {
                Ok(())
            } else {
                Err("Must contain @")
            }
        });
        assert!(!email.is_valid());
        email.set("ada@example.com".into());
        assert!(email.is_valid());
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;
    #[test]
    fn scope_survives_repeated_mounts_and_unwind() {
        let baseline = || {
            RUNTIME.with(|r| {
                let r = r.borrow();
                (r.signals.len(), r.effects.len())
            })
        };
        let before = baseline();
        for _ in 0..100 {
            let mut owner = ReactiveScope::new();
            owner.run(|| {
                let a = signal(1);
                let b = Memo::new(move || a.get() + 1);
                Effect::new(move || {
                    let _ = b.get();
                });
            });
        }
        assert_eq!(before, baseline());
        let mut owner = ReactiveScope::new();
        let _ = catch_unwind(AssertUnwindSafe(|| {
            owner.run(|| {
                signal(1);
                panic!("mount aborted")
            })
        }));
        assert_eq!(before, baseline());
    }
    #[test]
    fn nested_batches_notify_once_and_release_conflicting_borrows() {
        let mut owner = ReactiveScope::new();
        owner.run(|| {
            let a = signal(0);
            let runs = signal(0);
            Effect::new(move || {
                let _ = a.get();
                runs.update(|n| *n += 1);
            });
            assert!(!a.set_if_changed(0));
            batch(|| {
                a.set(1);
                batch(|| a.set(2));
                assert_eq!(runs.get(), 1);
            });
            assert_eq!(runs.get(), 2);
            assert!(catch_unwind(|| a.with(|_| a.set(4))).is_err());
            assert_eq!(a.get(), 2);
        });
    }
}
