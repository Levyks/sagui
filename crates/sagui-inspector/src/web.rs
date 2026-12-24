//! Pages in a browser. They cannot listen for inspectors, so a bridge does it for them: it
//! waits for pages on this computer, and lists each as an application like any other.
//!
//! The bridge is this program too. It is started when the first page is opened, and ends
//! when there was no page for a while.

use sagui_inspect::client::apps;
use sagui_inspect::job::Job;
use sagui_inspect::listen::{Open, listen, same, secret, write_private};
use sagui_inspect::protocol::{Answer, PAGE_KEY, Page, Reply, Request, VERSION, cards_dir};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::handshake::server::{ErrorResponse, Request as Ask, Response};
use tungstenite::http::StatusCode;
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

/// Without a page for so long, the bridge ends.
const REST: Duration = Duration::from_secs(30 * 60);

/// Where the bridge listens. Kept when it ends, so that a page that is still open finds
/// the next one.
#[derive(Clone, Serialize, Deserialize)]
struct Place {
    port: u16,
    token: String,
    /// Where the last page was opened from, for its source lines.
    dir: String,
}

fn place_file() -> PathBuf {
    cards_dir().join("web")
}

fn read_place() -> Option<Place> {
    serde_json::from_str(&std::fs::read_to_string(place_file()).ok()?).ok()
}

fn write_place(place: &Place) -> Result<(), String> {
    let text = serde_json::to_string(place).map_err(|e| e.to_string())?;
    write_private(&place_file(), &text).map_err(|e| e.to_string())
}

/// Whether our bridge listens there, and not some other program.
fn alive(place: &Place) -> bool {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, place.port));
    let Ok(stream) = TcpStream::connect_timeout(&at, Duration::from_millis(500)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let url = format!("ws://127.0.0.1:{}/", place.port);
    let Ok((mut socket, _)) = tungstenite::client(url, stream) else {
        return false;
    };
    let hello = Page {
        token: place.token.clone(),
        version: VERSION,
        app: String::new(),
    };
    let sent =
        serde_json::to_string(&hello).is_ok_and(|text| socket.send(Message::text(text)).is_ok());
    sent && matches!(socket.read(), Ok(Message::Text(text)) if text.as_str() == "here")
}

/// The bridge, started if there is none.
fn bridge() -> Result<Place, String> {
    if let Some(place) = read_place().filter(alive) {
        return Ok(place);
    }
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut command = Command::new(program);
    command
        .arg("web-bridge")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW and CREATE_NEW_PROCESS_GROUP, to go on without this terminal.
        command.creation_flags(0x0800_0000 | 0x0000_0200);
    }
    command.spawn().map_err(|e| e.to_string())?;
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
        if let Some(place) = read_place().filter(alive) {
            return Ok(place);
        }
    }
    Err("The bridge for pages does not start.".into())
}

/// The address with the way to the bridge behind the `#`.
fn with_place(url: &str, place: &Place) -> String {
    let sign = if url.contains('#') { '&' } else { '#' };
    format!("{url}{sign}{PAGE_KEY}{}.{}", place.port, place.token)
}

/// Opens a page so that it can be inspected.
pub fn open(url: &str, browse: bool) -> Result<String, String> {
    let url = if url.contains("://") {
        url.to_owned()
    } else {
        format!("http://{url}")
    };
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("Give the address of a page, such as http://localhost:8080".into());
    }
    let mut place = bridge()?;
    let dir = std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().into_owned());
    if place.dir != dir {
        place.dir = dir;
        write_place(&place)?;
    }
    let link = with_place(&url, &place);
    if !browse {
        return Ok(format!(
            "{link}\nOpen this in a browser on this computer. Then `sagui-inspect apps` lists the page.\n"
        ));
    }
    let known: HashSet<u32> = apps().iter().map(|c| c.pid).collect();
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new(if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        })
    };
    command
        .arg(&link)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot open the browser: {e}. Try --no-open."))?;
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(150));
        if let Some(card) = apps().into_iter().find(|c| !known.contains(&c.pid)) {
            return Ok(format!("{} is running, pid {}\n", card.app, card.pid));
        }
    }
    Err(
        "The page did not connect within a minute. Is it a debug build of a sagui application \
         with the feature `inspect`? The console of the browser may say more."
            .into(),
    )
}

struct Bridge {
    token: String,
    port: u16,
    /// The numbers of the open pages, and since when there is none.
    pages: Mutex<(HashSet<u32>, Instant)>,
}

