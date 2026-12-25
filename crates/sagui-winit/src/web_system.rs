//! The system services in a browser. Most of them only work from a click or a
//! key press, which is where applications call them.

use sagui_core::platform::UiDispatcher;
use sagui_core::system::{
    self, FilePicker, Notification, Permission, PermissionState, PickedFile, Reply, Share,
    SystemError, SystemHost,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};

pub(crate) fn install(dispatcher: UiDispatcher) {
    system::install(Rc::new(Browser { dispatcher }));
}

/// A closure that must stay while the browser may call it.
type Listener = Closure<dyn FnMut(JsValue)>;

/// The hidden file field of the last picker, until the next one.
struct Picking {
    input: web_sys::HtmlInputElement,
    reply: Reply<Vec<PickedFile>>,
    listeners: Vec<Listener>,
}

thread_local! {
    static PICKING: RefCell<Option<Picking>> = const { RefCell::new(None) };
    static SHOWN: RefCell<HashMap<u32, (web_sys::Notification, Listener)>> = RefCell::default();
    static IGNORE: Listener = Closure::new(|_| {});
}

struct Browser {
    dispatcher: UiDispatcher,
}

type Pick = fn(&UiDispatcher, FilePicker, Reply<Vec<PickedFile>>) -> Result<(), SystemError>;
type Save = fn(
    &UiDispatcher,
    String,
    String,
    Vec<u8>,
    Reply<Result<(), SystemError>>,
) -> Result<(), SystemError>;

// Each service is reached only through what `link_*` sets, so that an
// application downloads the code of the services it calls and no other.
struct Files {
    pick: Pick,
    save: Save,
}

struct Notices {
    state: fn() -> PermissionState,
    ask: fn(&UiDispatcher, Reply<PermissionState>) -> Result<(), SystemError>,
    notify: fn(&UiDispatcher, Notification) -> Result<(), SystemError>,
    cancel: fn(u32) -> Result<(), SystemError>,
}

type Sharer = fn(Share) -> Result<(), SystemError>;

thread_local! {
    static FILES: Cell<Option<&'static Files>> = const { Cell::new(None) };
    static SHARE: Cell<Option<Sharer>> = const { Cell::new(None) };
    static NOTICES: Cell<Option<&'static Notices>> = const { Cell::new(None) };
}

pub(crate) fn link_share() {
    SHARE.set(Some(share));
}

pub(crate) fn link_notifications() {
    NOTICES.set(Some(&Notices {
        state: notification_state,
        ask: ask_to_notify,
        notify,
        cancel: cancel_notification,
    }));
}

pub(crate) fn link_files() {
    FILES.set(Some(&Files {
        pick: pick_files,
        save: save_file,
    }));
}

fn files() -> Result<&'static Files, SystemError> {
    FILES.get().ok_or(SystemError::Unsupported)
}

fn failed(error: JsValue) -> SystemError {
    let message = Reflect::get(&error, &"message".into())
        .ok()
        .and_then(|message| message.as_string());
    SystemError::Failed(message.unwrap_or_else(|| "the browser refused".into()))
}

fn window() -> Result<web_sys::Window, SystemError> {
    web_sys::window().ok_or(SystemError::Unsupported)
}

fn has(object: &JsValue, name: &str) -> bool {
    Reflect::has(object, &name.into()).unwrap_or(false)
}

fn function(object: &JsValue, name: &str) -> Option<Function> {
    Reflect::get(object, &name.into()).ok()?.dyn_into().ok()
}

fn set(object: &Object, name: &str, value: &JsValue) {
    // Setting a property of a plain object does not fail.
    let _ = Reflect::set(object, &name.into(), value);
}

fn bytes_array(bytes: &[u8]) -> Array {
    Array::of1(&Uint8Array::from(bytes))
}

fn share_data(share: &Share) -> Result<Object, SystemError> {
    let data = Object::new();
    for (name, value) in [
        ("title", &share.title),
        ("text", &share.text),
        ("url", &share.url),
    ] {
        if let Some(value) = value {
            set(&data, name, &value.into());
        }
    }
    if !share.files.is_empty() {
        let files = Array::new();
        for file in &share.files {
            let options = web_sys::FilePropertyBag::new();
            options.set_type(&file.mime);
            let made = web_sys::File::new_with_u8_array_sequence_and_options(
                &bytes_array(&file.bytes),
                &file.name,
                &options,
            );
            files.push(made.map_err(failed)?.as_ref());
        }
        set(&data, "files", &files);
    }
    Ok(data)
}

