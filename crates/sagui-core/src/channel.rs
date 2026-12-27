//! Typed mailboxes owned by the mounting scope. Only payloads cross threads.
use crate::{
    platform::UiDispatcher,
    reactive::{ReadSignal, RwSignal, batch, on_cleanup, signal},
    timer::debounce,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

/// How often [`UiDispatcher::batches`] delivers at most: once per frame at 60 Hz.
const FRAME: Duration = Duration::from_millis(16);

/// What [`UiDispatcher::batches`] delivers: the values in order, and how many
/// were lost to a full queue since the batch before. It reads as a slice and
/// iterates by value.
///
/// ```
/// use sagui_core::channel::Batch;
/// fn keep(lines: &mut Vec<String>, lost: &mut u64, batch: Batch<String>) {
///     *lost += batch.dropped();
///     lines.extend(batch);
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch<T> {
    items: Vec<T>,
    dropped: u64,
}

impl<T> Batch<T> {
    /// How many values were dropped since the last batch: the oldest ones, when
    /// more came than the queue holds. [`UiSender::dropped`] has the total.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// The values alone.
    pub fn into_vec(self) -> Vec<T> {
        self.items
    }
}

impl<T> std::ops::Deref for Batch<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.items
    }
}

impl<T> IntoIterator for Batch<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Batch<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}

type Receiver = Rc<dyn Fn()>;
thread_local! {
    static RECEIVERS: RefCell<Vec<(usize, Receiver)>> = const { RefCell::new(Vec::new()) };
    static DROPPED: RefCell<Vec<(usize, ReadSignal<u64>)>> = const { RefCell::new(Vec::new()) };
}
fn remove_entry<V>(entries: &mut Vec<(usize, V)>, id: usize) -> Option<V> {
    let pos = entries.iter().position(|(k, _)| *k == id)?;
    Some(entries.swap_remove(pos).1)
}
static NEXT: AtomicUsize = AtomicUsize::new(1);

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SendError<T> {
    Full(T),
    Closed(T),
}

/// A nonblocking worker handle. A full ordered queue returns ownership of the payload.
pub struct UiSender<T> {
    id: usize,
    dispatcher: UiDispatcher,
    queue: Weak<Mutex<VecDeque<T>>>,
    capacity: Option<usize>,
    /// Set for batches: a full queue drops its oldest value and counts it.
    dropped: Option<Arc<AtomicU64>>,
}

impl<T> Clone for UiSender<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            dispatcher: self.dispatcher.clone(),
            queue: self.queue.clone(),
            capacity: self.capacity,
            dropped: self.dropped.clone(),
        }
    }
}

impl<T: Send + 'static> UiSender<T> {
    pub fn send(&self, value: T) -> Result<(), SendError<T>> {
        let Some(queue) = self.queue.upgrade() else {
            return Err(SendError::Closed(value));
        };
        let mut pending = queue.lock().unwrap();
        let wake = pending.is_empty();
        let full = self.capacity.is_some_and(|limit| pending.len() >= limit);
        let previous = match &self.dropped {
            Some(dropped) if full => {
                dropped.fetch_add(1, Ordering::Relaxed);
                pending.pop_front()
            }
            _ if full => return Err(SendError::Full(value)),
            _ if self.capacity.is_none() => pending.pop_back(),
            _ => None,
        };
        pending.push_back(value);
        drop(pending);
        drop(previous);
        if wake {
            let id = self.id;
            self.dispatcher.post(move || {
                let receiver = RECEIVERS.with(|r| {
                    r.borrow()
                        .iter()
                        .find(|(k, _)| *k == id)
                        .map(|(_, v)| v.clone())
                });
                if let Some(receiver) = receiver {
                    receiver();
                }
            });
        }
        Ok(())
    }

    /// How many values a sender made by [`UiDispatcher::batches`] has dropped
    /// because they came faster than they were delivered. 0 for other senders.
    pub fn dropped(&self) -> u64 {
        self.dropped
            .as_ref()
            .map_or(0, |dropped| dropped.load(Ordering::Relaxed))
    }

    /// [`dropped`](Self::dropped) as a signal for a view, brought up to date with
    /// each delivery. Call it on the UI thread.
    ///
    /// # Panics
    ///
    /// Off the UI thread, for a sender not made by [`UiDispatcher::batches`], and
    /// once the view that made it is gone.
    pub fn dropped_signal(&self) -> ReadSignal<u64> {
        DROPPED
            .with(|signals| {
                signals
                    .borrow()
                    .iter()
                    .find(|(k, _)| *k == self.id)
                    .map(|(_, v)| *v)
            })
            .expect("dropped_signal() is for a live batches() sender, on the UI thread")
    }
}