/// Waits for pages. Ends when there was none for a while.
pub fn serve() -> Result<(), String> {
    let old = read_place().filter(|p| p.token.len() == 48);
    // A page that is still open knows the old place.
    let listener = old
        .as_ref()
        .and_then(|p| TcpListener::bind((Ipv4Addr::LOCALHOST, p.port)).ok())
        .map_or_else(|| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)), Ok)
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = match &old {
        Some(old) => old.token.clone(),
        None => secret().map_err(|e| e.to_string())?,
    };
    write_place(&Place {
        port,
        token: token.clone(),
        dir: old.map_or(String::new(), |p| p.dir),
    })?;
    let bridge = Arc::new(Bridge {
        token,
        port,
        pages: Mutex::new((HashSet::new(), Instant::now())),
    });
    std::thread::spawn({
        let bridge = bridge.clone();
        move || {
            loop {
                std::thread::sleep(Duration::from_secs(60));
                let pages = bridge.pages.lock().unwrap();
                if pages.0.is_empty() && pages.1.elapsed() > REST {
                    std::process::exit(0);
                }
            }
        }
    });
    for stream in listener.incoming().flatten() {
        let bridge = bridge.clone();
        std::thread::spawn(move || {
            let _ = bridge.greet(stream);
        });
    }
    Ok(())
}

impl Bridge {
    /// Talks to one page until it is gone.
    fn greet(&self, stream: TcpStream) -> Option<()> {
        // Whoever does not know the token soon is not one of our pages.
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        stream.set_nodelay(true).ok()?;
        let config = || {
            WebSocketConfig::default()
                .max_message_size(Some(64 << 20))
                .max_frame_size(Some(64 << 20))
        };
        let other = stream.try_clone().ok()?;
        // A site that points a name of its own to this computer is turned away.
        let ours = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        #[allow(clippy::result_large_err)] // The type is that of the crate.
        let check = |ask: &Ask, answer: Response| {
            let host = ask.headers().get("host").and_then(|h| h.to_str().ok());
            if host.is_some_and(|h| ours.iter().any(|o| o == h)) {
                Ok(answer)
            } else {
                let mut no = ErrorResponse::new(None);
                *no.status_mut() = StatusCode::FORBIDDEN;
                Err(no)
            }
        };
        let mut page = tungstenite::accept_hdr_with_config(stream, check, Some(config())).ok()?;
        let Ok(Message::Text(text)) = page.read() else {
            return None;
        };
        let hello: Page = serde_json::from_str(text.as_str()).ok()?;
        if !same(&hello.token, &self.token) {
            let _ = page.close(None);
            return None;
        }
        if hello.version != VERSION {
            let _ = page.send(Message::text(format!(
                "this page speaks version {} and the inspector version {VERSION}. Install the \
                 sagui-inspector that matches the sagui of the page.",
                hello.version
            )));
            let _ = page.close(None);
            return None;
        }
        if hello.app.is_empty() {
            let _ = page.send(Message::text("here"));
            return None;
        }
        page.get_ref().set_read_timeout(None).ok()?;
        let number = self.enter();
        let dir = read_place().map_or(String::new(), |p| p.dir);
        if let Ok((jobs, open)) = listen(&hello.app, number, dir, || {}) {
            let writer = WebSocket::from_raw_socket(other, Role::Server, Some(config()));
            carry(page, writer, jobs, open, number);
        }
        self.leave(number);
        Some(())
    }

    /// A number for a page. Odd ones are never those of a process on Windows, and one that
    /// is taken by an application elsewhere is left out.
    fn enter(&self) -> u32 {
        let mut pages = self.pages.lock().unwrap();
        let taken: HashSet<u32> = apps().iter().map(|c| c.pid).collect();
        let number = (1..)
            .step_by(2)
            .find(|n| !pages.0.contains(n) && !taken.contains(n))
            .unwrap_or(1);
        pages.0.insert(number);
        number
    }

    fn leave(&self, number: u32) {
        let mut pages = self.pages.lock().unwrap();
        pages.0.remove(&number);
        pages.1 = Instant::now();
    }
}

type Waiting = Arc<Mutex<HashMap<u64, Box<dyn FnOnce(Reply) + Send>>>>;

/// Carries requests to the page and its answers back, until it is closed.
fn carry(
    mut page: WebSocket<TcpStream>,
    mut writer: WebSocket<TcpStream>,
    jobs: Receiver<Job>,
    open: Open,
    number: u32,
) {
    let waiting: Waiting = Arc::default();
    let over = Arc::new(AtomicBool::new(false));
    let sender = std::thread::spawn({
        let (waiting, over) = (waiting.clone(), over.clone());
        move || {
            let mut next = 0;
            loop {
                let job = match jobs.recv_timeout(Duration::from_secs(1)) {
                    Ok(job) => job,
                    Err(RecvTimeoutError::Timeout) if !over.load(Ordering::Relaxed) => continue,
                    Err(_) => return,
                };
                next += 1;
                // Several inspectors count their requests alike.
                let request = Request {
                    id: next,
                    ..job.request
                };
                waiting.lock().unwrap().insert(next, job.answer);
                let sent = serde_json::to_string(&request)
                    .is_ok_and(|text| writer.send(Message::text(text)).is_ok());
                if !sent || over.load(Ordering::Relaxed) {
                    waiting.lock().unwrap().clear();
                    return;
                }
            }
        }
    });
    while let Ok(message) = page.read() {
        let Message::Text(text) = message else {
            continue;
        };
        let Ok(mut answer) = serde_json::from_str::<Answer>(text.as_str()) else {
            break;
        };
        if let Reply::Status(status) = &mut answer.reply {
            status.pid = number;
        }
        let asked = waiting.lock().unwrap().remove(&answer.id);
        if let Some(asked) = asked {
            asked(answer.reply);
        }
    }
    over.store(true, Ordering::Relaxed);
    // First off the list, then whoever still waits hears that the page is gone.
    drop(open);
    waiting.lock().unwrap().clear();
    let _ = sender.join();
}

