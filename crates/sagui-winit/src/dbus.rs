//! The session bus, by hand: what `portal` and the notifications say to it. The
//! `zbus` an accessible window already links would add some 300 KB.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;

// Header fields of a message.
const F_PATH: u8 = 1;
const F_INTERFACE: u8 = 2;
const F_MEMBER: u8 = 3;
const F_REPLY_SERIAL: u8 = 5;
const F_DESTINATION: u8 = 6;
const F_SIGNATURE: u8 = 8;

pub(crate) const RETURN: u8 = 2;
pub(crate) const ERROR: u8 = 3;
pub(crate) const SIGNAL: u8 = 4;

pub(crate) fn pad(out: &mut Vec<u8>, to: usize) {
    out.resize(out.len().next_multiple_of(to), 0);
}

pub(crate) fn put_u32(out: &mut Vec<u8>, value: u32) {
    pad(out, 4);
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn put_string(out: &mut Vec<u8>, value: &str) {
    put_u32(out, value.len() as u32);
    out.extend_from_slice(value.as_bytes());
    out.push(0);
}

/// A method call, with `body` marshalled as `signature` says.
pub(crate) fn message(serial: u32, to: [&str; 4], signature: &str, body: &[u8]) -> Vec<u8> {
    let [destination, path, interface, member] = to;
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
    if !signature.is_empty() {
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
    out.extend_from_slice(body);
    out
}

/// The bus itself, for `Hello` and `AddMatch`.
pub(crate) fn daemon(member: &str) -> [&str; 4] {
    [
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        member,
    ]
}

/// An array, whose elements `fill` writes, aligned to `align` bytes each.
pub(crate) fn put_array(out: &mut Vec<u8>, align: usize, fill: impl FnOnce(&mut Vec<u8>)) {
    put_u32(out, 0);
    let length = out.len() - 4;
    // The padding before the first element is not part of the length.
    pad(out, align);
    let start = out.len();
    fill(out);
    let bytes = (out.len() - start) as u32;
    out[length..length + 4].copy_from_slice(&bytes.to_le_bytes());
}

/// Reads values out of a message, giving `None` past its end.
pub(crate) struct Cursor<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) at: usize,
    pub(crate) big: bool,
}

impl<'a> Cursor<'a> {
    pub(crate) fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let taken = self.bytes.get(self.at..self.at.checked_add(len)?)?;
        self.at += len;
        Some(taken)
    }

    pub(crate) fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }

    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.align(4);
        let bytes = self.take(4)?.try_into().ok()?;
        Some(if self.big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    }

    /// Text of `len` bytes and the zero after it.
    pub(crate) fn text(&mut self, len: usize) -> Option<&'a str> {
        let text = std::str::from_utf8(self.take(len)?).ok()?;
        self.take(1)?;
        Some(text)
    }

    pub(crate) fn string(&mut self) -> Option<&'a str> {
        let len = self.u32()?;
        self.text(len as usize)
    }

    pub(crate) fn signature(&mut self) -> Option<&'a str> {
        let len = self.u8()?;
        self.text(len.into())
    }
}

#[derive(Default)]
pub(crate) struct Message {
    pub(crate) kind: u8,
    pub(crate) reply_to: u32,
    pub(crate) member: String,
    pub(crate) big: bool,
    pub(crate) body: Vec<u8>,
}

impl Message {
    pub(crate) fn body(&self) -> Cursor<'_> {
        Cursor {
            bytes: &self.body,
            at: 0,
            big: self.big,
        }
    }
}

pub(crate) fn read_message(from: &mut impl Read) -> io::Result<Message> {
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
pub(crate) fn connect() -> Option<UnixStream> {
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
pub(crate) fn greet(stream: &mut UnixStream) -> io::Result<()> {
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
