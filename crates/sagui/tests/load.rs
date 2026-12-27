//! `load`, `task` and `UiDispatcher::batches`.
#![cfg(feature = "headless")]

use sagui::headless::{Replies, TestApp};
use sagui::prelude::*;
use std::{cell::Cell, rc::Rc, time::Duration};

/// A page with one load, whose handle the test keeps.
fn page(
    replies: &Replies<String>,
    make: impl Fn(Load<String>) -> Load<String> + 'static,
) -> (TestApp, Load<String>, RwSignal<bool>) {
    let server = replies.clone();
    let kept = Rc::new(Cell::new(None));
    let shown = signal(true);
    let out = kept.clone();
    let ui = TestApp::builder().size(400, 300).mount(move || {
        let load = make(load(move || server.request()));
        out.set(Some(load));
        show(shown, load.view(|value: String| label(value)))
    });
    (ui, kept.get().expect("mounted"), shown)
}

fn count(ui: &mut TestApp, text: &str) -> usize {
    ui.semantics()
        .iter()
        .filter(|node| node.name() == text)
        .count()
}

fn pass(ui: &mut TestApp, seconds: u64) {
    ui.advance_time(Duration::from_secs(seconds));
    ui.run_tasks();
}

#[test]
fn a_value_arrives_after_loading() {
    let replies = Replies::new();
    let (mut ui, load, _) = page(&replies, |load| load);
    assert_eq!(count(&mut ui, "Loading…"), 1);
    assert_eq!(load.state(), LoadState::Loading);
    replies.answer("Ada".into());
    ui.run_tasks();
    assert_eq!(count(&mut ui, "Ada"), 1);
    assert_eq!(count(&mut ui, "Loading…"), 0);
    assert_eq!(load.state(), LoadState::Ready);
    assert_eq!(load.value().as_deref(), Some("Ada"));
}

#[test]
fn a_future_that_is_ready_never_shows_loading() {
    let replies = Replies::new();
    replies.answer("Ada".into());
    let (mut ui, load, _) = page(&replies, |load| load);
    assert_eq!(count(&mut ui, "Ada"), 1);
    assert_eq!(count(&mut ui, "Loading…"), 0);
    assert_eq!(load.state(), LoadState::Ready);
}

#[test]
fn a_failure_offers_to_retry() {
    let replies = Replies::new();
    let (mut ui, load, _) = page(&replies, |load| load);
    replies.fail("no route to host");
    ui.run_tasks();
    assert_eq!(count(&mut ui, "no route to host"), 1);
    assert_eq!(load.state(), LoadState::Failed);
    ui.button("Retry").click();
    assert_eq!(count(&mut ui, "Loading…"), 1);
    assert_eq!(count(&mut ui, "no route to host"), 0);
    replies.answer("Ada".into());
    ui.run_tasks();
    assert_eq!(count(&mut ui, "Ada"), 1);
    assert_eq!(load.error(), None);
}

#[test]
fn a_refresh_keeps_the_value_also_when_it_fails() {
    let replies = Replies::new();
    replies.answer("Ada".into());
    let (mut ui, load, _) = page(&replies, |load| load);
    load.refresh();
    ui.run_tasks();
    assert!(load.is_refreshing());
    assert_eq!(count(&mut ui, "Ada"), 1);
    // The busy mark.
    assert_eq!(count(&mut ui, "Loading…"), 1);
    replies.fail("timed out");
    ui.run_tasks();
    assert_eq!(count(&mut ui, "Ada"), 1);
    assert_eq!(count(&mut ui, "timed out"), 1);
    assert_eq!(load.state(), LoadState::Failed);
    ui.button("Retry").click();
    assert_eq!(count(&mut ui, "Ada"), 1);
    replies.answer("Grace".into());
    ui.run_tasks();
    assert_eq!(count(&mut ui, "Grace"), 1);
    assert_eq!(count(&mut ui, "timed out"), 0);
    assert_eq!(count(&mut ui, "Loading…"), 0);
}

