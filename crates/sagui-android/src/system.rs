//! The system services on Android, through `Services.java`.
//!
//! Calls go straight to Java, often while the host is borrowed, so no method of
//! `Services` calls back into Rust before it returns. Results arrive later as
//! native calls, which only post the callback to the dispatcher; it runs with the
//! other tasks in `state`, where it may call the system again.
// Clippy does not see the `const` that is there when the target is Android.
#![allow(clippy::missing_const_for_thread_local)]

use crate::bridge::{call_on, enter, warn};
use crate::codes;
use jni::objects::{JByteArray, JClass, JLongArray, JObjectArray, JString, JValueOwned};
use jni::refs::{Global, Reference};
use jni::sys::{jint, jlong};
use jni::{Env, EnvUnowned, jni_sig, jni_str};
use sagui_core::platform::UiDispatcher;
use sagui_core::system::{
    self, FilePicker, Notification, Permission, PermissionState, PickedFile, Reply, Share,
    SystemError, SystemHost,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

/// `dev.sagui.android.Services`, kept for the same reason as `Sagui`.
static SERVICES: OnceLock<Global<JClass<'static>>> = OnceLock::new();

/// A request that Java has not answered yet.
enum Waiting {
    Pick(Reply<Vec<PickedFile>>),
    Save(Reply<Result<(), SystemError>>),
    Permission(Reply<PermissionState>),
}

thread_local! {
    static WAITING: RefCell<HashMap<u64, Waiting>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static DISPATCHER: RefCell<Option<UiDispatcher>> = const { RefCell::new(None) };
}

/// Looks up the class. Call it from a native method: only there does Android find
/// the classes of the application.
pub(crate) fn find(env: &mut Env<'_>) -> jni::errors::Result<()> {
    if SERVICES.get().is_none() {
        let class = env.find_class(jni_str!("dev/sagui/android/Services"))?;
        let _ = SERVICES.set(env.new_global_ref(&class)?);
    }
    Ok(())
}

pub(crate) fn install(dispatcher: UiDispatcher) {
    DISPATCHER.set(Some(dispatcher));
    system::install(Rc::new(Android));
}

fn java<R>(
    call: impl FnOnce(&mut Env<'_>, &JClass<'static>) -> jni::errors::Result<R>,
) -> Option<R> {
    call_on(SERVICES.get(), call)
}

fn next() -> u64 {
    let id = NEXT.get();
    NEXT.set(id + 1);
    id
}

fn string(env: &mut Env<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Option<String>> {
    let value = value.l()?;
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(env.cast_local::<JString>(value)?.to_string()))
}

fn optional<'local>(
    env: &mut Env<'local>,
    text: Option<&str>,
) -> jni::errors::Result<JString<'local>> {
    text.map_or_else(|| Ok(JString::null()), |text| env.new_string(text))
}

fn strings<'local>(
    env: &mut Env<'local>,
    all: &[String],
) -> jni::errors::Result<JObjectArray<'local, JString<'local>>> {
    let array = JObjectArray::<JString>::new(env, all.len(), JString::null())?;
    for (at, text) in all.iter().enumerate() {
        let text = env.new_string(text)?;
        array.set_element(env, at, &text)?;
    }
    Ok(array)
}

/// Runs a call that answers null or what went wrong.
fn ask(
    call: impl FnOnce(&mut Env<'_>, &JClass<'static>) -> jni::errors::Result<Option<String>>,
) -> Result<(), SystemError> {
    match java(call) {
        Some(said) => codes::outcome(said),
        None => Err(SystemError::Failed("the call into Android failed".into())),
    }
}

/// Asks, and remembers who waits if Java took the request.
fn wait(
    waiting: Waiting,
    call: impl FnOnce(&mut Env<'_>, &JClass<'static>, jlong) -> jni::errors::Result<Option<String>>,
) -> Result<(), SystemError> {
    let ticket = next();
    // Java answers on a later turn of the looper, so this is in time.
    ask(|env, class| call(env, class, ticket as jlong))?;
    WAITING.with_borrow_mut(|all| all.insert(ticket, waiting));
    Ok(())
}

