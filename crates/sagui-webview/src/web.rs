//! The web build: an `iframe` laid over the canvas.

use super::WebViewError;
use super::clip::clip_path;
use super::page::{Backend, Command, Handlers, Loaded, Start};
use sagui_core::tree::{NativeEvents, NativeFocus, NativePlacement, NativeView};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::{Closure, JsValue};
use web_sys::{
    Document, HtmlCanvasElement, HtmlElement, HtmlIFrameElement, MessageEvent, MessagePort, Window,
};
use winit::platform::web::WindowExtWebSys;

/// Without `allow-same-origin` a page cannot reach the app's own origin, and
/// there is never `allow-top-navigation`: it cannot take the app away.
const SANDBOX: &str = "allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox";

/// An event listener for as long as the value lives.
struct Listener {
    target: web_sys::EventTarget,
    name: &'static str,
    closure: Closure<dyn FnMut(web_sys::Event)>,
}

impl Listener {
    fn new(
        target: &web_sys::EventTarget,
        name: &'static str,
        f: impl FnMut(web_sys::Event) + 'static,
    ) -> Result<Self, JsValue> {
        let closure = Closure::<dyn FnMut(web_sys::Event)>::new(f);
        target.add_event_listener_with_callback(name, closure.as_ref().unchecked_ref())?;
        Ok(Self {
            target: target.clone(),
            name,
            closure,
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self
            .target
            .remove_event_listener_with_callback(self.name, self.closure.as_ref().unchecked_ref());
    }
}

type Receive = Closure<dyn FnMut(MessageEvent)>;

/// The line to the app's own markup while that document is up.
#[derive(Default)]
struct Line {
    port: Option<(MessagePort, Receive)>,
    /// Scripts waiting for it.
    scripts: Vec<String>,
}

struct Frame {
    window: Window,
    canvas: HtmlCanvasElement,
    /// Holds the iframe and is what gets clipped.
    wrapper: HtmlElement,
    frame: HtmlIFrameElement,
    /// Focusable elements around the iframe: Tab past either end of the page
    /// lands on one, also when the page is of another origin.
    sentinels: [HtmlElement; 2],
    source: Loaded,
    /// Proof that a message comes from the markup this view wrote.
    token: String,
    line: Rc<RefCell<Line>>,
    listeners: Vec<Listener>,
}

fn element(document: &Document, tag: &str, style: &str) -> Result<HtmlElement, JsValue> {
    let element = document.create_element(tag)?.dyn_into::<HtmlElement>()?;
    element.set_attribute("style", style)?;
    Ok(element)
}

/// Lets Tab reach the sentinels only while the page has the keyboard, so that
/// they are never met from outside.
fn arm(sentinels: &[HtmlElement; 2], armed: bool) {
    for sentinel in sentinels {
        sentinel.set_tab_index(if armed { 0 } else { -1 });
    }
}

fn has_focus(document: Option<Document>, frame: &HtmlIFrameElement) -> bool {
    let frame: &web_sys::Element = frame.as_ref();
    document
        .and_then(|d| d.active_element())
        .is_some_and(|active| &active == frame)
}

pub(crate) fn start(start: Start<'_>) -> Result<Box<dyn Backend>, WebViewError> {
    let host = start
        .host
        .downcast_ref::<Arc<winit::window::Window>>()
        .ok_or(WebViewError::Unsupported)?;
    let canvas = host.canvas().ok_or(WebViewError::Unsupported)?;
    Frame::new(canvas, start.source, start.events, start.handlers)
        .map(|frame| Box::new(frame) as Box<dyn Backend>)
        .map_err(|e| WebViewError::Engine(format!("{e:?}")))
}

impl Frame {
    fn new(
        canvas: HtmlCanvasElement,
        source: Loaded,
        events: NativeEvents,
        handlers: Rc<Handlers>,
    ) -> Result<Self, JsValue> {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let document = window.document().ok_or(JsValue::NULL)?;
        let parent = canvas.parent_node().ok_or(JsValue::NULL)?;
        let wrapper = element(
            &document,
            "div",
            "position:absolute;visibility:hidden;margin:0;padding:0;border:0",
        )?;
        let frame = document
            .create_element("iframe")?
            .dyn_into::<HtmlIFrameElement>()?;
        frame.set_attribute(
            "style",
            "display:block;width:100%;height:100%;border:0;margin:0",
        )?;
        frame.set_attribute("referrerpolicy", "strict-origin-when-cross-origin")?;
        let sentinel = || {
            let e = element(
                &document,
                "div",
                "position:absolute;width:0;height:0;overflow:hidden;outline:0",
            )?;
            e.set_tab_index(-1);
            Ok::<_, JsValue>(e)
        };
        let sentinels = [sentinel()?, sentinel()?];
        wrapper.append_child(&sentinels[0])?;
        wrapper.append_child(&frame)?;
        wrapper.append_child(&sentinels[1])?;

        let token = format!("sagui{}", js_sys::Math::random());
        let line = Rc::new(RefCell::new(Line::default()));
        let mut listeners = Vec::new();

        // The first load shows the view. The browser does not say when a page
        // fails or refuses to be framed.
        let ready = events.clone();
        let first = Cell::new(true);
        listeners.push(Listener::new(&frame, "load", move |_| {
            if first.replace(false) {
                ready.ready();
            }
        })?);

        let (from, secret, keep, app) =
            (frame.clone(), token.clone(), line.clone(), handlers.clone());
        listeners.push(Listener::new(&window, "message", move |event| {
            let event: MessageEvent = event.unchecked_into();
            let sender = from.content_window().map(JsValue::from);
            if event.source().map(JsValue::from) != sender {
                return;
            }
            let Some(text) = event.data().as_string() else {
                return;
            };
            if text == secret {
                let port = event.ports().get(0).unchecked_into::<MessagePort>();
                connect(&keep, port, app.clone());
                return;
            }
            let origin = event.origin();
            let url = if origin == "null" {
                origin
            } else {
                format!("{origin}/")
            };
            app.deliver(text, url);
        })?);

        // A click in the page: the browser moves the focus without telling us,
        // but the window of the app loses it.
        let (inside, around, focused) = (frame.clone(), sentinels.clone(), events.clone());
        let host = window.clone();
        let check = Closure::<dyn FnMut()>::new(move || {
            if has_focus(host.document(), &inside) {
                arm(&around, true);
                focused.focused();
            }
        });
        let later = window.clone();
        listeners.push(Listener::new(&window, "blur", move |_| {
            let _ = later.set_timeout_with_callback(check.as_ref().unchecked_ref());
        })?);

        for (index, sentinel) in sentinels.iter().enumerate() {
            let (leave, canvas, around) = (events.clone(), canvas.clone(), sentinels.clone());
            listeners.push(Listener::new(sentinel, "focus", move |_| {
                arm(&around, false);
                let _ = canvas.focus();
                leave.leave(index == 0);
            })?);
        }

        // The canvas may move without changing size, which no frame would notice.
        let moved = events.clone();
        listeners.push(Listener::new(&window, "resize", move |_| moved.changed())?);

        let mut built = Self {
            window,
            canvas,
            wrapper,
            frame,
            sentinels,
            source,
            token,
            line,
            listeners,
        };
        built.load()?;
        parent.insert_before(&built.wrapper, built.canvas.next_sibling().as_ref())?;
        Ok(built)
    }

    /// Writes the current source into the iframe.
    fn load(&mut self) -> Result<(), JsValue> {
        // The document that had the line is going.
        self.line.borrow_mut().port = None;
        let frame = &self.frame;
        if self.source.html {
            frame.set_attribute("sandbox", SANDBOX)?;
            frame.remove_attribute("src")?;
            let bridge = format!(
                "<script>(()=>{{const c=new MessageChannel();\
                 c.port1.onmessage=e=>(0,eval)(e.data);\
                 parent.postMessage('{}','*',[c.port2]);\
                 Object.defineProperty(window,'ipc',{{value:Object.freeze({{\
                 postMessage:s=>c.port1.postMessage(String(s))}})}})}})()</script>",
                self.token
            );
            frame.set_srcdoc(&after_doctype(&self.source.text, &bridge));
        } else {
            // A page keeps its own origin, so that it works as it does elsewhere,
            // unless that origin is the app's: then it could undo the sandbox.
            // Only a web address can be another's: `javascript:`, say, runs as
            // whoever wrote the iframe.
            let own = self.window.location().origin()?;
            let other = web_sys::Url::new_with_base(&self.source.text, &own).is_ok_and(|url| {
                matches!(url.protocol().as_str(), "http:" | "https:") && url.origin() != own
            });
            let sandbox = if other {
                format!("{SANDBOX} allow-same-origin")
            } else {
                SANDBOX.to_owned()
            };
            frame.set_attribute("sandbox", &sandbox)?;
            frame.remove_attribute("srcdoc")?;
            frame.set_src(&self.source.text);
        }
        Ok(())
    }
}

/// `html` with `script` as the first thing that runs, without pushing a doctype
/// out of first place, which would change how the page is laid out.
fn after_doctype(html: &str, script: &str) -> String {
    let trimmed = html.trim_start();
    let start = html.len() - trimmed.len();
    let at = trimmed
        .get(..9)
        .filter(|head| head.eq_ignore_ascii_case("<!doctype"))
        .and_then(|_| trimmed.find('>'))
        .map_or(0, |end| start + end + 1);
    format!("{}{script}{}", &html[..at], &html[at..])
}

/// Takes the port the markup sent: messages arrive on it, scripts leave by it.
fn connect(line: &Rc<RefCell<Line>>, port: MessagePort, handlers: Rc<Handlers>) {
    let receive = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        if let Some(text) = event.data().as_string() {
            handlers.deliver(text, "about:blank".to_owned());
        }
    });
    port.set_onmessage(Some(receive.as_ref().unchecked_ref()));
    let mut line = line.borrow_mut();
    for script in std::mem::take(&mut line.scripts) {
        let _ = port.post_message(&script.into());
    }
    line.port = Some((port, receive));
}