#[test]
fn a_change_asks_again_and_the_newest_answer_wins() {
    let replies = Replies::<String>::new();
    let server = replies.clone();
    let id = signal(1);
    let asked = signal(Vec::new());
    let mut ui = TestApp::builder().mount(move || {
        load(move || {
            let id = id.get();
            asked.update(|asked: &mut Vec<i32>| asked.push(id));
            server.request()
        })
        .view(|value: String| label(value))
    });
    id.set(2);
    ui.run_tasks();
    assert_eq!(asked.get(), [1, 2]);
    assert_eq!((replies.requested(), replies.abandoned()), (2, 1));
    replies.answer("second".into());
    ui.run_tasks();
    assert_eq!(count(&mut ui, "second"), 1);
    // The old value goes: it is not what is asked for now.
    id.set(3);
    ui.run_tasks();
    assert_eq!(count(&mut ui, "second"), 0);
    assert_eq!(count(&mut ui, "Loading…"), 1);
}

#[test]
fn a_load_stops_when_its_view_goes() {
    let replies = Replies::<String>::new();
    let server = replies.clone();
    let open = signal(true);
    let mut ui = TestApp::builder().mount(move || {
        dyn_view(
            move || open.get(),
            move |&open| {
                let server = server.clone();
                if open {
                    load(move || server.request())
                        .view(|value: String| label(value))
                        .boxed()
                } else {
                    label("closed").boxed()
                }
            },
        )
    });
    assert_eq!(replies.waiting(), 1);
    open.set(false);
    ui.run_tasks();
    assert_eq!((replies.waiting(), replies.abandoned()), (0, 1));
    replies.answer("late".into());
    ui.run_tasks();
    assert_eq!(count(&mut ui, "closed"), 1);
}

#[test]
fn a_panic_is_a_failure() {
    let mut ui = TestApp::builder().mount(|| {
        load(|| async {
            if true {
                panic!("expected by the test");
            }
            Ok::<String, String>(String::new())
        })
        .view(|value| label(value))
    });
    assert_eq!(count(&mut ui, "Could not load"), 1);
}

#[test]
#[should_panic(expected = "the request wrote a signal that it reads")]
fn a_request_that_writes_what_it_reads_says_so() {
    let n = signal(0);
    TestApp::builder().mount(move || {
        load(move || {
            n.set(n.get() + 1);
            async { Ok::<(), String>(()) }
        })
        .view(|()| label("done"))
    });
}

#[test]
fn own_views_replace_the_default_ones() {
    let replies = Replies::new();
    let (mut ui, _, _) = page(&replies, |load| {
        load.loading_view(|| label("wait"))
            .error_view(|message, retry| {
                button(format!("Again: {message}")).on_click(move || retry())
            })
    });
    assert_eq!(count(&mut ui, "wait"), 1);
    replies.fail("no");
    ui.run_tasks();
    ui.button("Again: no").click();
    assert_eq!(replies.requested(), 2);
}

#[test]
fn every_waits_for_slow_requests_and_pauses_out_of_sight() {
    let replies = Replies::new();
    let (mut ui, load, shown) = page(&replies, |load| load.every(Duration::from_secs(5)));
    // Slower than the interval: nothing piles up.
    for _ in 0..4 {
        pass(&mut ui, 5);
    }
    assert_eq!(replies.requested(), 1);
    replies.answer("one".into());
    ui.run_tasks();
    pass(&mut ui, 5);
    assert_eq!(replies.requested(), 2);
    assert!(load.is_refreshing());
    // A timed refresh shows no mark.
    assert_eq!(count(&mut ui, "Loading…"), 0);
    replies.answer("two".into());
    ui.run_tasks();

    ui.set_window_hidden(true);
    pass(&mut ui, 5);
    pass(&mut ui, 5);
    assert_eq!(replies.requested(), 2);
    ui.set_window_hidden(false);
    pass(&mut ui, 1);
    assert_eq!(replies.requested(), 3, "catches up");
    replies.answer("three".into());
    ui.run_tasks();

    shown.set(false);
    ui.run_tasks();
    pass(&mut ui, 5);
    pass(&mut ui, 5);
    assert_eq!(replies.requested(), 3);
    shown.set(true);
    ui.run_tasks();
    pass(&mut ui, 1);
    assert_eq!(replies.requested(), 4);
    assert_eq!(count(&mut ui, "three"), 1);
}