fn read(uri: &str) -> Result<Vec<u8>, SystemError> {
    java(|env, class| {
        let uri = env.new_string(uri)?;
        let sig = jni_sig!("(Ljava/lang/String;)[B");
        let bytes = env
            .call_static_method(class, jni_str!("read"), sig, &[(&uri).into()])?
            .l()?;
        let bytes = env.cast_local::<JByteArray>(bytes)?;
        env.convert_byte_array(&bytes)
    })
    .ok_or_else(|| SystemError::Failed("the file could not be read".into()))
}

struct Android;

impl SystemHost for Android {
    fn post(&self, task: Box<dyn FnOnce() + Send>) {
        post(task);
    }

    fn open_url(&self, url: &str) -> Result<(), SystemError> {
        ask(|env, class| {
            let url = env.new_string(url)?;
            let sig = jni_sig!("(Ljava/lang/String;)Ljava/lang/String;");
            let said = env.call_static_method(class, jni_str!("openUrl"), sig, &[(&url).into()])?;
            string(env, said)
        })
    }

    fn share(&self, share: Share) -> Result<(), SystemError> {
        let mut uris = Vec::new();
        let mut mimes = Vec::new();
        // A folder of its own for each file, so that equal names do not collide.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64);
        for file in share.files {
            let folder = (now << 10 | (next() & 0x3ff)) as jlong;
            let uri = java(|env, class| {
                let name = env.new_string(&file.name)?;
                let bytes = env.byte_array_from_slice(&file.bytes)?;
                let args = [folder.into(), (&name).into(), (&bytes).into()];
                let sig = jni_sig!("(JLjava/lang/String;[B)Ljava/lang/String;");
                let uri = env.call_static_method(class, jni_str!("shareFile"), sig, &args)?;
                string(env, uri)
            })
            .flatten();
            let Some(uri) = uri else {
                let why = format!("{} could not be written to the cache", file.name);
                return Err(SystemError::Failed(why));
            };
            uris.push(uri);
            mimes.push(file.mime);
        }
        let text = codes::words(share.text, share.url);
        ask(|env, class| {
            let title = optional(env, share.title.as_deref())?;
            let text = optional(env, text.as_deref())?;
            let uris = strings(env, &uris)?;
            let mimes = strings(env, &mimes)?;
            let args = [
                (&title).into(),
                (&text).into(),
                (&uris).into(),
                (&mimes).into(),
            ];
            let sig = jni_sig!(
                "(Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/String;"
            );
            let said = env.call_static_method(class, jni_str!("share"), sig, &args)?;
            string(env, said)
        })
    }

    fn pick_files(
        &self,
        picker: FilePicker,
        done: Reply<Vec<PickedFile>>,
    ) -> Result<(), SystemError> {
        wait(Waiting::Pick(done), |env, class, ticket| {
            let kinds = strings(env, &picker.kinds)?;
            let args = [ticket.into(), (&kinds).into(), picker.multiple.into()];
            let sig = jni_sig!("(J[Ljava/lang/String;Z)Ljava/lang/String;");
            let said = env.call_static_method(class, jni_str!("pick"), sig, &args)?;
            string(env, said)
        })
    }

    fn save_file(
        &self,
        name: String,
        mime: String,
        bytes: Vec<u8>,
        done: Reply<Result<(), SystemError>>,
    ) -> Result<(), SystemError> {
        wait(Waiting::Save(done), |env, class, ticket| {
            let name = env.new_string(name)?;
            let mime = env.new_string(mime)?;
            let bytes = env.byte_array_from_slice(&bytes)?;
            let args = [
                ticket.into(),
                (&name).into(),
                (&mime).into(),
                (&bytes).into(),
            ];
            let sig = jni_sig!("(JLjava/lang/String;Ljava/lang/String;[B)Ljava/lang/String;");
            let said = env.call_static_method(class, jni_str!("save"), sig, &args)?;
            string(env, said)
        })
    }

    fn permission(&self, permission: Permission) -> PermissionState {
        let code = codes::permission(permission);
        java(|env, class| {
            let args = [code.into()];
            env.call_static_method(class, jni_str!("permission"), jni_sig!("(I)I"), &args)?
                .i()
        })
        .map_or(PermissionState::Unsupported, codes::state)
    }