#[cfg(test)]
mod tests {
    use super::*;
    use sagui_inspect::protocol::{Op, Status};

    fn place(bridge: &Bridge) -> Place {
        Place {
            port: bridge.port,
            token: bridge.token.clone(),
            dir: String::new(),
        }
    }

    fn start() -> Arc<Bridge> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let bridge = Arc::new(Bridge {
            token: secret().unwrap(),
            port: listener.local_addr().unwrap().port(),
            pages: Mutex::new((HashSet::new(), Instant::now())),
        });
        let inner = bridge.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let bridge = inner.clone();
                std::thread::spawn(move || bridge.greet(stream));
            }
        });
        bridge
    }

    fn page(bridge: &Bridge, host: &str, hello: &Page) -> Option<WebSocket<TcpStream>> {
        let stream = TcpStream::connect(("127.0.0.1", bridge.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let (mut socket, _) = tungstenite::client(format!("ws://{host}/"), stream).ok()?;
        socket
            .send(Message::text(serde_json::to_string(hello).unwrap()))
            .unwrap();
        Some(socket)
    }

    #[test]
    fn the_address_keeps_what_it_has() {
        let place = Place {
            port: 80,
            token: "t".into(),
            dir: String::new(),
        };
        assert_eq!(
            with_place("http://a/", &place),
            "http://a/#sagui-inspect=80.t"
        );
        assert_eq!(
            with_place("http://a/#b=c", &place),
            "http://a/#b=c&sagui-inspect=80.t"
        );
    }

    #[test]
    fn only_a_page_with_the_token_is_listed() {
        let bridge = start();
        let here = format!("127.0.0.1:{}", bridge.port);
        let hello = |token: &str, version| Page {
            token: token.into(),
            version,
            app: "bridge test page".into(),
        };
        let listed = || apps().into_iter().find(|c| c.app == "bridge test page");
        assert!(alive(&place(&bridge)));
        let mut wrong = place(&bridge);
        wrong.token = "0".repeat(48);
        assert!(!alive(&wrong));
        // A name that leads to this computer is not this computer.
        let foreign = format!("evil.example:{}", bridge.port);
        assert!(page(&bridge, &foreign, &hello(&bridge.token, VERSION)).is_none());
        let mut stranger = page(&bridge, &here, &hello(&"0".repeat(48), VERSION)).unwrap();
        assert!(!matches!(stranger.read(), Ok(Message::Text(_))));
        let mut old = page(&bridge, &here, &hello(&bridge.token, VERSION + 1)).unwrap();
        assert!(
            matches!(old.read(), Ok(Message::Text(t)) if t.as_str().contains("Install the sagui-inspector"))
        );
        assert!(listed().is_none());

        let mut good = page(&bridge, &here, &hello(&bridge.token, VERSION)).unwrap();
        let until = Instant::now() + Duration::from_secs(3);
        let card = loop {
            if let Some(card) = listed() {
                break card;
            }
            assert!(Instant::now() < until, "the page is not listed");
            std::thread::sleep(Duration::from_millis(20));
        };
        let inspector = std::thread::spawn(move || {
            let mut client = sagui_inspect::client::Client::connect(&card).unwrap();
            let status = client.ask(None, Op::Status);
            // This one is not answered: the page closes instead.
            let started = Instant::now();
            let lost = client.ask(None, Op::Problems);
            (card.pid, status, lost, started.elapsed())
        });
        for _ in 0..2 {
            let Ok(Message::Text(text)) = good.read() else {
                panic!("no request");
            };
            let request: Request = serde_json::from_str(text.as_str()).unwrap();
            let answer = Answer {
                id: request.id,
                reply: Reply::Status(Status::default()),
            };
            good.send(Message::text(serde_json::to_string(&answer).unwrap()))
                .unwrap();
        }
        assert!(matches!(good.read(), Ok(Message::Text(_))));
        drop(good);
        let (pid, status, lost, took) = inspector.join().unwrap();
        assert!(matches!(status, Ok(Reply::Status(s)) if s.pid == pid));
        assert!(lost.is_err());
        assert!(
            took < Duration::from_secs(5),
            "waited {took:?} for a closed page"
        );
        assert!(listed().is_none(), "a closed page is still listed");
    }
}
