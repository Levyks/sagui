//! `App::single_instance`: a second start hands what it was started with to the
//! running copy and ends.
//!
//! With any doubt the application starts as usual: a second copy is a smaller
//! fault than an application that does not open.

use crate::extra::{self, Moment};
use crate::sys::window::Window;
use sagui_core::app::App;
use sagui_core::platform::{SecondStart, UiDispatcher};
use std::cell::RefCell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as system;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as system;

/// The most that is taken from another process, and the most strings in it.
const LARGEST: usize = 64 * 1024;
const STRINGS: usize = 1024;

/// The most second starts that wait for the application to take them.
const WAITING: usize = 16;

/// The event loop is ending: what arrives now is not taken, so that the one who
/// sent it starts instead.
static CLOSING: AtomicBool = AtomicBool::new(false);

type Handler = Box<dyn FnMut(SecondStart)>;

/// What the thread that listens and the application share.
struct Inbox {
    /// The name this process was claimed for.
    claimed: Option<String>,
    /// What came before the application listened.
    waiting: Vec<SecondStart>,
    dispatcher: Option<UiDispatcher>,
}

static INBOX: Mutex<Inbox> = Mutex::new(Inbox {
    claimed: None,
    waiting: Vec::new(),
    dispatcher: None,
});

fn inbox() -> std::sync::MutexGuard<'static, Inbox> {
    INBOX.lock().unwrap_or_else(PoisonError::into_inner)
}

#[doc(hidden)]
pub fn single_instance(app: App, on_second_start: impl FnMut(SecondStart) + 'static) -> App {
    let mut handler: Option<Handler> = Some(Box::new(on_second_start));
    extra::add(app, move |moment| {
        if let Moment::Start { app_id, dispatcher } = moment {
            let Some(app_id) = app_id else {
                panic!("App::single_instance needs App::app_id");
            };
            if !claim(app_id) {
                std::process::exit(0);
            }
            RUNNING.with_borrow_mut(|running| running.handler = handler.take());
            start(Some(app_id), dispatcher);
        }
        follow(moment);
    })
}

/// `sagui::is_first_instance`.
#[doc(hidden)]
pub fn is_first_instance(app_id: &str) -> bool {
    assert!(
        sagui_core::app::is_app_id(app_id),
        "is_first_instance: {app_id:?} is not like \"dev.example.notes\""
    );
    // For an application that only asks this: a second start still hands over, and
    // its window comes to the front.
    let _ = extra::EARLY.set(|identity| {
        extra::extend(identity, |moment| {
            if let Moment::Start { app_id, dispatcher } = moment {
                start(*app_id, dispatcher);
            }
            follow(moment);
        });
    });
    claim(app_id)
}

/// Takes the claim of the running copy and listens, unless there is one: then
/// hands it what this process was started with and answers `false`.
fn claim(app_id: &str) -> bool {
    if inbox().claimed.is_some() {
        return true;
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let message = encode(cwd.into(), std::env::args_os().skip(1));
    let first = system::claim(app_id, &message);
    if first {
        inbox().claimed = Some(app_id.to_owned());
    }
    first
}

/// The application runs: what waited goes to it, and what comes from now on.
fn start(app_id: Option<&str>, dispatcher: &UiDispatcher) {
    let mut inbox = inbox();
    if let Some(claimed) = &inbox.claimed
        && app_id != Some(claimed)
    {
        let app_id = app_id.unwrap_or("not set");
        panic!("is_first_instance was given {claimed:?}, but App::app_id is {app_id:?}");
    }
    for second in inbox.waiting.drain(..) {
        dispatcher.post(move || receive(second));
    }
    inbox.dispatcher = Some(dispatcher.clone());
}

/// From the thread that listens. `false` if it is not taken.
fn arrived(second: SecondStart) -> bool {
    if CLOSING.load(Ordering::Acquire) {
        return false;
    }
    let mut inbox = inbox();
    match &inbox.dispatcher {
        Some(dispatcher) => dispatcher.post(move || receive(second)),
        None if inbox.waiting.len() < WAITING => inbox.waiting.push(second),
        None => return false,
    }
    true
}

/// The window a second start brings to the front, and the end.
fn follow(moment: &Moment<'_>) {
    match moment {
        Moment::Made(window) => RUNNING.with_borrow_mut(|running| {
            // The first one is the main window.
            running.window.get_or_insert_with(|| Arc::downgrade(window));
        }),
        Moment::Exit => CLOSING.store(true, Ordering::Release),
        _ => {}
    }
}

#[derive(Default)]
struct Running {
    handler: Option<Handler>,
    window: Option<std::sync::Weak<Window>>,
}

thread_local! {
    static RUNNING: RefCell<Running> = RefCell::default();
}

/// On the UI thread: the window comes to the front and the application is told.
fn receive(second: SecondStart) {
    let (handler, window) = RUNNING.with_borrow_mut(|running| {
        let window = running.window.as_ref().and_then(std::sync::Weak::upgrade);
        (running.handler.take(), window)
    });
    if let Some(window) = window {
        window.set_minimized(false);
        window.set_visible(true);
        window.focus_window();
        // Where the system lets no application take the focus, it asks for it.
        #[cfg(all(unix, not(target_os = "macos")))]
        window.request_user_attention(Some(crate::sys::window::UserAttentionType::Informational));
    }
    // A path among the arguments, for `App::routes`.
    if let Some(routes) = sagui_core::host::routes() {
        routes.arguments(&second.args, false);
    }
    if let Some(mut handler) = handler {
        handler(second);
        RUNNING.with_borrow_mut(|running| running.handler = Some(handler));
    }
}

/// The folder, then the arguments: how many there are, and each with its length.
fn encode(cwd: OsString, args: impl Iterator<Item = OsString>) -> Vec<u8> {
    let strings: Vec<OsString> = std::iter::once(cwd).chain(args).collect();
    let mut message = u32::try_from(strings.len())
        .unwrap_or(u32::MAX)
        .to_le_bytes()
        .to_vec();
    for string in strings {
        let bytes = system::bytes(&string);
        message.extend(u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes());
        message.extend(bytes);
    }
    message
}

/// What another process sent, or nothing if it is not wholly in order.
fn decode(message: &[u8]) -> Option<SecondStart> {
    fn number(rest: &mut &[u8]) -> Option<usize> {
        let (number, after) = rest.split_first_chunk::<4>()?;
        *rest = after;
        usize::try_from(u32::from_le_bytes(*number)).ok()
    }
    if message.len() > LARGEST {
        return None;
    }
    let mut rest = message;
    let count = number(&mut rest)?;
    if count == 0 || count > STRINGS {
        return None;
    }
    let mut strings = Vec::new();
    for _ in 0..count {
        let length = number(&mut rest)?;
        let (bytes, after) = rest.split_at_checked(length)?;
        strings.push(system::string(bytes)?);
        rest = after;
    }
    if !rest.is_empty() {
        return None;
    }
    let cwd = PathBuf::from(strings.remove(0));
    Some(SecondStart::new(strings, cwd))
}

#[cfg(test)]
mod tests;