fn notifications() -> Result<PermissionState, SystemError> {
    if !has(window()?.as_ref(), "Notification") {
        return Err(SystemError::Unsupported);
    }
    Ok(match web_sys::Notification::permission() {
        web_sys::NotificationPermission::Granted => PermissionState::Granted,
        web_sys::NotificationPermission::Denied => PermissionState::Denied,
        _ => PermissionState::Prompt,
    })
}

/// Reads the chosen files into memory; a browser hands out nothing else that
/// Rust could read later.
fn read_chosen(dispatcher: UiDispatcher) {
    PICKING.with_borrow_mut(|picking| {
        let Some(picking) = picking else { return };
        let reply = picking.reply;
        let chosen: Vec<web_sys::File> = picking
            .input
            .files()
            .map(|files| (0..files.length()).filter_map(|i| files.get(i)).collect())
            .unwrap_or_default();
        picking.input.remove();
        let reads = Array::new();
        for file in &chosen {
            reads.push(&file.array_buffer());
        }
        let done = dispatcher.clone();
        let read = Closure::once(move |buffers: JsValue| {
            let files: Vec<PickedFile> = chosen
                .iter()
                .zip(Array::from(&buffers).iter())
                .map(|(file, buffer)| {
                    let bytes = Uint8Array::new(&buffer).to_vec();
                    PickedFile::from_bytes(file.name(), file.type_(), bytes)
                })
                .collect();
            done.post(move || reply.send(files));
        });
        let unread = Closure::once(move |_: JsValue| {
            web_sys::console::warn_1(&"sagui: a picked file could not be read".into());
            dispatcher.post(move || reply.send(Vec::new()));
        });
        let _ = Promise::all(&reads).then2(&read, &unread);
        picking.listeners.extend([read, unread]);
    });
}

fn pick_files(
    dispatcher: &UiDispatcher,
    picker: FilePicker,
    done: Reply<Vec<PickedFile>>,
) -> Result<(), SystemError> {
    let document = window()?.document().ok_or(SystemError::Unsupported)?;
    let body = document.body().ok_or(SystemError::Unsupported)?;
    let input: web_sys::HtmlInputElement = document
        .create_element("input")
        .map_err(failed)?
        .unchecked_into();
    input.set_type("file");
    input.set_accept(&picker.kinds.join(","));
    input.set_multiple(picker.multiple);
    input.set_hidden(true);
    body.append_child(&input).map_err(failed)?;

    let reader = dispatcher.clone();
    let change = Listener::new(move |_| read_chosen(reader.clone()));
    let cancelled = dispatcher.clone();
    let element = input.clone();
    let cancel = Listener::new(move |_| {
        element.remove();
        cancelled.post(move || done.send(Vec::new()));
    });
    for (event, listener) in [("change", &change), ("cancel", &cancel)] {
        input
            .add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())
            .map_err(failed)?;
    }
    input.click();
    let old = PICKING.replace(Some(Picking {
        input,
        reply: done,
        listeners: vec![change, cancel],
    }));
    // An older browser does not say that a picker was cancelled: end it here.
    // A picker that was answered ignores this.
    if let Some(old) = old {
        old.input.remove();
        let reply = old.reply;
        dispatcher.post(move || reply.send(Vec::new()));
        drop(old.listeners);
    }
    Ok(())
}

fn save_file(
    dispatcher: &UiDispatcher,
    name: String,
    mime: String,
    bytes: Vec<u8>,
    done: Reply<Result<(), SystemError>>,
) -> Result<(), SystemError> {
    let window = window()?;
    let document = window.document().ok_or(SystemError::Unsupported)?;
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(&mime);
    let blob =
        web_sys::Blob::new_with_u8_array_sequence_and_options(&bytes_array(&bytes), &options)
            .map_err(failed)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(failed)?;
    let link: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(failed)?
        .unchecked_into();
    link.set_href(&url);
    link.set_download(&name);
    link.click();
    // Later: the download reads the address after the click returns.
    let revoke = Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    let _ = window
        .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 60_000);
    // A page is not told where the download went, or whether it did.
    dispatcher.post(move || done.send(Ok(())));
    Ok(())
}

fn share(share: Share) -> Result<(), SystemError> {
    let navigator = window()?.navigator();
    let send = function(&navigator, "share").ok_or(SystemError::Unsupported)?;
    let data = share_data(&share)?;
    if !share.files.is_empty() {
        let can = function(&navigator, "canShare")
            .and_then(|can| can.call1(&navigator, &data).ok())
            .is_some_and(|can| can.is_truthy());
        if !can {
            return Err(SystemError::Unsupported);
        }
    }
    let sent = send.call1(&navigator, &data).map_err(failed)?;
    // Closing the sheet rejects the promise, which is no error to report.
    IGNORE.with(|ignore| {
        let _ = sent.unchecked_into::<Promise>().catch(ignore);
    });
    Ok(())
}

