//! A lock on a file says who is first, and a socket beside it carries the rest, in
//! the folder of the session that only the user can enter.

use super::{CLOSING, LARGEST, decode, receive};
use sagui_core::platform::UiDispatcher;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use web_time::{Duration, Instant};

/// The lock is held until the process ends, which frees it, also after a crash.
pub(crate) struct Claim {
    lock: File,
    socket: UnixListener,
}

pub(super) enum Start {
    First(Claim),
    HandedOver,
    Alone,
}

pub(super) fn bytes(string: &OsStr) -> Vec<u8> {
    string.as_bytes().to_vec()
}

pub(super) fn string(bytes: &[u8]) -> Option<OsString> {
    Some(OsString::from_vec(bytes.to_vec()))
}

/// The lock and the socket of `app_id` in this session, without their endings. The
/// name has dots, so endings are added and never put in their place.
fn place(app_id: &str) -> Option<String> {
    // macOS has no runtime folder, but its temporary one is of the user alone.
    let variable = if cfg!(target_os = "macos") {
        "TMPDIR"
    } else {
        "XDG_RUNTIME_DIR"
    };
    let dir = PathBuf::from(std::env::var_os(variable)?);
    let about = dir.metadata().ok()?;
    if !dir.is_absolute() || !about.is_dir() || about.permissions().mode() & 0o077 != 0 {
        return None;
    }
    // One for each session, which the display stands for.
    let display = std::env::var("WAYLAND_DISPLAY")
        .or_else(|_| std::env::var("DISPLAY"))
        .unwrap_or_default();
    let display: String = display
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(16)
        .collect();
    let dash = if display.is_empty() { "" } else { "-" };
    Some(format!("{}/{app_id}{dash}{display}", dir.to_str()?))
}

pub(super) fn claim(app_id: &str, message: &[u8]) -> Start {
    let Some(place) = place(app_id) else {
        return Start::Alone;
    };
    let socket = PathBuf::from(format!("{place}.sock"));
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(format!("{place}.lock"));
    let Ok(lock) = lock else {
        return Start::Alone;
    };
    // A file of another user would not have opened; this is for a folder of one.
    let owner = |path: &Path| path.metadata().map(|about| about.uid()).ok();
    if Path::new(&place).parent().and_then(owner) != lock.metadata().map(|about| about.uid()).ok() {
        return Start::Alone;
    }
    // Two started at once: the first to lock listens, the other waits for that.
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        if lock.try_lock().is_ok() {
            // What a crash left behind.
            let _ = std::fs::remove_file(&socket);
            return match UnixListener::bind(&socket) {
                Ok(socket) => Start::First(Claim { lock, socket }),
                Err(_) => Start::Alone,
            };
        }
        // Not answered: it may just have ended, so the lock is tried again.
        if let Ok(stream) = UnixStream::connect(&socket)
            && hand_over(stream, message)
        {
            return Start::HandedOver;
        }
        if Instant::now() >= until {
            return Start::Alone;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn hand_over(mut stream: UnixStream, message: &[u8]) -> bool {
    let mut answer = [0];
    message.len() <= LARGEST
        && stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .and_then(|()| stream.set_read_timeout(Some(Duration::from_secs(5))))
            .and_then(|()| stream.write_all(message))
            .and_then(|()| stream.shutdown(Shutdown::Write))
            .and_then(|()| stream.read_exact(&mut answer))
            .is_ok()
}

/// All of one message, if it comes within the time and is not too large.
fn take(stream: &mut UnixStream) -> Option<Vec<u8>> {
    let until = Instant::now() + Duration::from_secs(2);
    let mut message = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let left = until.checked_duration_since(Instant::now())?;
        stream
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .ok()?;
        match stream.read(&mut chunk).ok()? {
            0 => return Some(message),
            read => message.extend_from_slice(&chunk[..read]),
        }
        if message.len() > LARGEST {
            return None;
        }
    }
}

pub(super) fn serve(claim: Claim, dispatcher: UiDispatcher) {
    std::thread::spawn(move || {
        let _lock = claim.lock;
        // One at a time: who waits, waits in the system's queue.
        for mut stream in claim.socket.incoming().flatten() {
            let second = take(&mut stream).and_then(|message| decode(&message));
            if let Some(second) = second.filter(|_| !CLOSING.load(Ordering::Acquire)) {
                dispatcher.post(move || receive(second));
                let _ = stream.write_all(&[1]);
            }
        }
    });
}
