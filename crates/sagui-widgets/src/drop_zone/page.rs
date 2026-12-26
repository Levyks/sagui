//! Files dragged over the canvas in a browser, which winit does not report.
//!
//! Before the drop a browser tells only how many files there are and of which kind.
//! Rust could not read them later, so they are in memory when the application hears
//! of them.

use js_sys::{Array, Function, Promise, Reflect, Uint8Array};
use sagui_core::geometry::Point;
use sagui_core::host::page::{self, FileNews};
use sagui_core::platform::UiDispatcher;
use sagui_core::system::{PickedFile, mime_of};
use std::cell::{Cell, RefCell};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
// Events are read as the `MouseEvent`s they also are, and the list of what hovers
// through `Reflect`: every type of `web_sys` in use weighs on all browser builds.
use web_sys::{DataTransfer, File, HtmlCanvasElement, MouseEvent};

type Listener = Closure<dyn FnMut(MouseEvent)>;

thread_local! {
    /// Kept for as long as the page.
    static LISTENERS: RefCell<Vec<Listener>> = const { RefCell::new(Vec::new()) };
    /// Where the files last were: a browser repeats itself while they rest.
    static LAST: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}

/// Whether a file of this MIME type may have one of the extensions. Yes, where the
/// type or the extension says nothing; the name decides at the drop.
pub(super) fn would_take(extensions: &[String], mime: &str) -> bool {
    let unknown = |mime: &str| mime.is_empty() || mime.starts_with("application/");
    extensions.is_empty()
        || unknown(mime)
        || extensions.iter().any(|extension| {
            let known = mime_of(extension);
            known == mime || unknown(known)
        })
}

/// Starts to listen on the canvas, once.
pub(super) fn listen() {
    if LISTENERS.with_borrow(|all| !all.is_empty()) {
        return;
    }
    let canvas = page::canvas().and_then(|canvas| canvas.downcast::<HtmlCanvasElement>().ok());
    let (Some(canvas), Some(dispatcher)) = (canvas, sagui_core::host::ui_dispatcher()) else {
        return;
    };
    let add = |name: &str, act: fn(&UiDispatcher, &MouseEvent, &DataTransfer)| {
        let dispatcher = dispatcher.clone();
        let listener = Listener::new(move |event: MouseEvent| {
            // Not what is dragged inside the page, such as a link or a text.
            if let Ok(data) = get(&event, "dataTransfer").dyn_into::<DataTransfer>()
                && data.types().includes(&"Files".into(), 0)
            {
                act(&dispatcher, &event, &data);
            }
        });
        let _ = canvas.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
        LISTENERS.with_borrow_mut(|all| all.push(listener));
    };
    add("dragenter", over);
    add("dragover", over);
    add("dragleave", |dispatcher, _, _| leave(dispatcher));
    add("drop", |dispatcher, event, data| {
        event.prevent_default();
        leave(dispatcher);
        read(dispatcher.clone(), place(event), data);
    });
}

fn get(object: &JsValue, name: &str) -> JsValue {
    Reflect::get(object, &name.into()).unwrap_or_default()
}

fn place(event: &MouseEvent) -> Point {
    Point::new(event.offset_x().into(), event.offset_y().into())
}

fn tell(dispatcher: &UiDispatcher, news: FileNews) {
    page::tell(news);
    // For the turn of the loop in which the tree hears of it.
    dispatcher.post(|| {});
}

fn over(dispatcher: &UiDispatcher, event: &MouseEvent, data: &DataTransfer) {
    // Also where nothing takes them: the browser would leave the page and open the file.
    event.prevent_default();
    data.set_drop_effect(if page::wanted() { "copy" } else { "none" });
    let at = (event.offset_x(), event.offset_y());
    if LAST.replace(Some(at)) == Some(at) {
        return;
    }
    let files = Array::from(&get(data, "items"))
        .iter()
        .filter(|item| get(item, "kind") == "file")
        .map(|item| {
            let mime = get(&item, "type").as_string().unwrap_or_default();
            PickedFile::from_bytes("", mime, [])
        })
        .collect();
    tell(dispatcher, FileNews::Over(place(event), files));
}

fn leave(dispatcher: &UiDispatcher) {
    LAST.set(None);
    tell(dispatcher, FileNews::Left);
}

fn read(dispatcher: UiDispatcher, pos: Point, data: &DataTransfer) {
    let Some(list) = data.files() else {
        return;
    };
    let files: Vec<File> = (0..list.length()).filter_map(|i| list.get(i)).collect();
    let reads: Array = files.iter().map(|file| file.array_buffer()).collect();
    // One callback, which frees itself when it runs.
    let done = Closure::once_into_js(move |results: JsValue| {
        let mut read = Vec::new();
        for (file, result) in files.iter().zip(Array::from(&results).iter()) {
            // A failed read has a `reason` and no `value`. A folder is one.
            match Reflect::get(&result, &"value".into()) {
                Ok(buffer) if !buffer.is_undefined() => read.push(PickedFile::from_bytes(
                    file.name(),
                    file.type_(),
                    Uint8Array::new(&buffer).to_vec(),
                )),
                _ => web_sys::console::warn_1(
                    &format!("sagui: {} could not be read", file.name()).into(),
                ),
            }
        }
        if !read.is_empty() {
            tell(&dispatcher, FileNews::Dropped(pos, read.into()));
        }
    });
    let settled = Promise::all_settled(&reads);
    if let Ok(then) = Reflect::get(&settled, &"then".into())
        && let Some(then) = then.dyn_ref::<Function>()
    {
        let _ = then.call1(&settled, &done);
    }
}
