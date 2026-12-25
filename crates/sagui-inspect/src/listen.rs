//! Listens for inspectors on this computer, and passes on what they ask.

use crate::job::Job;
#[cfg(not(target_os = "android"))]
use crate::protocol::Card;
use crate::protocol::{self, Answer, Op, Reply, Request, VERSION};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
#[cfg(not(target_os = "android"))]
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
#[cfg(not(target_os = "android"))]
use std::path::PathBuf;
#[cfg(not(target_os = "android"))]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A line longer than this is not a request.
const LONGEST: u64 = 4 << 20;
/// A greeting is not longer than this, and does not take longer.
const GREETING: u64 = 512;
pub const GREETING_TIME: Duration = Duration::from_secs(3);

/// A connection of an inspector.
pub trait Stream: Read + Write + Send + Sized {
    fn twin(&self) -> std::io::Result<Self>;
    fn patience(&self, time: Option<Duration>) -> std::io::Result<()>;
    fn closer(&self) -> std::io::Result<Close>;
}

impl Stream for TcpStream {
    fn twin(&self) -> std::io::Result<Self> {
        self.set_nodelay(true)?;
        self.try_clone()
    }
    fn patience(&self, time: Option<Duration>) -> std::io::Result<()> {
        self.set_read_timeout(time)
    }
    fn closer(&self) -> std::io::Result<Close> {
        let twin = self.try_clone()?;
        Ok(Box::new(move || {
            let _ = twin.shutdown(std::net::Shutdown::Both);
        }))
    }
}

/// Reads until a moment, however slowly the bytes come in.
pub struct Timed<S> {
    pub stream: S,
    pub until: Option<Instant>,
}

impl<S: Stream> Read for Timed<S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if let Some(until) = self.until {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            self.stream.patience(Some(left))?;
        }
        self.stream.read(buf)
    }
}

impl<S: Write> Write for Timed<S> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.stream.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

/// Counts connections, so that nobody can open threads without end. Those that have not
/// shown yet who they are have few places of their own. When these are taken the oldest of
/// them has to go, so that nobody can hold them against an inspector.
#[derive(Default)]
pub struct Door {
    strangers: Mutex<VecDeque<(u64, Close)>>,
    known: AtomicUsize,
    next: AtomicU64,
}

/// Ends a connection from another thread.
pub type Close = Box<dyn FnOnce() + Send>;

/// One place, free again when dropped.
pub struct Place {
    door: Arc<Door>,
    /// Of this connection, never used again.
    pub number: u64,
    known: bool,
}

impl Door {
    const STRANGERS: usize = 16;
    const KNOWN: usize = 64;

    pub fn enter(self: &Arc<Self>, close: Close) -> Place {
        // Not zero, which is nobody.
        let number = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let mut strangers = self.strangers.lock().unwrap();
        let oldest = (strangers.len() >= Self::STRANGERS)
            .then(|| strangers.pop_front())
            .flatten();
        strangers.push_back((number, close));
        drop(strangers);
        if let Some((_, close)) = oldest {
            close();
        }
        Place {
            door: self.clone(),
            number,
            known: false,
        }
    }
}

impl Place {
    fn leave_strangers(&self) {
        let mut strangers = self.door.strangers.lock().unwrap();
        strangers.retain(|(number, _)| *number != self.number);
    }

    /// It has shown who it is. `false` if there are too many of those.
    pub fn is_known(&mut self) -> bool {
        self.leave_strangers();
        self.known = true;
        self.door.known.fetch_add(1, Ordering::Relaxed) < Door::KNOWN
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if self.known {
            self.door.known.fetch_sub(1, Ordering::Relaxed);
        } else {
            self.leave_strangers();
        }
    }
}

/// A thread for each connection that there is a place for.
fn welcome<S: Stream + 'static>(
    stream: S,
    door: &Arc<Door>,
    token: impl Fn(&str) -> bool + Send + 'static,
    jobs: &Sender<Job>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) {
    let Ok(close) = stream.closer() else {
        return;
    };
    let place = door.enter(close);
    let (jobs, wake) = (jobs.clone(), wake.clone());
    let _ = std::thread::Builder::new()
        .name("sagui-inspect".into())
        .spawn(move || serve(stream, place, &token, &jobs, &*wake));
}

#[cfg(not(target_os = "android"))]
/// While it lives, inspectors find the application.
pub struct Open {
    card: PathBuf,
    port: u16,
    over: Arc<AtomicBool>,
}

#[cfg(not(target_os = "android"))]
impl Drop for Open {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.card);
        self.over.store(true, Ordering::Relaxed);
        // The listener waits for a connection to look at that.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

