//! A page cannot listen, so it connects to the bridge of `sagui-inspect web`. That puts the
//! port and a token behind the `#` of the address, where no server sees them.

use sagui_inspect::job::Job;
use sagui_inspect::protocol::{Answer, PAGE_KEY, Page, Reply, Request, VERSION};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{MessageEvent, WebSocket};

/// So many times without an answer, and the bridge is not there any more.
const TRIES: u32 = 8;

struct Link {
    port: u16,
    token: String,
    app: String,
    jobs: Sender<Job>,
    wake: Box<dyn Fn()>,
    /// Failed connections since the last request.
    failed: Cell<u32>,
}

thread_local! {
    /// The connection, for answers. A job cannot carry it to another thread.
    static SOCKET: RefCell<Option<WebSocket>> = const { RefCell::new(None) };
}

/// Connects if the address says where, or did before the page was loaded again.
pub(crate) fn connect(app: &str, wake: impl Fn() + 'static) -> Option<Receiver<Job>> {
    let place = place()?;
    let (port, token) = place.split_once('.')?;
    let (send, jobs) = channel();
    open(Rc::new(Link {
        port: port.parse().ok()?,
        token: token.to_owned(),
        app: app.to_owned(),
        jobs: send,
        wake: Box::new(wake),
        failed: Cell::new(0),
    }));
    Some(jobs)
}

/// Port and token. They are taken out of the address, so that it can be shared, and kept
/// for this tab.
fn place() -> Option<String> {
    let window = web_sys::window()?;
    let kept = window.session_storage().ok().flatten();
    let hash = window.location().hash().unwrap_or_default();
    let parts = hash.trim_start_matches('#').split('&');
    let (ours, others): (Vec<&str>, Vec<&str>) = parts.partition(|p| p.starts_with(PAGE_KEY));
    let Some(place) = ours.first().map(|p| &p[PAGE_KEY.len()..]) else {
        return kept?.get_item(PAGE_KEY).ok()?;
    };
    if let Some(kept) = kept {
        let _ = kept.set_item(PAGE_KEY, place);
    }
    let location = window.location();
    let mut address =
        location.pathname().unwrap_or_default() + &location.search().unwrap_or_default();
    let others = others.join("&");
    if !others.is_empty() {
        address += &format!("#{others}");
    }
    if let Ok(history) = window.history() {
        let state = history.state().unwrap_or(JsValue::NULL);
        let _ = history.replace_state_with_url(&state, "", Some(&address));
    }
    Some(place.to_owned())
}

fn open(link: Rc<Link>) {
    // Never another computer, whatever the address says.
    let Ok(socket) = WebSocket::new(&format!("ws://127.0.0.1:{}/", link.port)) else {
        return;
    };
    let hello = serde_json::to_string(&Page {
        token: link.token.clone(),
        version: VERSION,
        app: link.app.clone(),
    })
    .unwrap_or_default();
    let opened = Closure::<dyn FnMut()>::new({
        let socket = socket.clone();
        move || {
            let _ = socket.send_with_str(&hello);
        }
    });
    let asked = Closure::<dyn FnMut(MessageEvent)>::new({
        let link = link.clone();
        move |event: MessageEvent| {
            let Some(text) = event.data().as_string() else {
                return;
            };
            link.failed.set(0);
            let Ok(request) = serde_json::from_str::<Request>(&text) else {
                // The bridge says in words why it will not talk to us.
                web_sys::console::warn_1(&format!("sagui-inspect: {text}").into());
                return;
            };
            let id = request.id;
            let _ = link.jobs.send(Job {
                request,
                answer: Box::new(move |reply| answer(id, reply)),
            });
            (link.wake)();
        }
    });
    let closed = Closure::<dyn FnMut()>::new(move || {
        SOCKET.take();
        let failed = link.failed.get() + 1;
        link.failed.set(failed);
        if failed > TRIES {
            if let Some(Ok(Some(kept))) = web_sys::window().map(|w| w.session_storage()) {
                let _ = kept.remove_item(PAGE_KEY);
            }
            return;
        }
        // The bridge may have been started anew.
        let link = link.clone();
        let again = Closure::once_into_js(move || open(link));
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                again.unchecked_ref(),
                1000 * failed.min(5) as i32,
            );
        }
    });
    socket.set_onopen(Some(opened.as_ref().unchecked_ref()));
    socket.set_onmessage(Some(asked.as_ref().unchecked_ref()));
    socket.set_onclose(Some(closed.as_ref().unchecked_ref()));
    // As long as the page, a few at most.
    opened.forget();
    asked.forget();
    closed.forget();
    SOCKET.set(Some(socket));
}

fn answer(id: u64, reply: Reply) {
    let text = serde_json::to_string(&Answer { id, reply }).unwrap_or_default();
    SOCKET.with_borrow(|socket| {
        if let Some(socket) = socket {
            let _ = socket.send_with_str(&text);
        }
    });
}
