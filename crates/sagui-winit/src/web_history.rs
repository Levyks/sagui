//! The browser's address and history, kept in step with the router of
//! `App::routes`. Only `link_routes` refers to this.
//!
//! Each entry of the history holds, as its state, its place among them and the key
//! and path of the pages up to it, so that a reload or a jump of several entries can
//! be followed.
//!
//! `history.go` takes effect later, so one is under way at a time and what comes
//! meanwhile waits for it.

use sagui_core::host::{RouteService, RouteStep};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Event, History, PopStateEvent, Url, Window};

/// What tells a state of ours from another.
const MARK: &str = "sagui-route";

struct Web {
    window: Window,
    history: History,
    service: Rc<dyn RouteService>,
    /// The folder of the application, from `<base href>`, without the `/` at its end.
    base: String,
    /// The place of the browser among the entries of the application.
    at: Cell<i32>,
    /// The place of each page.
    places: RefCell<HashMap<u64, i32>>,
    queue: RefCell<VecDeque<RouteStep>>,
    /// The key of the page that `history.go` is on its way to.
    waiting: Cell<Option<u64>>,
}

impl Web {
    fn step(&self, step: RouteStep) {
        // At once: a new tab is only allowed while the click is being handled.
        if let RouteStep::Open(path) = &step {
            let url = format!("{}{path}", self.base);
            let _ = self.window.open_with_url_and_target(&url, "_blank");
            return;
        }
        self.queue.borrow_mut().push_back(step);
        self.drain();
    }

    fn drain(&self) {
        while self.waiting.get().is_none() {
            let Some(step) = self.queue.borrow_mut().pop_front() else {
                return;
            };
            match step {
                RouteStep::Push(trail) => self.write(&trail, true),
                RouteStep::Replace(trail) => self.write(&trail, false),
                RouteStep::Go { key } => {
                    let place = self.places.borrow().get(&key).copied();
                    let by = place.map_or(0, |place| place - self.at.get());
                    if by != 0 && self.history.go_with_delta(by).is_ok() {
                        self.waiting.set(Some(key));
                    }
                }
                _ => {}
            }
        }
    }

    fn write(&self, trail: &[(u64, String)], push: bool) {
        let Some((_, path)) = trail.last() else {
            return;
        };
        let place = self.at.get() + i32::from(push);
        let mut state = format!("{MARK}\n{place}");
        for (key, path) in trail {
            state.push_str(&format!("\n{key} {}", path.replace('\n', "%0A")));
        }
        let state = JsValue::from_str(&state);
        let url = format!("{}{path}", self.base);
        let _ = if push {
            self.history.push_state_with_url(&state, "", Some(&url))
        } else {
            self.history.replace_state_with_url(&state, "", Some(&url))
        };
        self.stand(place, trail);
    }

    /// The browser is at `place`, on the last page of `trail`.
    fn stand(&self, place: i32, trail: &[(u64, String)]) {
        self.at.set(place);
        let mut places = self.places.borrow_mut();
        for (&(key, _), place) in trail.iter().rev().zip((0..=place).rev()) {
            places.insert(key, place);
        }
    }

    /// The path of the address, with the query, inside the application's folder.
    fn path(&self) -> String {
        let location = self.window.location();
        let path = location.pathname().unwrap_or_default();
        let query = location.search().unwrap_or_default();
        let path = path.strip_prefix(&self.base).unwrap_or(&path);
        format!("/{}{query}", path.trim_start_matches('/'))
    }

    /// Whether `path` is what the address says, however each is encoded.
    fn shows(&self, path: &str) -> bool {
        let written = format!("{}{path}", self.base);
        let origin = self.window.location().origin().unwrap_or_default();
        Url::new_with_base(&written, &origin).is_ok_and(|url| {
            let location = self.window.location();
            url.pathname() == location.pathname().unwrap_or_default()
                && url.search() == location.search().unwrap_or_default()
        })
    }

    fn popped(&self, state: &JsValue) {
        let Some((place, trail)) = parse(state) else {
            return;
        };
        let Some(&(key, _)) = trail.last() else {
            return;
        };
        self.stand(place, &trail);
        let expected = self.waiting.take();
        if expected == Some(key) {
            self.drain();
            return;
        }
        // The user went somewhere else first: that counts.
        if expected.is_some() {
            self.queue.borrow_mut().clear();
        }
        self.service.moved(trail);
    }
}

/// The place and the pages of a state of ours.
fn parse(state: &JsValue) -> Option<(i32, Vec<(u64, String)>)> {
    let state = state.as_string()?;
    let mut lines = state.split('\n');
    if lines.next() != Some(MARK) {
        return None;
    }
    let place = lines.next()?.parse().ok()?;
    let trail = lines
        .map(|line| {
            let (key, path) = line.split_once(' ')?;
            Some((key.parse().ok()?, path.to_owned()))
        })
        .collect::<Option<_>>()?;
    Some((place, trail))
}

/// The path of `<base href>`, or nothing without one.
fn base(window: &Window) -> String {
    let base = window.document().and_then(|document| {
        let element = document.query_selector("base[href]").ok().flatten()?;
        let url = Url::new(&element.base_uri().ok().flatten()?).ok()?;
        let path = url.pathname();
        Some(path[..path.rfind('/').unwrap_or(0)].to_owned())
    });
    base.unwrap_or_default()
}

fn listen(window: &Window, kind: &str, handler: impl Fn(Event) + 'static) {
    let closure = Closure::<dyn Fn(Event)>::new(handler);
    let callback = closure.as_ref().unchecked_ref();
    let _ = window.add_event_listener_with_callback_and_bool(kind, callback, true);
    // For as long as the page is.
    closure.forget();
}

/// Makes the browser follow the router, which `App::routes` installed.
#[doc(hidden)]
pub fn link_routes() {
    let (Some(window), Some(service)) = (web_sys::window(), sagui_core::host::routes()) else {
        return;
    };
    let Ok(history) = window.history() else {
        return;
    };
    let web = Rc::new(Web {
        base: base(&window),
        history,
        service,
        window: window.clone(),
        at: Cell::new(0),
        places: RefCell::default(),
        queue: RefCell::default(),
        waiting: Cell::new(None),
    });
    let told = web.clone();
    web.service.listen(Box::new(move |step| told.step(step)));
    // After a reload the history still knows the pages.
    let state = web.history.state().unwrap_or(JsValue::NULL);
    let kept =
        parse(&state).filter(|(_, trail)| trail.last().is_some_and(|(_, path)| web.shows(path)));
    match kept {
        Some((place, trail)) => {
            web.stand(place, &trail);
            web.service.restore(trail);
        }
        None => web.service.start(&web.path()),
    }

    let popped = web.clone();
    listen(&window, "popstate", move |event| {
        if let Some(event) = event.dyn_ref::<PopStateEvent>() {
            popped.popped(&event.state());
        }
    });
}