#[cfg(not(target_os = "android"))]
/// Listens for the application `pid`. What inspectors ask arrives at the receiver, after
/// which `wake` is called on another thread.
pub fn listen(
    app: &str,
    pid: u32,
    dir: String,
    wake: impl Fn() + Send + Sync + 'static,
) -> std::io::Result<(Receiver<Job>, Open)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let token = secret()?;
    let port = listener.local_addr()?.port();
    let card = write_card(&Card {
        version: VERSION,
        app: app.to_owned(),
        pid,
        port,
        token: token.clone(),
        started: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        dir,
        device: None,
    })?;
    let (send, jobs) = channel();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
    let over = Arc::new(AtomicBool::new(false));
    let door = Arc::new(Door::default());
    std::thread::Builder::new()
        .name("sagui-inspect".into())
        .spawn({
            let over = over.clone();
            move || {
                for stream in listener.incoming().flatten() {
                    if over.load(Ordering::Relaxed) {
                        return;
                    }
                    let token = token.clone();
                    welcome(
                        stream,
                        &door,
                        move |given| same(given, &token),
                        &send,
                        &wake,
                    );
                }
            }
        })?;
    Ok((jobs, Open { card, port, over }))
}

#[cfg(target_os = "android")]
pub use device::{Open, listen};

/// On an Android device: a socket without a file, which `adb forward` leads to. It needs
/// no permission of the application, unlike a port.
#[cfg(target_os = "android")]
mod device {
    use super::*;
    use std::os::android::net::SocketAddrExt;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};

    impl Stream for UnixStream {
        fn twin(&self) -> std::io::Result<Self> {
            self.try_clone()
        }
        fn patience(&self, time: Option<Duration>) -> std::io::Result<()> {
            self.set_read_timeout(time)
        }
        fn closer(&self) -> std::io::Result<Close> {
            let twin = self.try_clone()?;
            Ok(Box::new(move || {
                let _ = twin.shutdown(std::net::Shutdown::Both);
            }))
        }
    }

    /// The system closes the socket with the process.
    pub struct Open;

    /// Where inspectors write their tokens: into the private folder of this application. The
    /// system lets them do that for debuggable applications only.
    fn folder() -> Option<std::path::PathBuf> {
        use std::os::unix::fs::MetadataExt;
        let line = std::fs::read("/proc/self/cmdline").ok()?;
        let process = String::from_utf8(line.split(|b| *b == 0).next()?.to_vec()).ok()?;
        let package = process.split(':').next()?;
        // Each user of the device has 100,000 numbers.
        let user = std::fs::metadata("/proc/self").ok()?.uid() / 100_000;
        Some(format!("/data/user/{user}/{package}/{}", protocol::DEVICE_TOKENS).into())
    }

    /// Whether one of the inspectors has this token.
    fn token(given: &str) -> bool {
        let files = folder().and_then(|f| std::fs::read_dir(f).ok());
        files.into_iter().flatten().flatten().take(200).any(|file| {
            std::fs::read_to_string(file.path())
                .is_ok_and(|token| token.trim().len() == 48 && same(given, token.trim()))
        })
    }

    /// Whether adb connects, and not another application on the device. On the computer
    /// any program can use the port of adb, so there is a token as well.
    fn is_adb(stream: &UnixStream) -> bool {
        const ROOT: libc::uid_t = 0;
        const SHELL: libc::uid_t = 2000;
        let mut who = libc::ucred {
            pid: 0,
            uid: libc::uid_t::MAX,
            gid: 0,
        };
        let mut size = size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: the pointers are to locals of the sizes given, for the time of the call.
        let failed = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut who).cast(),
                &raw mut size,
            )
        };
        failed == 0 && (who.uid == SHELL || who.uid == ROOT)
    }

    /// Listens for the process `pid`. What inspectors ask arrives at the receiver, after
    /// which `wake` is called on another thread.
    pub fn listen(
        _app: &str,
        pid: u32,
        _dir: String,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<(Receiver<Job>, Open)> {
        // Those for an earlier process of this application.
        if let Some(folder) = folder() {
            let _ = std::fs::remove_dir_all(folder);
        }
        let name = format!("{}{pid}", protocol::DEVICE_SOCKET);
        let listener = UnixListener::bind_addr(&SocketAddr::from_abstract_name(name)?)?;
        let (send, jobs) = channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let door = Arc::new(Door::default());
        std::thread::Builder::new()
            .name("sagui-inspect".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if !is_adb(&stream) {
                        continue;
                    }
                    welcome(stream, &door, token, &send, &wake);
                }
            })?;
        Ok((jobs, Open))
    }
}

fn error(message: String) -> Reply {
    Reply::Error { message }
}

#[cfg(not(target_os = "android"))]
fn write_card(card: &Card) -> std::io::Result<PathBuf> {
    let path = protocol::cards_dir().join(format!("{}.json", card.pid));
    write_private(&path, &serde_json::to_string(card)?)?;
    Ok(path)
}

/// Creates a file that only the user can read. Fails if there is one.
fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    options.open(path)
}

