//! [`Replies`]: requests that a test answers itself.
use std::{
    collections::VecDeque,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll, Waker},
};

struct Waiting<T> {
    id: u64,
    answer: Option<Result<T, String>>,
    waker: Option<Waker>,
}

struct Inner<T> {
    /// The requests not finished yet, oldest first.
    waiting: VecDeque<Waiting<T>>,
    /// Answers given before anything asked.
    ready: VecDeque<Result<T, String>>,
    requested: u64,
    abandoned: usize,
}

/// A stand-in for a server: a source of futures that the test answers, fails or
/// leaves waiting. Give `replies.request()` to `load` or `task` where the
/// application would make its real request, then decide in the test what
/// happens. Nothing runs by itself and no real time passes: let the UI see an
/// answer with [`run_tasks`](crate::TestHarness::run_tasks), and let time pass
/// with [`advance_time`](crate::TestHarness::advance_time).
///
/// ```ignore
/// let replies = Replies::<String>::new();
/// let server = replies.clone();
/// let mut ui = TestApp::new(dyn_view(|| (), move |_| {
///     let server = server.clone();
///     load(move || server.request()).view(|name| label(name))
/// }));
/// replies.answer("Ada".into());
/// ui.run_tasks();
/// ```
pub struct Replies<T>(Arc<Mutex<Inner<T>>>);

impl<T> Clone for Replies<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Replies<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Replies<T> {
    /// A source with no requests yet.
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Inner {
            waiting: VecDeque::new(),
            ready: VecDeque::new(),
            requested: 0,
            abandoned: 0,
        })))
    }

    /// The future of one more request.
    pub fn request(&self) -> Request<T> {
        let mut inner = self.0.lock().unwrap();
        inner.requested += 1;
        let id = inner.requested;
        let answer = inner.ready.pop_front();
        inner.waiting.push_back(Waiting {
            id,
            answer,
            waker: None,
        });
        Request {
            id,
            source: self.clone(),
            done: false,
        }
    }

    /// Answers the oldest request that waits, or else the next one made.
    pub fn answer(&self, value: T) {
        self.settle(Ok(value));
    }

    /// Fails the oldest request that waits, or else the next one made.
    pub fn fail(&self, error: impl Into<String>) {
        self.settle(Err(error.into()));
    }

    /// Answers the newest request that waits, to test an answer that overtakes
    /// an older one.
    ///
    /// # Panics
    ///
    /// When nothing waits.
    pub fn answer_latest(&self, value: T) {
        let mut inner = self.0.lock().unwrap();
        let request = inner
            .waiting
            .iter_mut()
            .rev()
            .find(|request| request.answer.is_none())
            .expect("no request is waiting");
        request.answer = Some(Ok(value));
        let waker = request.waker.take();
        drop(inner);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn settle(&self, answer: Result<T, String>) {
        let mut inner = self.0.lock().unwrap();
        let Some(request) = inner.waiting.iter_mut().find(|r| r.answer.is_none()) else {
            inner.ready.push_back(answer);
            return;
        };
        request.answer = Some(answer);
        let waker = request.waker.take();
        drop(inner);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// How many requests wait for an answer.
    pub fn waiting(&self) -> usize {
        let inner = self.0.lock().unwrap();
        inner.waiting.iter().filter(|r| r.answer.is_none()).count()
    }

    /// How many requests were made in all.
    pub fn requested(&self) -> usize {
        self.0.lock().unwrap().requested as usize
    }

    /// How many requests were dropped before they finished, as when the view
    /// that made them went away or a newer request replaced them.
    pub fn abandoned(&self) -> usize {
        self.0.lock().unwrap().abandoned
    }
}

/// One request to a [`Replies`].
pub struct Request<T> {
    id: u64,
    source: Replies<T>,
    done: bool,
}

impl<T> Future for Request<T> {
    type Output = Result<T, String>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut inner = self.source.0.lock().unwrap();
        let Some(at) = inner.waiting.iter().position(|r| r.id == self.id) else {
            return Poll::Pending;
        };
        match inner.waiting[at].answer.take() {
            Some(answer) => {
                inner.waiting.remove(at);
                drop(inner);
                self.done = true;
                Poll::Ready(answer)
            }
            None => {
                inner.waiting[at].waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl<T> Drop for Request<T> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let Ok(mut inner) = self.source.0.lock() else {
            return;
        };
        inner.abandoned += 1;
        let at = inner.waiting.iter().position(|r| r.id == self.id);
        let removed = at.and_then(|at| inner.waiting.remove(at));
        drop(inner);
        drop(removed);
    }
}
