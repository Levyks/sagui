//! A page cannot listen, so it connects to the bridge of `sagui-inspect web`. That puts the
//! port and a key behind the `#` of the address, where no server sees them. The key is
//! never sent, and works once: page and bridge make the next one from it.

use sagui_inspect::job::Job;
use sagui_inspect::proof::{next_key, prove};
use sagui_inspect::protocol::{
    Answer, BridgeProof, PAGE_KEY, PageHello, PageProof, Reply, Request, VERSION, WELCOME,
};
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
    /// Its name, and the key itself.
    key: RefCell<(String, String)>,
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
    let mut parts = place.split('.');
    let (port, name, key) = (parts.next()?, parts.next()?, parts.next()?);
    let (send, jobs) = channel();
    open(Rc::new(Link {
        port: port.parse().ok()?,
        key: RefCell::new((name.to_owned(), key.to_owned())),
        app: app.to_owned(),
        jobs: send,
        wake: Box::new(wake),
        failed: Cell::new(0),
    }));
    Some(jobs)
}

/// Port, name and key. They are taken out of the address, so that it can be shared, and kept
/// for this tab.
fn place() -> Option<String> {
    let window = web_sys::window()?;
    let kept = kept();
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

/// What this tab remembers.
fn kept() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok()?
}

/// A word that nobody can guess. `None` if the browser has none, which must end it: a word
/// that can be guessed proves nothing.
fn random() -> Option<String> {
    let mut bytes = [0u8; 24];
    let crypto = web_sys::window()?.crypto().ok()?;
    crypto.get_random_values_with_u8_array(&mut bytes).ok()?;
    let word: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    (bytes != [0; 24]).then_some(word)
}

/// How far a connection has come.
enum Step {
    Hello,
    /// We have shown that we know the key. With the word of the bridge.
    Proved(String),
    Known,
}

fn open(link: Rc<Link>) {
    let Some(mine) = random() else {
        web_sys::console::warn_1(&"sagui-inspect: this browser gives no random numbers".into());
        return;
    };
    // Never another computer, whatever the address says.
    let Ok(socket) = WebSocket::new(&format!("ws://127.0.0.1:{}/", link.port)) else {
        return;
    };
    let hello = serde_json::to_string(&PageHello {
        version: VERSION,
        key: link.key.borrow().0.clone(),
        nonce: mine.clone(),
    })
    .unwrap_or_default();
    let opened = Closure::<dyn FnMut()>::new({
        let socket = socket.clone();
        move || {
            let _ = socket.send_with_str(&hello);
        }
    });
    let asked = Closure::<dyn FnMut(MessageEvent)>::new({
        let (link, socket) = (link.clone(), socket.clone());
        let mut step = Step::Hello;
        move |event: MessageEvent| {
            let Some(text) = event.data().as_string() else {
                return;
            };
            match std::mem::replace(&mut step, Step::Known) {
                Step::Hello => {
                    let Ok(bridge) = serde_json::from_str::<BridgeProof>(&text) else {
                        // The bridge says in words why it will not talk to us.
                        web_sys::console::warn_1(&format!("sagui-inspect: {text}").into());
                        let _ = socket.close();
                        return;
                    };
                    let key = link.key.borrow().1.clone();
                    // Something else listens there. It is told nothing.
                    if bridge.proof != prove(&key, &["bridge", &mine, &bridge.nonce]) {
                        let _ = socket.close();
                        return;
                    }
                    let proof = PageProof {
                        proof: prove(&key, &["page", &mine, &bridge.nonce]),
                        app: link.app.clone(),
                    };
                    let _ =
                        socket.send_with_str(&serde_json::to_string(&proof).unwrap_or_default());
                    step = Step::Proved(bridge.nonce);
                }
                Step::Proved(theirs) if text == WELCOME => {
                    link.failed.set(0);
                    let next = next_key(&link.key.borrow().1, &mine, &theirs);
                    if let Some(kept) = kept() {
                        let place = format!("{}.{}.{}", link.port, next.0, next.1);
                        let _ = kept.set_item(PAGE_KEY, &place);
                    }
                    link.key.replace(next);
                }
                Step::Proved(_) => {
                    let _ = socket.close();
                }
                Step::Known => {
                    let Ok(request) = serde_json::from_str::<Request>(&text) else {
                        return;
                    };
                    let id = request.id;
                    let _ = link.jobs.send(Job {
                        request,
                        answer: Box::new(move |reply| answer(id, reply)),
                    });
                    (link.wake)();
                }
            }
        }
    });
    let closed = Closure::<dyn FnMut()>::new(move || {
        SOCKET.take();
        let failed = link.failed.get() + 1;
        link.failed.set(failed);
        if failed > TRIES {
            if let Some(kept) = kept() {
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