/// Writes a file that only the user can read, all of it at once for whoever reads it.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let part = path.with_extension(format!("{}.part", secret()?));
    let written = create_private(&part)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .and_then(|()| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// A number for an application that has no process on this computer: a page, or one on a
/// device. It is taken from now on, also for other inspectors that ask at the same time.
/// Odd ones are never those of a process on Windows.
#[cfg(not(target_os = "android"))]
pub fn free_number() -> std::io::Result<u32> {
    // Takes away the cards of those that are gone.
    crate::client::apps();
    let mut denied = 0;
    for number in (1..100_000).step_by(2) {
        let path = protocol::cards_dir().join(format!("{number}.json"));
        // Somebody took it and did not get to use it.
        let left = std::fs::metadata(&path).is_ok_and(|m| {
            let age = m.modified().ok().and_then(|t| t.elapsed().ok());
            m.len() == 0 && age.is_some_and(|a| a > Duration::from_secs(60))
        });
        if left {
            let _ = std::fs::remove_file(&path);
        }
        match create_private(&path) {
            Ok(_) => return Ok(number),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            // What Windows says about a file that is just being deleted, or about a folder
            // that is not ours, which would never end.
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && denied < 100 => {
                denied += 1;
            }
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("there is no free number"))
}

/// A word that nobody can guess.
pub fn secret() -> std::io::Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn say(stream: &mut impl Stream, answer: &Answer) -> std::io::Result<()> {
    let mut line = serde_json::to_string(answer)?;
    line.push('\n');
    stream.write_all(line.as_bytes())
}

/// Compares without telling by its duration how much was right.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// What an inspector did that must not stay when it is gone.
#[derive(Default)]
struct Left {
    acts: bool,
    marks: bool,
    theme: bool,
}

fn serve(
    stream: impl Stream,
    place: Place,
    token: &dyn Fn(&str) -> bool,
    jobs: &Sender<Job>,
    wake: &dyn Fn(),
) {
    let mut left = Left::default();
    let from = place.number;
    talk(stream, place, token, jobs, wake, &mut left);
    let mut undo = Vec::new();
    if left.acts {
        undo.push(Op::Bye);
    }
    if left.marks {
        undo.extend([Op::Highlight { target: None }, Op::Pick { on: false }]);
    }
    if left.theme {
        undo.push(Op::Theme {
            dark: None,
            keep: false,
        });
    }
    if undo.is_empty() {
        return;
    }
    for op in undo {
        let _ = jobs.send(Job {
            request: Request {
                id: 0,
                window: None,
                from,
                op,
            },
            answer: Box::new(|_| {}),
        });
    }
    wake();
}

fn talk(
    stream: impl Stream,
    mut place: Place,
    token: &dyn Fn(&str) -> bool,
    jobs: &Sender<Job>,
    wake: &dyn Fn(),
    left: &mut Left,
) {
    let Ok(mut out) = stream.twin() else {
        return;
    };
    // Whoever does not know the token soon is not an inspector.
    let mut lines = BufReader::new(Timed {
        stream,
        until: Some(Instant::now() + GREETING_TIME),
    });
    let mut known = false;
    let mut looks = false;
    loop {
        let mut line = String::new();
        let longest = if known { LONGEST } else { GREETING };
        match (&mut lines).take(longest).read_line(&mut line) {
            Ok(n) if n > 0 && line.ends_with('\n') => {}
            _ => return,
        }
        let Ok(mut request) = serde_json::from_str::<Request>(&line) else {
            return;
        };
        request.from = place.number;
        let id = request.id;
        if !known {
            let Op::Hello {
                token: given,
                version,
                look,
            } = &request.op
            else {
                return;
            };
            if given.is_empty() || !token(given) {
                return;
            }
            looks = *look;
            if *version != VERSION {
                let message = format!(
                    "The application speaks version {VERSION} and this inspector version {version}. \
                     Install the sagui-inspector that matches the sagui of the application."
                );
                let _ = say(
                    &mut out,
                    &Answer {
                        id,
                        reply: error(message),
                    },
                );
                return;
            }
            known = place.is_known();
            if !known {
                return;
            }
            lines.get_mut().until = None;
            let _ = out.patience(None);
        }
        if (looks && !request.op.only_looks()) || matches!(request.op, Op::Bye) {
            let reply = error("This inspector was started to look only.".into());
            if say(&mut out, &Answer { id, reply }).is_err() {
                return;
            }
            continue;
        }
        match request.op {
            Op::Act { .. } => left.acts = true,
            Op::Highlight { .. } | Op::Pick { .. } => left.marks = true,
            Op::Theme { dark, keep } => left.theme = dark.is_some() && !keep,
            _ => {}
        }
        let (send, answer) = sync_channel(1);
        if jobs
            .send(Job {
                request,
                answer: Box::new(move |reply| {
                    let _ = send.send(reply);
                }),
            })
            .is_err()
        {
            return;
        }
        wake();
        let reply = match answer.recv_timeout(Duration::from_secs(20)) {
            Ok(reply) => reply,
            // The application, or the page of a browser, is gone.
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => error(
                "The application did not answer in 20 seconds. Its window may be busy or blocked."
                    .into(),
            ),
        };
        if say(&mut out, &Answer { id, reply }).is_err() {
            return;
        }
    }
}