#[test]
fn every_keeps_the_error_on_screen_while_it_tries_again() {
    let replies = Replies::new();
    let (mut ui, _, _) = page(&replies, |load| load.every(Duration::from_secs(5)));
    replies.fail("down");
    ui.run_tasks();
    pass(&mut ui, 5);
    assert_eq!(replies.requested(), 2);
    assert_eq!(count(&mut ui, "down"), 1);
}

#[test]
fn every_works_without_a_view() {
    let replies = Replies::<String>::new();
    let server = replies.clone();
    let mut ui = TestApp::builder().mount(move || {
        let load = load(move || server.request()).every(Duration::from_secs(5));
        label(move || load.value().unwrap_or_default())
    });
    replies.answer("one".into());
    ui.run_tasks();
    pass(&mut ui, 5);
    assert_eq!(replies.requested(), 2);
    ui.set_window_hidden(true);
    replies.answer("two".into());
    ui.run_tasks();
    pass(&mut ui, 5);
    assert_eq!(replies.requested(), 2);
    ui.set_window_hidden(false);
    assert_eq!(replies.requested(), 3);
}

#[test]
fn an_action_is_busy_once_and_reports_its_error() {
    let replies = Replies::<()>::new();
    let server = replies.clone();
    let done = signal(0);
    let mut ui = TestApp::builder().mount(move || {
        let delete =
            task(move |()| server.request()).on_success(move |()| done.update(|done| *done += 1));
        button("Delete stream").action(delete)
    });
    ui.button("Delete stream").click();
    ui.button("Delete stream").expect_disabled();
    ui.button("Delete stream").expect_focused();
    ui.press_key(Key::Enter, Modifiers::empty());
    let middle = ui.button("Delete stream").bounds().center();
    ui.click_at(middle);
    assert_eq!(replies.requested(), 1);
    replies.fail("not allowed");
    ui.run_tasks();
    ui.button("Delete stream").expect_enabled();
    ui.button("Delete stream").expect_focused();
    assert!(
        ui.semantics()
            .iter()
            .any(|node| node.node.description() == Some("not allowed"))
    );
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(replies.requested(), 2);
    assert!(
        ui.semantics()
            .iter()
            .all(|node| node.node.description() != Some("not allowed"))
    );
    replies.answer(());
    ui.run_tasks();
    assert_eq!(done.get(), 1);
}

#[test]
fn an_action_stops_with_its_view() {
    let replies = Replies::<()>::new();
    let server = replies.clone();
    let open = signal(true);
    let mut ui = TestApp::builder().mount(move || show_when(open, server.clone()));
    ui.button("Go").click();
    open.set(false);
    ui.run_tasks();
    assert_eq!((replies.waiting(), replies.abandoned()), (0, 1));
}

fn show_when(open: RwSignal<bool>, server: Replies<()>) -> impl View {
    dyn_view(
        move || open.get(),
        move |&open| {
            let server = server.clone();
            if open {
                let go = task(move |()| server.request());
                button("Go").action(go).boxed()
            } else {
                label("closed").boxed()
            }
        },
    )
}

#[test]
fn batches_drop_the_oldest_and_count_them() {
    let got = signal(Vec::<Vec<u32>>::new());
    let since = signal(Vec::new());
    let sender = Rc::new(Cell::new(None));
    let dropped = Rc::new(Cell::new(None));
    let (kept, lost) = (sender.clone(), dropped.clone());
    let open = signal(true);
    let mut ui = TestApp::builder().mount(move || {
        dyn_view(
            move || open.get(),
            move |&open| {
                if open {
                    let tx = ui_dispatcher().expect("a dispatcher").batches(
                        3,
                        move |batch: Batch<u32>| {
                            since.update(|since| since.push(batch.dropped()));
                            assert_eq!(batch.first(), batch.iter().min(), "a slice");
                            got.update(|got| got.push(batch.into_vec()));
                        },
                    );
                    lost.set(Some(tx.dropped_signal()));
                    kept.set(Some(tx));
                }
                label("stream")
            },
        )
    });
    let tx = sender.take().expect("mounted");
    let dropped = dropped.get().expect("mounted");
    let worker = tx.clone();
    std::thread::spawn(move || (1..=5).for_each(|n| worker.send(n).expect("open")))
        .join()
        .expect("sent");
    ui.run_tasks();
    assert!(got.get().is_empty(), "not before the frame");
    ui.advance_time(Duration::from_millis(16));
    ui.advance_time(Duration::from_millis(16));
    assert_eq!(got.get(), [vec![3, 4, 5]]);
    assert_eq!((dropped.get(), tx.dropped()), (2, 2));
    tx.send(6).expect("open");
    ui.run_until_idle();
    assert_eq!(got.get().last(), Some(&vec![6]));
    // Two lost before the first batch, and none since.
    assert_eq!(since.get(), [2, 0]);
    open.set(false);
    ui.run_tasks();
    assert_eq!(tx.send(7), Err(SendError::Closed(7)));
}

