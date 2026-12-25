//! `App::single_instance`: a second start hands what it was started with to the
//! running copy and ends.
//!
//! With any doubt the application starts as usual: a second copy is a smaller
//! fault than an application that does not open.

use sagui_core::app::App;
use sagui_core::platform::{SecondStart, UiDispatcher};
use std::cell::RefCell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use winit::window::Window;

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

/// The event loop is ending: what arrives now is not taken, so that the one who
/// sent it starts instead.
static CLOSING: AtomicBool = AtomicBool::new(false);

pub(crate) fn closing() {
    CLOSING.store(true, Ordering::Release);
}

type Handler = Box<dyn FnMut(SecondStart)>;

/// What `App::single_instance` leaves in the configuration, so that only an
/// application that calls it links any of this.
pub(crate) struct Instance {
    handler: Handler,
    claim: fn(&str) -> Option<system::Claim>,
    serve: fn(system::Claim, UiDispatcher),
}

#[doc(hidden)]
pub fn single_instance(app: App, on_second_start: impl FnMut(SecondStart) + 'static) -> App {
    let instance = Instance {
        handler: Box::new(on_second_start),
        claim,
        serve: system::serve,
    };
    app.configure_host(|config| config.single_instance = Some(Box::new(instance)))
}

/// The claim of the running copy. A second start does not come back from here.
fn claim(app_id: &str) -> Option<system::Claim> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let message = encode(cwd.into(), std::env::args_os().skip(1));
    match system::claim(app_id, &message) {
        system::Start::First(claim) => Some(claim),
        system::Start::HandedOver => std::process::exit(0),
        system::Start::Alone => None,
    }
}

/// A claim that is not yet listening.
pub(crate) struct Claimed {
    claim: system::Claim,
    handler: Handler,
    serve: fn(system::Claim, UiDispatcher),
}

impl Instance {
    /// Before the event loop, the window and any renderer.
    pub(crate) fn claim(self, app_id: &str) -> Option<Claimed> {
        Some(Claimed {
            claim: (self.claim)(app_id)?,
            handler: self.handler,
            serve: self.serve,
        })
    }
}

impl Claimed {
    /// Takes second starts from now on. Returns what is to be told the window.
    pub(crate) fn serve(self, dispatcher: UiDispatcher) -> fn(&Arc<Window>) {
        RUNNING.with_borrow_mut(|running| running.handler = Some(self.handler));
        (self.serve)(self.claim, dispatcher);
        |window| {
            let window = Arc::downgrade(window);
            RUNNING.with_borrow_mut(|running| running.window = Some(window));
        }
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
        window.request_user_attention(Some(winit::window::UserAttentionType::Informational));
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
