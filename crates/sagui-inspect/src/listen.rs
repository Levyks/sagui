//! Listens for inspectors on this computer, and passes on what they ask.

use crate::job::Job;
use crate::protocol::{self, Answer, Card, Op, Reply, Request, VERSION};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::time::Duration;

/// A line longer than this is not a request.
const LONGEST: u64 = 4 << 20;

/// While it lives, inspectors find the application.
pub struct Open {
    card: PathBuf,
    port: u16,
    over: Arc<AtomicBool>,
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.card);
        self.over.store(true, Ordering::Relaxed);
        // The listener waits for a connection to look at that.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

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

fn error(message: String) -> Reply {
    Reply::Error { message }
}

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

fn say(stream: &mut TcpStream, answer: &Answer) -> std::io::Result<()> {
    let mut line = serde_json::to_string(answer)?;
    line.push('\n');
    stream.write_all(line.as_bytes())
}

/// Compares without telling by its duration how much was right.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn serve(stream: TcpStream, token: &str, jobs: &Sender<Job>, wake: &dyn Fn()) {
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

fn talk(stream: TcpStream, token: &str, jobs: &Sender<Job>, wake: &dyn Fn(), marked: &mut bool) {
    let _ = stream.set_nodelay(true);
    let Ok(mut out) = stream.try_clone() else {
        return;
    };
    let mut lines = BufReader::new(stream);
    let mut known = false;
    // Whoever does not know the token soon is not an inspector.
    let _ = out.set_read_timeout(Some(Duration::from_secs(5)));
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
            let _ = out.set_read_timeout(None);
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
