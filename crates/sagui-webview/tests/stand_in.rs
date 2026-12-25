//! A web view against the stand-in engine.

use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui_webview::testing::{self, Pages};
use sagui_webview::{WebMessage, WebViewError, web_view, web_view_handle};
use std::cell::RefCell;
use std::rc::Rc;

fn app<V: View + 'static>(f: impl FnOnce() -> V + 'static) -> TestApp {
    let mut ui = TestApp::builder().size(400, 300).mount(f);
    ui.run_until_idle();
    ui
}

fn loaded(ui: &mut TestApp, pages: &Pages, index: usize) {
    pages.finish_loading(index);
    ui.run_until_idle();
}

#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    fn push(&self, line: impl Into<String>) {
        self.0.borrow_mut().push(line.into());
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

#[test]
fn a_view_shows_loading_until_its_page_is_up() {
    let pages = testing::install();
    let mut ui = app(|| web_view("https://example.com/").frame_height(200));
    assert_eq!(pages.count(), 1);
    let page = pages.page(0);
    assert_eq!(page.url, "https://example.com/");
    assert!(!page.visible);
    ui.by_text("Loading…").expect_visible();
    loaded(&mut ui, &pages, 0);
    let page = pages.page(0);
    assert!(page.visible);
    assert_eq!(page.bounds.height(), 196.0);
    assert_eq!(page.clip, page.bounds);
    ui.by_text("Loading…").expect_count(0);
}

#[test]
fn a_view_out_of_sight_is_not_made() {
    let pages = testing::install();
    let _ui = app(|| {
        scroll(vstack((
            spacer().frame_height(400),
            web_view("https://example.com/"),
        )))
    });
    assert_eq!(pages.count(), 0);
}

/// No engine takes the headless host, as none takes Android.
#[test]
fn where_no_page_can_be_shown_the_view_says_so_at_once() {
    let log = Log::default();
    let seen = log.clone();
    let mut ui = app(move || {
        web_view("")
            .html("<p>Hello</p>")
            .on_error(move |e| seen.push(e.to_string()))
            .frame_height(200)
    });
    ui.by_text("Web pages cannot be shown here")
        .expect_visible();
    ui.by_text("Loading…").expect_count(0);
    assert_eq!(log.take(), ["Web pages cannot be shown here"]);
}

#[test]
fn a_failed_view_says_so_and_retry_makes_another() {
    let pages = testing::install();
    let log = Log::default();
    let seen = log.clone();
    let mut ui = app(move || {
        web_view("https://example.com/")
            .on_error(move |e| seen.push(e.to_string()))
            .frame_height(200)
    });
    loaded(&mut ui, &pages, 0);
    pages.fail(
        0,
        WebViewError::Crashed("the renderer process ended".into()),
    );
    ui.run_until_idle();
    assert!(pages.page(0).dropped);
    assert_eq!(
        log.take(),
        ["The page stopped working: the renderer process ended"]
    );
    ui.by_text("This page could not be shown").expect_visible();
    ui.button("Retry").click();
    ui.run_until_idle();
    assert_eq!(pages.count(), 2);
    assert_eq!(pages.page(1).url, "https://example.com/");
    ui.by_text("Loading…").expect_visible();
}

#[test]
fn the_view_follows_its_url() {
    let pages = testing::install();
    let url = signal(String::from("https://example.com/a"));
    let mut ui = app(move || web_view(url));
    loaded(&mut ui, &pages, 0);
    url.set("https://example.com/b".into());
    ui.run_until_idle();
    assert_eq!(pages.page(0).url, "https://example.com/b");
    assert_eq!(pages.count(), 1);
}

#[test]
fn a_new_url_brings_a_failed_view_back() {
    let pages = testing::install();
    let url = signal(String::from("https://example.com/a"));
    let mut ui = app(move || web_view(url));
    pages.fail(0, WebViewError::Load("refused".into()));
    ui.run_until_idle();
    url.set("https://example.com/b".into());
    ui.run_until_idle();
    assert_eq!(pages.count(), 2);
    assert_eq!(pages.page(1).url, "https://example.com/b");
}

#[test]
fn markup_is_shown_and_followed() {
    let pages = testing::install();
    let body = signal(String::from("<p>one</p>"));
    let mut ui = app(move || web_view("").html(body));
    loaded(&mut ui, &pages, 0);
    assert_eq!(pages.page(0).html, "<p>one</p>");
    body.set("<p>two</p>".into());
    ui.run_until_idle();
    assert_eq!(pages.page(0).html, "<p>two</p>");
}