    fn request_permission(
        &self,
        permission: Permission,
        done: Reply<PermissionState>,
    ) -> Result<(), SystemError> {
        let code = codes::permission(permission);
        wait(Waiting::Permission(done), |env, class, ticket| {
            let args = [ticket.into(), code.into()];
            let sig = jni_sig!("(JI)Ljava/lang/String;");
            let said = env.call_static_method(class, jni_str!("requestPermission"), sig, &args)?;
            string(env, said)
        })
    }

    fn notify(&self, notification: Notification) -> Result<(), SystemError> {
        ask(|env, class| {
            let title = env.new_string(&notification.title)?;
            let body = env.new_string(&notification.body)?;
            let id = notification.id as jint;
            let args = [id.into(), (&title).into(), (&body).into()];
            let sig = jni_sig!("(ILjava/lang/String;Ljava/lang/String;)Ljava/lang/String;");
            let said = env.call_static_method(class, jni_str!("notify"), sig, &args)?;
            string(env, said)
        })
    }

    fn cancel_notification(&self, id: u32) -> Result<(), SystemError> {
        ask(|env, class| {
            let args = [(id as jint).into()];
            let sig = jni_sig!("(I)Ljava/lang/String;");
            let said = env.call_static_method(class, jni_str!("cancelNotification"), sig, &args)?;
            string(env, said)
        })
    }

    fn reports_taps(&self) -> bool {
        true
    }
}

fn post(task: impl FnOnce() + Send + 'static) {
    DISPATCHER.with_borrow(|dispatcher| match dispatcher {
        Some(dispatcher) => dispatcher.post(task),
        None => warn("a result came before the application started"),
    });
}

fn take(ticket: jlong) -> Option<Waiting> {
    WAITING.with_borrow_mut(|all| all.remove(&(ticket as u64)))
}

fn text<'a>(
    env: &mut Env<'a>,
    array: &JObjectArray<'a, JString<'a>>,
    at: usize,
) -> jni::errors::Result<String> {
    Ok(array.get_element(env, at)?.to_string())
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Services_picked<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    ticket: jlong,
    uris: JObjectArray<'a, JString<'a>>,
    names: JObjectArray<'a, JString<'a>>,
    mimes: JObjectArray<'a, JString<'a>>,
    sizes: JLongArray<'a>,
) {
    enter(env, |env| {
        let count = uris.len(env)?;
        let mut lengths = vec![0; count];
        sizes.get_region(env, 0, &mut lengths)?;
        let mut files = Vec::with_capacity(count);
        for (at, length) in lengths.into_iter().enumerate() {
            let uri = text(env, &uris, at)?;
            let name = text(env, &names, at)?;
            let mime = text(env, &mimes, at)?;
            let size = u64::try_from(length).ok();
            files.push(PickedFile::from_reader(name, mime, size, move || {
                read(&uri)
            }));
        }
        if let Some(Waiting::Pick(reply)) = take(ticket) {
            post(move || reply.send(files));
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Services_saved<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    ticket: jlong,
    error: JString<'a>,
) {
    enter(env, |_| {
        let said = (!error.is_null()).then(|| error.to_string());
        if let Some(Waiting::Save(reply)) = take(ticket) {
            post(move || reply.send(codes::outcome(said)));
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Services_permitted<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    ticket: jlong,
    state: jint,
) {
    enter(env, |_| {
        if let Some(Waiting::Permission(reply)) = take(ticket) {
            post(move || reply.send(codes::state(state)));
        }
        Ok(())
    })
}

/// A link the system opened the application with, for `App::routes`.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Services_opened<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    url: JString<'a>,
) {
    enter(env, |_| {
        let url = url.to_string();
        post(move || {
            if let Some(routes) = sagui_core::host::routes() {
                routes.open_url(&url);
            }
        });
        Ok(())
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Services_tapped<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jint,
) {
    enter(env, |_: &mut Env<'a>| {
        post(move || system::notification_tapped(id as u32));
        Ok(())
    })
}