impl UiDispatcher {
    /// Deliver messages in order on this UI dispatcher. Create inside a mounted component.
    ///
    /// # Panics
    ///
    /// When `capacity` is 0.
    pub fn channel<T: Send + 'static>(
        &self,
        capacity: usize,
        receive: impl FnMut(T) + 'static,
    ) -> UiSender<T> {
        assert!(capacity > 0, "channel needs positive capacity");
        self.mailbox(Some(capacity), receive)
    }

    /// Coalesce queued progress reports. Only the most recent value is delivered.
    pub fn latest_channel<T: Send + 'static>(
        &self,
        receive: impl FnMut(T) + 'static,
    ) -> UiSender<T> {
        self.mailbox(None, receive)
    }

    /// Delivers what was sent as one [`Batch`], in order, at most once per frame.
    /// For a stream of messages: the queue holds `capacity` of them, and when it
    /// is full the oldest is dropped and counted, see [`Batch::dropped`].
    ///
    /// Create it inside a mounted view. Sending answers
    /// [`SendError::Closed`] once that view is gone, which tells the producer to
    /// stop.
    ///
    /// ```ignore
    /// let lines = signal(Vec::new());
    /// let sender = ui_dispatcher().unwrap().batches(1_000, move |batch: Batch<String>| {
    ///     lines.update(|lines| lines.extend(batch));
    /// });
    /// std::thread::spawn(move || while sender.send(read_line()).is_ok() {});
    /// ```
    ///
    /// # Panics
    ///
    /// When `capacity` is 0, and outside a mounted view.
    pub fn batches<T: Send + 'static>(
        &self,
        capacity: usize,
        mut receive: impl FnMut(Batch<T>) + 'static,
    ) -> UiSender<T> {
        assert!(capacity > 0, "batches need positive capacity");
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let dropped = Arc::new(AtomicU64::new(0));
        let sender = UiSender {
            id,
            dispatcher: self.clone(),
            capacity: Some(capacity),
            queue: Arc::downgrade(&queue),
            dropped: Some(dropped.clone()),
        };
        let lost = signal(0);
        // Set from the first value of a batch until it is delivered, so that
        // later ones do not put the delivery off.
        let armed = Rc::new(Cell::new(false));
        let waiting = armed.clone();
        // The part of `dropped` that earlier batches told of.
        let mut told = 0;
        let deliver = debounce(FRAME, move || {
            waiting.set(false);
            let values: Vec<T> = std::mem::take(&mut *queue.lock().unwrap()).into();
            if !values.is_empty() {
                batch(|| {
                    let total = dropped.load(Ordering::Relaxed);
                    lost.set_if_changed(total);
                    let since = total - std::mem::replace(&mut told, total);
                    receive(Batch {
                        items: values,
                        dropped: since,
                    });
                });
            }
        });
        DROPPED.with(|signals| signals.borrow_mut().push((id, lost.read_only())));
        assert!(
            on_cleanup(move || {
                let removed = RECEIVERS.try_with(|r| remove_entry(&mut r.borrow_mut(), id));
                drop(removed);
                let _ = DROPPED.try_with(|signals| remove_entry(&mut signals.borrow_mut(), id));
            }),
            "create batches in a mounted view"
        );
        let receiver = Rc::new(move || {
            if !armed.replace(true) {
                deliver.call();
            }
        });
        RECEIVERS.with(|r| r.borrow_mut().push((id, receiver)));
        sender
    }

    fn mailbox<T: Send + 'static>(
        &self,
        capacity: Option<usize>,
        receive: impl FnMut(T) + 'static,
    ) -> UiSender<T> {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let sender = UiSender {
            id,
            dispatcher: self.clone(),
            capacity,
            queue: Arc::downgrade(&queue),
            dropped: None,
        };
        let receive = RefCell::new(receive);
        assert!(
            on_cleanup(move || {
                let removed = RECEIVERS.try_with(|r| remove_entry(&mut r.borrow_mut(), id));
                drop(removed);
            }),
            "create channels in a mounted view or ReactiveScope::run"
        );
        let receiver = Rc::new(move || {
            let batch = std::mem::take(&mut *queue.lock().unwrap());
            for value in batch {
                if !RECEIVERS.with(|r| r.borrow().iter().any(|(k, _)| *k == id)) {
                    break;
                }
                receive.borrow_mut()(value);
            }
        });
        RECEIVERS.with(|r| r.borrow_mut().push((id, receiver)));
        sender
    }
}

impl<T: Send + 'static> RwSignal<T> {
    pub fn sender(self, dispatcher: &UiDispatcher) -> UiSender<T> {
        dispatcher.latest_channel(move |value| {
            if self.is_alive() {
                self.set(value)
            }
        })
    }
}

#[test]
fn workers_only_touch_live_owners() {
    use crate::reactive::{ReactiveScope, signal};
    let (tx, rx) = std::sync::mpsc::channel();
    let dispatcher = UiDispatcher::new(move |task| tx.send(task).unwrap());
    let mut first = ReactiveScope::new();
    let mut second = ReactiveScope::new();
    let a = signal(0);
    let b = signal(0);
    let ordered = first.run(|| dispatcher.channel(2, move |n| a.update(|a| *a = *a * 10 + n)));
    let latest = second.run(|| b.sender(&dispatcher));
    let (ordered, latest) = std::thread::spawn(move || {
        ordered.send(1).unwrap();
        ordered.send(2).unwrap();
        assert_eq!(ordered.send(3), Err(SendError::Full(3)));
        for n in 1..=20 {
            latest.send(n).unwrap();
        }
        (ordered, latest)
    })
    .join()
    .unwrap();
    assert_eq!(a.get(), 0);
    let tasks: Vec<_> = rx.try_iter().collect();
    assert_eq!(tasks.len(), 2);
    for task in tasks {
        task();
    }
    assert_eq!((a.get(), b.get()), (12, 20));
    ordered.send(3).unwrap();
    drop(first);
    latest.send(25).unwrap();
    for task in rx.try_iter() {
        task();
    }
    assert_eq!((a.get(), b.get()), (12, 25));
    assert_eq!(ordered.send(4), Err(SendError::Closed(4)));
}