impl NativeView for Frame {
    fn place(&mut self, p: &NativePlacement) {
        let style = self.wrapper.style();
        let set = |name: &str, value: &str| {
            let _ = style.set_property(name, value);
        };
        let px = |v: f64| format!("{v}px");
        let left = f64::from(self.canvas.offset_left() + self.canvas.client_left());
        let top = f64::from(self.canvas.offset_top() + self.canvas.client_top());
        set("left", &px(left + p.bounds.x0));
        set("top", &px(top + p.bounds.y0));
        set("width", &px(p.bounds.width()));
        set("height", &px(p.bounds.height()));
        set(
            "clip-path",
            &format!("path(evenodd, '{}')", clip_path(p.bounds, p.clip, &p.holes)),
        );
        set("visibility", if p.visible { "visible" } else { "hidden" });
        let _ = self
            .frame
            .style()
            .set_property("pointer-events", if p.input { "auto" } else { "none" });
        if !p.visible || !p.input {
            self.release_focus();
        }
    }

    fn take_focus(&mut self, _: NativeFocus) {
        // Only the page knows what its first and last controls are: the next Tab
        // starts at its beginning either way.
        arm(&self.sentinels, true);
        let _ = self.frame.focus();
    }

    fn release_focus(&mut self) {
        arm(&self.sentinels, false);
        if has_focus(self.window.document(), &self.frame) {
            let _ = self.canvas.focus();
        }
    }
}

impl Backend for Frame {
    fn apply(&mut self, command: Command) {
        match command {
            Command::Load(source) => {
                self.source = source;
                let _ = self.load();
            }
            Command::Reload => {
                let _ = self.load();
            }
            // The history of an iframe is the history of the whole page.
            Command::Back | Command::Forward => {}
            Command::Run(script) => {
                if self.source.html {
                    let mut line = self.line.borrow_mut();
                    match &line.port {
                        Some((port, _)) => {
                            let _ = port.post_message(&script.into());
                        }
                        None => line.scripts.push(script),
                    }
                }
            }
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.release_focus();
        self.listeners.clear();
        self.wrapper.remove();
    }
}
