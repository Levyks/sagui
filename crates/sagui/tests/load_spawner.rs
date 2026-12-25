//! `App::spawner`: futures that run on another thread.
#![cfg(all(feature = "headless", not(target_arch = "wasm32")))]

use sagui::headless::{Replies, TestApp};
use sagui::prelude::*;
use std::{
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::Thread,
    time::{Duration, Instant},
};

struct Unpark(Thread);
impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// The smallest executor: a thread for each future.
fn spawn_threads() -> App {
    App::new().spawner(|future| {
        std::thread::spawn(move || {
            let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
            let mut future = pin!(future);
            while future.as_mut().poll(&mut Context::from_waker(&waker)) == Poll::Pending {
                std::thread::park();
            }
        });
    })
}

fn wait(ui: &mut TestApp, what: impl Fn(&mut TestApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !what(ui) {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(5));
        ui.run_tasks();
    }
}

fn shows(ui: &mut TestApp, text: &str) -> bool {
    ui.semantics().iter().any(|node| node.name() == text)
}

#[test]
fn answers_come_back_and_dropped_requests_are_stopped() {
    let _app = spawn_threads();
    let replies = Replies::<String>::new();
    let server = replies.clone();
    let id = signal(1);
    let mut ui = TestApp::builder().mount(move || {
        load(move || {
            id.get();
            server.request()
        })
        .view(|value: String| label(value))
    });
    // Nothing flashes at first.
    assert!(!shows(&mut ui, "Loading…"));
    ui.advance_time(Duration::from_millis(100));
    ui.advance_time(Duration::from_millis(100));
    assert!(shows(&mut ui, "Loading…"));
    id.set(2);
    // The future of the first request never woke by itself, and is dropped.
    wait(&mut ui, |_| replies.abandoned() == 1);
    replies.answer("Ada".into());
    wait(&mut ui, |ui| shows(ui, "Ada"));
}
