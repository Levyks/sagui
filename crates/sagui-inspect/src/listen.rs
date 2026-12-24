//! Listens for inspectors on this computer, and passes on what they ask.

use crate::job::Job;
#[cfg(not(target_os = "android"))]
use crate::protocol::Card;
use crate::protocol::{self, Answer, Op, Reply, Request, VERSION};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
#[cfg(not(target_os = "android"))]
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
#[cfg(not(target_os = "android"))]
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(not(target_os = "android"))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::time::Duration;

/// A line longer than this is not a request.
const LONGEST: u64 = 4 << 20;

/// A connection of an inspector.
trait Stream: Read + Write + Send + Sized {
    fn twin(&self) -> std::io::Result<Self>;
    fn patience(&self, time: Option<Duration>) -> std::io::Result<()>;
}

impl Stream for TcpStream {
    fn twin(&self) -> std::io::Result<Self> {
        self.set_nodelay(true)?;
        self.try_clone()
    }
    fn patience(&self, time: Option<Duration>) -> std::io::Result<()> {
        self.set_read_timeout(time)
    }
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
    std::thread::Builder::new()
        .name("sagui-inspect".into())
        .spawn({
            let over = over.clone();
            move || {
                for stream in listener.incoming().flatten() {
                    if over.load(Ordering::Relaxed) {
                        return;
                    }
                    let (send, wake, token) = (send.clone(), wake.clone(), token.clone());
                    let _ = std::thread::Builder::new()
                        .name("sagui-inspect".into())
                        .spawn(move || serve(stream, &token, &send, &*wake));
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
    }

    /// The system closes the socket with the process.
    pub struct Open;

    /// Whether adb connects, and not another application on the device. The system says
    /// who it is, so there is no token.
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
        let name = format!("{}{pid}", protocol::DEVICE_SOCKET);
        let listener = UnixListener::bind_addr(&SocketAddr::from_abstract_name(name)?)?;
        let (send, jobs) = channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        std::thread::Builder::new()
            .name("sagui-inspect".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if !is_adb(&stream) {
                        continue;
                    }
                    let (send, wake) = (send.clone(), wake.clone());
                    let _ = std::thread::Builder::new()
                        .name("sagui-inspect".into())
                        .spawn(move || serve(stream, "", &send, &*wake));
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

/// Writes a file that only the user can read.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let _ = std::fs::remove_file(path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    options.open(path)?.write_all(text.as_bytes())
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

fn serve(stream: impl Stream, token: &str, jobs: &Sender<Job>, wake: &dyn Fn()) {
    let mut marked = false;
    talk(stream, token, jobs, wake, &mut marked);
    if marked {
        // An inspector that is gone leaves nothing drawn in the application.
        for op in [Op::Highlight { target: None }, Op::Pick { on: false }] {
            let _ = jobs.send(Job {
                request: Request {
                    id: 0,
                    window: None,
                    op,
                },
                answer: Box::new(|_| {}),
            });
        }
        wake();
    }
}

fn talk(stream: impl Stream, token: &str, jobs: &Sender<Job>, wake: &dyn Fn(), marked: &mut bool) {
    let Ok(mut out) = stream.twin() else {
        return;
    };
    let mut lines = BufReader::new(stream);
    let mut known = false;
    // Whoever does not know the token soon is not an inspector.
    let _ = out.patience(Some(Duration::from_secs(5)));
    loop {
        let mut line = String::new();
        match (&mut lines).take(LONGEST).read_line(&mut line) {
            Ok(n) if n > 0 && line.ends_with('\n') => {}
            _ => return,
        }
        let Ok(request) = serde_json::from_str::<Request>(&line) else {
            return;
        };
        let id = request.id;
        if !known {
            let Op::Hello {
                token: given,
                version,
            } = &request.op
            else {
                return;
            };
            if !same(given, token) {
                return;
            }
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
            known = true;
            let _ = out.patience(None);
        }
        *marked |= matches!(request.op, Op::Highlight { .. } | Op::Pick { .. });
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
