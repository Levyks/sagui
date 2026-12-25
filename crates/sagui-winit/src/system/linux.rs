//! Notifications, and showing a file in the file manager, over the session bus.

use super::Window;
use crate::dbus::{
    self, ERROR, Message, RETURN, SIGNAL, connect, daemon, greet, put_array, put_string, put_u32,
    read_message,
};
use sagui_core::platform::UiDispatcher;
use sagui_core::system::{Notification, PermissionState, SystemError};
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

fn to(member: &str) -> [&str; 4] {
    [SERVICE, PATH, SERVICE, member]
}

enum Input {
    Notify(Notification),
    Cancel(u32),
    Heard(Message),
}

/// The thread that talks to the notification server, once one was needed.
static WORKER: OnceLock<Sender<Input>> = OnceLock::new();

fn worker(dispatcher: &UiDispatcher) -> Result<&'static Sender<Input>, SystemError> {
    if let Some(sender) = WORKER.get() {
        return Ok(sender);
    }
    let mut bus = connect().ok_or(SystemError::Unsupported)?;
    let (sender, inputs) = channel();
    let heard = sender.clone();
    let title = crate::identity::title();
    let name = if title.is_empty() {
        crate::identity::app_id().unwrap_or_default()
    } else {
        title
    };
    let (name, dispatcher) = (name.to_owned(), dispatcher.clone());
    std::thread::Builder::new()
        .name("sagui-notify".into())
        .spawn(move || {
            // A bus that says nothing must not keep the greeting for ever.
            let _ = bus.set_read_timeout(Some(Duration::from_secs(30)));
            if greet(&mut bus).is_err() {
                eprintln!("sagui: the session bus refused us, no notifications");
                return;
            }
            let _ = bus.set_read_timeout(None);
            let Ok(mut from) = bus.try_clone() else {
                return;
            };
            std::thread::spawn(move || {
                while let Ok(message) = read_message(&mut from) {
                    if heard.send(Input::Heard(message)).is_err() {
                        break;
                    }
                }
            });
            Server {
                bus,
                inputs,
                later: VecDeque::new(),
                serial: 0,
                shown: HashMap::new(),
                markup: false,
                name,
                dispatcher,
            }
            .serve();
        })
        .map_err(|error| SystemError::Failed(error.to_string()))?;
    Ok(WORKER.get_or_init(|| sender))
}

struct Server {
    bus: UnixStream,
    inputs: Receiver<Input>,
    /// Asked for while a reply was waited for.
    later: VecDeque<Input>,
    serial: u32,
    /// The server's number for each of the application's.
    shown: HashMap<u32, u32>,
    /// The server reads the body as markup.
    markup: bool,
    name: String,
    dispatcher: UiDispatcher,
}

impl Server {
    fn send(&mut self, to: [&str; 4], signature: &str, body: &[u8]) -> Option<u32> {
        self.serial += 1;
        let message = dbus::message(self.serial, to, signature, body);
        self.bus.write_all(&message).ok()?;
        Some(self.serial)
    }

    /// Calls and waits for the answer, keeping what comes meanwhile.
    fn ask(&mut self, to: [&str; 4], signature: &str, body: &[u8]) -> Option<Message> {
        let serial = self.send(to, signature, body)?;
        loop {
            match self.inputs.recv_timeout(Duration::from_secs(25)).ok()? {
                Input::Heard(message)
                    if matches!(message.kind, RETURN | ERROR) && message.reply_to == serial =>
                {
                    return Some(message);
                }
                Input::Heard(message) => self.signal(&message),
                other => self.later.push_back(other),
            }
        }
    }

    fn serve(mut self) {
        self.send(daemon("Hello"), "", &[]);
        for member in ["ActionInvoked", "NotificationClosed"] {
            let rule =
                format!("type='signal',sender='{SERVICE}',interface='{SERVICE}',member='{member}'");
            let mut body = Vec::new();
            put_string(&mut body, &rule);
            self.send(daemon("AddMatch"), "s", &body);
        }
        if let Some(reply) = self.ask(to("GetCapabilities"), "", &[]) {
            self.markup = reply.kind == RETURN && capability(&reply, "body-markup");
        }
        loop {
            let input = match self.later.pop_front() {
                Some(input) => input,
                None => match self.inputs.recv() {
                    Ok(input) => input,
                    Err(_) => return,
                },
            };
            match input {
                Input::Heard(message) => self.signal(&message),
                Input::Notify(notification) => self.notify(&notification),
                Input::Cancel(id) => {
                    if let Some(server) = self.shown.remove(&id) {
                        let mut body = Vec::new();
                        put_u32(&mut body, server);
                        self.send(to("CloseNotification"), "u", &body);
                    }
                }
            }
        }
    }

    fn notify(&mut self, notification: &Notification) {
        let replaces = self.shown.get(&notification.id).copied().unwrap_or(0);
        let body = arguments(
            &self.name,
            replaces,
            notification,
            self.markup,
            crate::identity::app_id(),
        );
        match self.ask(to("Notify"), "susssasa{sv}i", &body) {
            Some(reply) if reply.kind == RETURN => {
                if let Some(server) = reply.body().u32() {
                    self.shown.insert(notification.id, server);
                }
            }
            _ => eprintln!("sagui: no notification server showed the notification"),
        }
    }