fn notification_state() -> PermissionState {
    notifications().unwrap_or(PermissionState::Unsupported)
}

fn ask_to_notify(
    dispatcher: &UiDispatcher,
    done: Reply<PermissionState>,
) -> Result<(), SystemError> {
    notifications()?;
    let asked = web_sys::Notification::request_permission().map_err(failed)?;
    let dispatcher = dispatcher.clone();
    let answered = Closure::once(move |_: JsValue| {
        let state = notifications().unwrap_or(PermissionState::Unsupported);
        dispatcher.post(move || done.send(state));
    });
    let _ = asked.then(&answered);
    answered.forget();
    Ok(())
}

fn notify(dispatcher: &UiDispatcher, notification: Notification) -> Result<(), SystemError> {
    if notifications()? != PermissionState::Granted {
        return Err(SystemError::Denied);
    }
    let id = notification.id;
    let options = web_sys::NotificationOptions::new();
    options.set_body(&notification.body);
    options.set_tag(&format!("sagui-{id}"));
    // Chrome on Android only shows them from a service worker, and throws here.
    let shown =
        web_sys::Notification::new_with_options(&notification.title, &options).map_err(failed)?;
    let dispatcher = dispatcher.clone();
    let target = shown.clone();
    let click = Listener::new(move |_| {
        if let Some(window) = web_sys::window() {
            let _ = window.focus();
        }
        target.close();
        dispatcher.post(move || system::notification_tapped(id));
    });
    shown.set_onclick(Some(click.as_ref().unchecked_ref()));
    let old = SHOWN.with_borrow_mut(|all| all.insert(id, (shown, click)));
    if let Some((old, _)) = old {
        old.set_onclick(None);
    }
    Ok(())
}

fn cancel_notification(id: u32) -> Result<(), SystemError> {
    if let Some((shown, _)) = SHOWN.with_borrow_mut(|all| all.remove(&id)) {
        shown.set_onclick(None);
        shown.close();
    }
    Ok(())
}

impl SystemHost for Browser {
    fn post(&self, task: Box<dyn FnOnce() + Send>) {
        self.dispatcher.post(task);
    }

    fn open_url(&self, url: &str) -> Result<(), SystemError> {
        let window = window()?;
        let web = url.split(':').next().is_some_and(|scheme| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        });
        if web {
            // With `noopener` the browser answers nothing, even when it opens.
            window
                .open_with_url_and_target_and_features(url, "_blank", "noopener,noreferrer")
                .map(drop)
                .map_err(failed)
        } else {
            // A new tab for a mail or phone address would stay empty.
            window.location().assign(url).map_err(failed)
        }
    }

    fn share(&self, share: Share) -> Result<(), SystemError> {
        (SHARE.get().ok_or(SystemError::Unsupported)?)(share)
    }

    fn pick_files(
        &self,
        picker: FilePicker,
        done: Reply<Vec<PickedFile>>,
    ) -> Result<(), SystemError> {
        (files()?.pick)(&self.dispatcher, picker, done)
    }

    fn save_file(
        &self,
        name: String,
        mime: String,
        bytes: Vec<u8>,
        done: Reply<Result<(), SystemError>>,
    ) -> Result<(), SystemError> {
        (files()?.save)(&self.dispatcher, name, mime, bytes, done)
    }

    fn permission(&self, permission: Permission) -> PermissionState {
        match (permission, NOTICES.get()) {
            (Permission::Notifications, Some(notices)) => (notices.state)(),
            _ => PermissionState::Unsupported,
        }
    }

    fn request_permission(
        &self,
        permission: Permission,
        done: Reply<PermissionState>,
    ) -> Result<(), SystemError> {
        match (permission, NOTICES.get()) {
            (Permission::Notifications, Some(notices)) => (notices.ask)(&self.dispatcher, done),
            _ => Err(SystemError::Unsupported),
        }
    }

    fn notify(&self, notification: Notification) -> Result<(), SystemError> {
        let notices = NOTICES.get().ok_or(SystemError::Unsupported)?;
        (notices.notify)(&self.dispatcher, notification)
    }

    fn cancel_notification(&self, id: u32) -> Result<(), SystemError> {
        (NOTICES.get().ok_or(SystemError::Unsupported)?.cancel)(id)
    }

    fn reports_taps(&self) -> bool {
        notifications().is_ok()
    }
}
