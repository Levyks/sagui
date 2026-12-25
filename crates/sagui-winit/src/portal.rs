//! The system's light or dark setting, which winit does not report on Linux and
//! the BSDs: `color-scheme` of the desktop portal. Without a portal everything
//! here is silent.
//!
//! The portal is asked over D-Bus by hand. The `zbus` an accessible window
//! already links would add some 300 KB for these three messages.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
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

// Header fields of a message.
const F_PATH: u8 = 1;
const F_INTERFACE: u8 = 2;
const F_MEMBER: u8 = 3;
const F_REPLY_SERIAL: u8 = 5;
const F_DESTINATION: u8 = 6;
const F_SIGNATURE: u8 = 8;

const RETURN: u8 = 2;
const ERROR: u8 = 3;
const SIGNAL: u8 = 4;

fn pad(out: &mut Vec<u8>, to: usize) {
    out.resize(out.len().next_multiple_of(to), 0);
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    pad(out, 4);
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_string(out: &mut Vec<u8>, value: &str) {
    put_u32(out, value.len() as u32);
    out.extend_from_slice(value.as_bytes());
    out.push(0);
}

/// A method call whose arguments are all strings, at most two of them.
fn call(serial: u32, to: [&str; 4], arguments: &[&str]) -> Vec<u8> {
    let [destination, path, interface, member] = to;
    let mut body = Vec::new();
    for argument in arguments {
        put_string(&mut body, argument);
    }
    let mut fields = Vec::new();
    for (code, kind, value) in [
        (F_PATH, b'o', path),
        (F_INTERFACE, b's', interface),
        (F_MEMBER, b's', member),
        (F_DESTINATION, b's', destination),
    ] {
        pad(&mut fields, 8);
        fields.extend_from_slice(&[code, 1, kind, 0]);
        put_string(&mut fields, value);
    }
    if !arguments.is_empty() {
        let signature = &"ss"[..arguments.len()];
        pad(&mut fields, 8);
        fields.extend_from_slice(&[F_SIGNATURE, 1, b'g', 0, signature.len() as u8]);
        fields.extend_from_slice(signature.as_bytes());
        fields.push(0);
    }
    // Little endian, a method call, no flags, version 1.
    let mut out = vec![b'l', 1, 0, 1];
    put_u32(&mut out, body.len() as u32);
    put_u32(&mut out, serial);
    put_u32(&mut out, fields.len() as u32);
    out.extend_from_slice(&fields);
    pad(&mut out, 8);
    out.extend_from_slice(&body);
    out
}

/// Reads values out of a message, giving `None` past its end.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
    big: bool,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let taken = self.bytes.get(self.at..self.at.checked_add(len)?)?;
        self.at += len;
        Some(taken)
    }

    fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u32(&mut self) -> Option<u32> {
        self.align(4);
        let bytes = self.take(4)?.try_into().ok()?;
        Some(if self.big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    }

    /// Text of `len` bytes and the zero after it.
    fn text(&mut self, len: usize) -> Option<&'a str> {
        let text = std::str::from_utf8(self.take(len)?).ok()?;
        self.take(1)?;
        Some(text)
    }

    fn string(&mut self) -> Option<&'a str> {
        let len = self.u32()?;
        self.text(len as usize)
    }

    fn signature(&mut self) -> Option<&'a str> {
        let len = self.u8()?;
        self.text(len.into())
    }

    /// The number inside a variant. `Read` puts one variant around another; a
    /// message with more of them is not the portal's.
    fn number(&mut self) -> Option<u32> {
        for _ in 0..4 {
            match self.signature()? {
                "u" => return self.u32(),
                "v" => {}
                _ => return None,
            }
        }
        None
    }
}

#[derive(Default)]
struct Message {
    kind: u8,
    reply_to: u32,
    member: String,
    big: bool,
    body: Vec<u8>,
}

impl Message {
    fn body(&self) -> Cursor<'_> {
        Cursor {
            bytes: &self.body,
            at: 0,
            big: self.big,
        }
    }

    /// The scheme a `SettingChanged` signal brings, if that is what this is.
    fn change(&self) -> Option<u32> {
        if self.kind != SIGNAL || self.member != "SettingChanged" {
            return None;
        }
        let mut body = self.body();
        (body.string()? == APPEARANCE && body.string()? == SCHEME)
            .then(|| body.number())
            .flatten()
    }
}