    fn signal(&mut self, message: &Message) {
        if message.kind != SIGNAL {
            return;
        }
        let mut body = message.body();
        let Some(server) = body.u32() else { return };
        let Some(id) = self
            .shown
            .iter()
            .find_map(|(id, shown)| (*shown == server).then_some(*id))
        else {
            return;
        };
        match message.member.as_str() {
            "ActionInvoked" if body.string() == Some("default") => {
                self.dispatcher.post(move || super::tapped(id));
            }
            "NotificationClosed" => {
                self.shown.remove(&id);
            }
            _ => {}
        }
    }
}

/// What `Notify` is called with.
fn arguments(
    name: &str,
    replaces: u32,
    notification: &Notification,
    markup: bool,
    app_id: Option<&str>,
) -> Vec<u8> {
    // A zero ends a string for the bus, which drops a caller that sends one.
    let clean = |text: &str| text.replace('\0', "");
    let mut text = clean(&notification.body);
    if markup {
        text = text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
    }
    let mut body = Vec::new();
    put_string(&mut body, &clean(name));
    put_u32(&mut body, replaces);
    put_string(&mut body, "");
    put_string(&mut body, &clean(&notification.title));
    put_string(&mut body, &text);
    // The action of a click on the notification itself, which is no button.
    put_array(&mut body, 4, |actions| {
        put_string(actions, "default");
        put_string(actions, "");
    });
    put_array(&mut body, 8, |hints| {
        if let Some(id) = app_id {
            put_string(hints, "desktop-entry");
            hints.extend([1, b's', 0]);
            put_string(hints, id);
        }
    });
    // As long as the server likes.
    put_u32(&mut body, u32::MAX);
    body
}

/// Whether the reply to `GetCapabilities` names `wanted`.
fn capability(reply: &Message, wanted: &str) -> bool {
    let mut body = reply.body();
    let Some(length) = body.u32() else {
        return false;
    };
    let end = body.at + length as usize;
    while body.at < end {
        match body.string() {
            Some(name) if name == wanted => return true,
            Some(_) => {}
            None => break,
        }
    }
    false
}

pub(super) fn state() -> PermissionState {
    static BUS: OnceLock<bool> = OnceLock::new();
    if *BUS.get_or_init(|| connect().is_some()) {
        PermissionState::Granted
    } else {
        PermissionState::Unsupported
    }
}

pub(super) fn notify(
    _: &Window,
    dispatcher: &UiDispatcher,
    notification: Notification,
) -> Result<(), SystemError> {
    worker(dispatcher)?
        .send(Input::Notify(notification))
        .map_err(|_| SystemError::Unsupported)
}

pub(super) fn cancel(id: u32) -> Result<(), SystemError> {
    // Nothing was shown if there is no worker yet.
    if let Some(sender) = WORKER.get() {
        let _ = sender.send(Input::Cancel(id));
    }
    Ok(())
}

fn file_uri(path: &Path) -> String {
    use std::fmt::Write as _;
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(byte.into());
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// Asks the file manager to show `path`, selected. `None` if none did.
pub(super) fn show_item(path: &Path) -> Option<()> {
    let mut bus = connect()?;
    bus.set_read_timeout(Some(Duration::from_secs(25))).ok()?;
    greet(&mut bus).ok()?;
    let mut body = Vec::new();
    put_array(&mut body, 4, |uris| put_string(uris, &file_uri(path)));
    put_string(&mut body, "");
    let manager = "org.freedesktop.FileManager1";
    let to = [
        manager,
        "/org/freedesktop/FileManager1",
        manager,
        "ShowItems",
    ];
    bus.write_all(&dbus::message(1, daemon("Hello"), "", &[]))
        .ok()?;
    bus.write_all(&dbus::message(2, to, "ass", &body)).ok()?;
    loop {
        let message = read_message(&mut bus).ok()?;
        match message.kind {
            RETURN if message.reply_to == 2 => return Some(()),
            ERROR if message.reply_to == 2 => return None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::Cursor;

    #[test]
    fn a_notification_is_written_as_the_specification_says() {
        let notification = Notification::new(1, "a <b>\0").body("x < y & z");
        let body = arguments("App", 7, &notification, true, Some("dev.example.app"));
        let mut read = Cursor {
            bytes: &body,
            at: 0,
            big: false,
        };
        assert_eq!(read.string(), Some("App"));
        assert_eq!(read.u32(), Some(7));
        assert_eq!(read.string(), Some(""));
        assert_eq!(read.string(), Some("a <b>"), "the summary is not markup");
        assert_eq!(read.string(), Some("x &lt; y &amp; z"));
        let actions = read.u32().unwrap() as usize;
        let end = read.at + actions;
        assert_eq!(read.string(), Some("default"));
        assert_eq!(read.string(), Some(""));
        assert_eq!(read.at, end);
        let hints = read.u32().unwrap() as usize;
        read.align(8);
        let end = read.at + hints;
        assert_eq!(read.string(), Some("desktop-entry"));
        assert_eq!(read.signature(), Some("s"));
        assert_eq!(read.string(), Some("dev.example.app"));
        assert_eq!(read.at, end);
        assert_eq!(read.u32(), Some(u32::MAX));
        assert_eq!(read.at, body.len());
        let plain = arguments("", 0, &notification, false, None);
        assert!(plain.windows(9).any(|w| w == b"x < y & z"));
    }

    #[test]
    fn a_path_becomes_an_address_with_nothing_left_to_read() {
        assert_eq!(
            file_uri(Path::new("/tmp/a b#c?%/é.txt")),
            "file:///tmp/a%20b%23c%3F%25/%C3%A9.txt"
        );
    }
}
