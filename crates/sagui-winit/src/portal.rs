//! The system's light or dark setting, which winit does not report on Linux and
//! the BSDs: `color-scheme` of the desktop portal. Without a portal everything
//! here is silent.
//!
//! The portal is asked over D-Bus by hand. The `zbus` an accessible window
//! already links would add some 300 KB for these three messages.

use crate::dbus::{
    self, Cursor, ERROR, Message, RETURN, SIGNAL, connect, daemon, greet, put_string, read_message,
};
use std::io::Write;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// How long the first window waits for the portal, so that a dark desktop does
/// not see it open light. A portal that is running answers in a few
/// milliseconds, and without a session bus there is nothing to wait for.
const PATIENCE: Duration = Duration::from_millis(30);

const APPEARANCE: &str = "org.freedesktop.appearance";
const SCHEME: &str = "color-scheme";

/// What the portal last said: 1 dark, 2 light, anything else no preference.
static SAID: AtomicU8 = AtomicU8::new(0);
static CHANGED: AtomicBool = AtomicBool::new(false);

fn dark_of(said: u8) -> Option<bool> {
    match said {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// Whether the system asks for dark. The first call starts watching, and `wake`
/// is then called, from another thread, whenever the answer changes.
pub(crate) fn dark(wake: impl Fn() + Send + 'static) -> Option<bool> {
    static WATCH: Once = Once::new();
    WATCH.call_once(|| {
        let (answered, first) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("sagui-theme".to_owned())
            .spawn(move || {
                watch(answered, wake);
            });
        if started.is_ok() {
            // An error means the thread gave up, which is an answer too.
            let _ = first.recv_timeout(PATIENCE);
        }
    });
    dark_of(SAID.load(Ordering::Acquire))
}

/// Whether [`dark`] has a new answer since this was last asked.
pub(crate) fn take_changed() -> bool {
    CHANGED.swap(false, Ordering::AcqRel)
}

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";

/// The number inside a variant. `Read` puts one variant around another; a
/// message with more of them is not the portal's.
fn number(value: &mut Cursor<'_>) -> Option<u32> {
    for _ in 0..4 {
        match value.signature()? {
            "u" => return value.u32(),
            "v" => {}
            _ => return None,
        }
    }
    None
}

/// The scheme a `SettingChanged` signal brings, if that is what this is.
fn change(message: &Message) -> Option<u32> {
    if message.kind != SIGNAL || message.member != "SettingChanged" {
        return None;
    }
    let mut body = message.body();
    (body.string()? == APPEARANCE && body.string()? == SCHEME)
        .then(|| number(&mut body))
        .flatten()
}

/// A method call whose arguments are all strings, at most two of them.
fn call(serial: u32, to: [&str; 4], arguments: &[&str]) -> Vec<u8> {
    let mut body = Vec::new();
    for argument in arguments {
        put_string(&mut body, argument);
    }
    dbus::message(serial, to, &"ss"[..arguments.len()], &body)
}

fn watch(answered: mpsc::Sender<()>, wake: impl Fn()) -> Option<()> {
    let mut bus = connect()?;
    // A bus that accepts and then says nothing must not keep the thread for ever
    // while it is still being set up.
    bus.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    greet(&mut bus).ok()?;
    let tell = |number: Option<u32>| {
        let Some(number) = number else { return };
        let said = number.min(u8::MAX.into()) as u8;
        if SAID.swap(said, Ordering::AcqRel) != said {
            CHANGED.store(true, Ordering::Release);
            wake();
        }
    };
    let rule = format!(
        "type='signal',sender='{PORTAL}',interface='{SETTINGS}',member='SettingChanged',\
         arg0='{APPEARANCE}',arg1='{SCHEME}'"
    );
    // Listened to before reading, so that no change falls between the two.
    bus.write_all(&call(1, daemon("Hello"), &[])).ok()?;
    bus.write_all(&call(2, daemon("AddMatch"), &[&rule])).ok()?;
    let read = |serial, member| {
        call(
            serial,
            [PORTAL, PATH, SETTINGS, member],
            &[APPEARANCE, SCHEME],
        )
    };
    bus.write_all(&read(3, "ReadOne")).ok()?;
    let mut answered = Some(answered);
    loop {
        let message = read_message(&mut bus).ok()?;
        tell(change(&message));
        match (message.kind, message.reply_to) {
            // `Read` is what portals older than 1.17 have.
            (ERROR, 3) => bus.write_all(&read(4, "Read")).ok()?,
            (RETURN, 3 | 4) | (ERROR, 4) => {
                if message.kind == RETURN {
                    tell(number(&mut message.body()));
                }
                if let Some(answered) = answered.take() {
                    let _ = answered.send(());
                }
                // From here on only changes come, however rarely.
                bus.set_read_timeout(None).ok()?;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::put_u32;

    #[test]
    fn a_call_reads_back_as_it_was_written() {
        let sent = call(
            7,
            [PORTAL, PATH, SETTINGS, "ReadOne"],
            &[APPEARANCE, SCHEME],
        );
        let message = read_message(&mut sent.as_slice()).unwrap();
        assert_eq!((message.kind, message.member.as_str()), (1, "ReadOne"));
        let mut body = message.body();
        assert_eq!(body.string(), Some(APPEARANCE));
        assert_eq!(body.string(), Some(SCHEME));
    }

    #[test]
    fn the_scheme_is_read_from_a_signal_through_its_variants() {
        let mut body = Vec::new();
        put_string(&mut body, APPEARANCE);
        put_string(&mut body, SCHEME);
        body.extend_from_slice(&[1, b'v', 0, 1, b'u', 0]);
        put_u32(&mut body, 1);
        let mut signal = Message {
            kind: SIGNAL,
            member: "SettingChanged".to_owned(),
            body,
            ..Message::default()
        };
        assert_eq!(change(&signal), Some(1));
        signal.body.truncate(signal.body.len() - 1);
        assert_eq!(change(&signal), None, "a short message is not read past");
        assert_eq!(
            [0, 1, 2, 3].map(dark_of),
            [None, Some(true), Some(false), None]
        );
    }

    /// Any program of the session can write to this one.
    #[test]
    fn variants_without_end_are_given_up() {
        let mut body = Vec::new();
        put_string(&mut body, APPEARANCE);
        put_string(&mut body, SCHEME);
        body.extend([1, b'v', 0].repeat(300_000));
        let signal = Message {
            kind: SIGNAL,
            member: "SettingChanged".to_owned(),
            body,
            ..Message::default()
        };
        assert_eq!(change(&signal), None);
    }
}