fn read_message(from: &mut impl Read) -> io::Result<Message> {
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    let mut fixed = [0; 16];
    from.read_exact(&mut fixed)?;
    let big = fixed[0] == b'B';
    let mut lengths = Cursor {
        bytes: &fixed,
        at: 4,
        big,
    };
    let body = lengths.u32().ok_or_else(bad)? as usize;
    lengths.u32();
    let fields = lengths.u32().ok_or_else(bad)? as usize;
    // Far more than anything asked for here comes to.
    if body > 1 << 20 || fields > 1 << 16 {
        return Err(bad());
    }
    let mut header = vec![0; fields.next_multiple_of(8)];
    from.read_exact(&mut header)?;
    let mut message = Message {
        kind: fixed[1],
        big,
        body: vec![0; body],
        ..Message::default()
    };
    from.read_exact(&mut message.body)?;
    let mut field = Cursor {
        bytes: &header[..fields],
        at: 0,
        big,
    };
    while field.at < fields {
        let code = field.u8().ok_or_else(bad)?;
        match field.signature().ok_or_else(bad)? {
            "s" | "o" => {
                let value = field.string().ok_or_else(bad)?;
                if code == F_MEMBER {
                    value.clone_into(&mut message.member);
                }
            }
            "u" => {
                let value = field.u32().ok_or_else(bad)?;
                if code == F_REPLY_SERIAL {
                    message.reply_to = value;
                }
            }
            "g" => {
                field.signature().ok_or_else(bad)?;
            }
            _ => return Err(bad()),
        }
        field.align(8);
    }
    Ok(message)
}

/// The socket of the session bus, from the addresses the environment names.
fn connect() -> Option<UnixStream> {
    let named = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
    for address in named.split(';') {
        let Some(keys) = address.strip_prefix("unix:") else {
            continue;
        };
        for key in keys.split(',') {
            if let Some(path) = key.strip_prefix("path=")
                && let Ok(stream) = UnixStream::connect(path)
            {
                return Some(stream);
            }
            #[cfg(target_os = "linux")]
            if let Some(name) = key.strip_prefix("abstract=") {
                use std::os::linux::net::SocketAddrExt;
                use std::os::unix::net::SocketAddr;
                if let Ok(address) = SocketAddr::from_abstract_name(name)
                    && let Ok(stream) = UnixStream::connect_addr(&address)
                {
                    return Some(stream);
                }
            }
        }
    }
    if !named.is_empty() {
        return None;
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    UnixStream::connect(std::path::Path::new(&runtime).join("bus")).ok()
}

/// Says who is calling, which the bus takes from the socket itself.
fn greet(stream: &mut UnixStream) -> io::Result<()> {
    stream.write_all(b"\0AUTH EXTERNAL\r\nDATA\r\n")?;
    let mut lines = Vec::new();
    let mut byte = [0];
    // "DATA", then "OK" and the server's id. Nothing follows until `BEGIN`.
    while !(lines.starts_with(b"DATA") && lines.iter().filter(|&&b| b == b'\n').count() == 2) {
        stream.read_exact(&mut byte)?;
        lines.push(byte[0]);
        if lines.len() > 200 || lines.starts_with(b"REJECTED") || lines.starts_with(b"ERROR") {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    stream.write_all(b"BEGIN\r\n")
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
    let daemon = |member| {
        [
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            member,
        ]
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
        tell(message.change());
        match (message.kind, message.reply_to) {
            // `Read` is what portals older than 1.17 have.
            (ERROR, 3) => bus.write_all(&read(4, "Read")).ok()?,
            (RETURN, 3 | 4) | (ERROR, 4) => {
                if message.kind == RETURN {
                    tell(message.body().number());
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
        assert_eq!(signal.change(), Some(1));
        signal.body.truncate(signal.body.len() - 1);
        assert_eq!(signal.change(), None, "a short message is not read past");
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
        assert_eq!(signal.change(), None);
    }
}