thread_local! {
    static PORTUGUESE: Signal<bool> = signal(false);
}

/// An error whose text is in the language of the moment, as the messages of an
/// application are. It may cross threads.
#[derive(Clone, Debug, PartialEq)]
struct Denied {
    code: u16,
}

impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if PORTUGUESE.with(|p| p.get()) {
            "Negado"
        } else {
            "Denied"
        })
    }
}

#[test]
fn the_text_of_an_error_follows_the_language() {
    PORTUGUESE.with(|p| p.set(false));
    let error = Denied { code: 403 };
    let kept = Rc::new(Cell::new(None));
    let out = kept.clone();
    let mut ui = TestApp::builder().size(400, 300).mount(move || {
        let failing = error.clone();
        let load = load(move || {
            let error = failing.clone();
            async move { Err::<String, _>(error) }
        });
        let action = task(move |()| {
            let error = error.clone();
            async move { Err::<(), _>(error) }
        });
        action.run(());
        out.set(Some((load, action)));
        col![
            load.view(|value: String| label(value)),
            label(move || format!("Task: {}", action.error().unwrap_or_default())),
        ]
    });
    let (load, action) = kept.get().unwrap();
    assert_eq!(count(&mut ui, "Denied"), 1);
    assert_eq!(count(&mut ui, "Task: Denied"), 1);
    PORTUGUESE.with(|p| p.set(true));
    ui.pump_frame();
    assert_eq!(count(&mut ui, "Negado"), 1);
    assert_eq!(count(&mut ui, "Denied"), 0);
    assert_eq!(count(&mut ui, "Task: Negado"), 1);
    // And the error itself is there, to tell it from others.
    assert_eq!(load.error_as::<Denied>().unwrap().code, 403);
    assert_eq!(action.error_as::<Denied>().unwrap().code, 403);
    assert!(load.error_as::<String>().is_none(), "of another type");
}

#[test]
fn an_error_is_told_apart_where_it_is_shown() {
    let kept = Rc::new(Cell::new(0));
    let seen = kept.clone();
    PORTUGUESE.with(|p| p.set(false));
    let mut ui = TestApp::builder().size(400, 300).mount(move || {
        let load = load(move || async move { Err::<String, _>(Denied { code: 403 }) });
        let action = task(move |()| async move { Err::<(), _>(Denied { code: 401 }) });
        action.on_error(move |_| {
            seen.set(action.error_as::<Denied>().map_or(0, |error| error.code));
        });
        action.run(());
        load.error_view(move |text, _| {
            let code = load.error_as::<Denied>().map_or(0, |error| error.code);
            label(format!("{text} ({code})"))
        })
        .view(|value| label(value))
    });
    assert_eq!(count(&mut ui, "Denied (403)"), 1);
    assert_eq!(kept.get(), 401);
}

#[test]
fn a_panic_has_no_error_to_give() {
    let kept = Rc::new(Cell::new(None));
    let out = kept.clone();
    let _ui = TestApp::builder().size(400, 300).mount(move || {
        let load = load(|| async { panic!("broken") as Result<String, String> });
        out.set(Some(load));
        load.view(|value: String| label(value))
    });
    let load = kept.get().unwrap();
    assert_eq!(load.error().as_deref(), Some(""));
    assert!(load.error_as::<String>().is_none());
}