#[test]
fn the_handle_reaches_the_view_also_before_it_exists() {
    let pages = testing::install();
    let handle = web_view_handle();
    handle.run_script("early()");
    let mut ui = app(move || web_view("https://example.com/").handle(handle));
    loaded(&mut ui, &pages, 0);
    handle.run_script("late()");
    handle.back();
    handle.forward();
    handle.reload();
    ui.run_until_idle();
    let page = pages.page(0);
    assert_eq!(page.scripts, ["early()", "late()"]);
    assert_eq!((page.backs, page.forwards, page.reloads), (1, 1, 1));
}

#[test]
fn reload_starts_a_failed_view_over() {
    let pages = testing::install();
    let handle = web_view_handle();
    let mut ui = app(move || web_view("https://example.com/").handle(handle));
    pages.fail(0, WebViewError::Load("refused".into()));
    ui.run_until_idle();
    handle.reload();
    ui.run_until_idle();
    assert_eq!(pages.count(), 2);
    assert_eq!(pages.page(1).reloads, 0);
}

#[test]
fn messages_carry_the_senders_url() {
    let pages = testing::install();
    let log = Log::default();
    let seen = log.clone();
    let mut ui = app(move || {
        web_view("https://example.com/a").on_message(move |m: &WebMessage| {
            seen.push(format!("{} {}", m.url, m.text));
        })
    });
    loaded(&mut ui, &pages, 0);
    assert!(pages.send_message(0, "hello"));
    assert!(pages.follow_link(0, "https://elsewhere.test/"));
    assert!(pages.send_message(0, "again"));
    assert_eq!(
        log.take(),
        [
            "https://example.com/a hello",
            "https://elsewhere.test/ again"
        ]
    );
}

#[test]
fn without_a_handler_no_message_is_delivered() {
    let pages = testing::install();
    let _ui = app(|| web_view("https://example.com/"));
    assert!(!pages.send_message(0, "hello"));
}

#[test]
fn on_navigate_is_asked_about_the_pages_moves_only() {
    let pages = testing::install();
    let log = Log::default();
    let seen = log.clone();
    let url = signal(String::from("https://example.com/"));
    let mut ui = app(move || {
        web_view(url).on_navigate(move |to| {
            seen.push(to);
            to.starts_with("https://example.com/")
        })
    });
    loaded(&mut ui, &pages, 0);
    url.set("https://app.test/".into());
    ui.run_until_idle();
    assert_eq!(log.take(), Vec::<String>::new());
    assert!(pages.follow_link(0, "https://example.com/next"));
    assert!(!pages.follow_link(0, "https://evil.test/"));
    assert_eq!(pages.page(0).url, "https://example.com/next");
}

#[test]
fn a_page_cannot_go_to_a_file() {
    let pages = testing::install();
    let _ui = app(|| web_view("https://example.com/").on_navigate(|_| true));
    assert!(!pages.follow_link(0, "file:///C:/secrets.txt"));
    assert!(!pages.follow_link(0, "FILE:///etc/passwd"));
}

#[test]
fn only_web_and_mail_links_leave_for_the_system() {
    let pages = testing::install();
    let _ui = app(|| web_view("https://example.com/"));
    for url in [
        "https://a.test/",
        "http://b.test/",
        "mailto:c@d.test",
        "file:///C:/x.exe",
        "ms-settings:about",
        "javascript:alert(1)",
        "C:\\x.exe",
    ] {
        pages.open_window(0, url);
    }
    assert_eq!(
        pages.page(0).opened_outside,
        ["https://a.test/", "http://b.test/", "mailto:c@d.test"]
    );
}

#[test]
fn a_dialog_hides_the_page_and_a_removed_view_is_dropped() {
    let pages = testing::install();
    let (open, present) = (signal(false), signal(true));
    let mut ui = app(move || {
        vstack((
            when(present, || web_view("https://example.com/")),
            dialog(open, || text("over")),
        ))
    });
    loaded(&mut ui, &pages, 0);
    open.set(true);
    ui.run_until_idle();
    assert!(!pages.page(0).visible);
    open.set(false);
    ui.run_until_idle();
    assert!(pages.page(0).visible);
    present.set(false);
    ui.run_until_idle();
    assert!(pages.page(0).dropped);
}

/// Without the stand-in, a headless tree has no window for an engine to be in.
#[test]
fn where_there_is_no_engine_a_web_address_is_offered_to_the_browser() {
    let mut ui = app(|| web_view("https://example.com/").frame_height(200));
    ui.run_until_idle();
    ui.by_text("Open in browser").expect_visible();
    ui.by_text("Retry").expect_count(0);
}

#[test]
fn where_there_is_no_engine_markup_is_not_offered_to_the_browser() {
    let mut ui = app(|| web_view("").html("<p>here</p>").frame_height(200));
    ui.run_until_idle();
    ui.by_text("Open in browser").expect_count(0);
    ui.by_text("Retry").expect_visible();
}
