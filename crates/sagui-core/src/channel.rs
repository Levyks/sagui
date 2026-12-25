//! Typed mailboxes owned by the mounting scope. Only payloads cross threads.
use crate::{
    platform::UiDispatcher,
    reactive::{RwSignal, on_cleanup},
};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
};

type Receiver = Rc<dyn Fn()>;
thread_local! {
    static RECEIVERS:RefCell<HashMap<usize,Receiver>>=RefCell::new(HashMap::new());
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
}

impl<T> Clone for UiSender<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            dispatcher: self.dispatcher.clone(),
            queue: self.queue.clone(),
            capacity: self.capacity,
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
        if let Some(limit) = self.capacity
            && pending.len() >= limit
        {
            return Err(SendError::Full(value));
        }
        let previous = if self.capacity.is_none() {
            pending.pop_back()
        } else {
            None
        };
        pending.push_back(value);
        drop(pending);
        drop(previous);
        if wake {
            let id = self.id;
            self.dispatcher.post(move || {
                let receiver = RECEIVERS.with(|r| r.borrow().get(&id).cloned());
                if let Some(receiver) = receiver {
                    receiver();
                }
            });
        }
        Ok(())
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
        };
        let receive = RefCell::new(receive);
        assert!(
            on_cleanup(move || {
                let removed = RECEIVERS.try_with(|r| r.borrow_mut().remove(&id));
                drop(removed);
            }),
            "create channels in a mounted view or ReactiveScope::run"
        );
        let receiver = Rc::new(move || {
            let batch = std::mem::take(&mut *queue.lock().unwrap());
            for value in batch {
                if !RECEIVERS.with(|r| r.borrow().contains_key(&id)) {
                    break;
                }
                receive.borrow_mut()(value);
            }
        });
        RECEIVERS.with(|r| r.borrow_mut().insert(id, receiver));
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
