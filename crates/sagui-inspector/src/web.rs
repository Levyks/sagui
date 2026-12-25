//! Pages in a browser. They cannot listen for inspectors, so a bridge does it for them: it
//! waits for pages on this computer, and lists each as an application like any other.
//!
//! The bridge is this program too. It is started when the first page is opened, and ends
//! when there was no page for a while.

use sagui_inspect::client::apps;
use sagui_inspect::job::Job;
use sagui_inspect::limits::clean;
use sagui_inspect::listen::{
    Door, GREETING_TIME, Open, Place, Stream, Timed, free_number, listen, same, secret,
    write_private,
};
use sagui_inspect::proof::{next_key, prove};
use sagui_inspect::protocol::{
    Answer, BridgeProof, PAGE_KEY, PageHello, PageProof, Reply, Request, VERSION, WELCOME,
    cards_dir,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tungstenite::handshake::server::{ErrorResponse, Request as Ask, Response};
use tungstenite::http::StatusCode;
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

/// Without a page for so long, the bridge ends.
const REST: Duration = Duration::from_secs(30 * 60);

/// A link works for so long, and once.
const LINK: Duration = Duration::from_secs(10 * 60);

/// Where the bridge listens, for this program alone. The bridge makes a new token each
/// time it starts.
#[derive(Clone, Serialize, Deserialize)]
struct Address {
    port: u16,
    token: String,
    /// Where the last page was opened from, for its source lines.
    dir: String,
}

fn address_file() -> PathBuf {
    cards_dir().join("web")
}

fn read_address() -> Option<Address> {
    serde_json::from_str(&std::fs::read_to_string(address_file()).ok()?).ok()
}

fn write_address(address: &Address) -> Result<(), String> {
    let text = serde_json::to_string(address).map_err(|e| e.to_string())?;
    write_private(&address_file(), &text).map_err(|e| e.to_string())
}

/// The name of the token itself, for asking the bridge if it is there.
const CONTROL: &str = "control";

/// Shows a bridge that we know `key`, once it has shown the same.
fn greet_bridge(
    socket: &mut WebSocket<TcpStream>,
    name: &str,
    key: &str,
    app: &str,
) -> Option<(String, String)> {
    let nonce = secret().ok()?;
    let hello = PageHello {
        version: VERSION,
        key: name.to_owned(),
        nonce: nonce.clone(),
    };
    let text = |m: Result<Message, tungstenite::Error>| match m {
        Ok(Message::Text(text)) => Some(text.as_str().to_owned()),
        _ => None,
    };
    socket
        .send(Message::text(serde_json::to_string(&hello).ok()?))
        .ok()?;
    let bridge: BridgeProof = serde_json::from_str(&text(socket.read())?).ok()?;
    // Whatever else listens there cannot know this.
    if !same(
        &bridge.proof,
        &prove(key, &["bridge", &nonce, &bridge.nonce]),
    ) {
        return None;
    }
    let mine = PageProof {
        proof: prove(key, &["page", &nonce, &bridge.nonce]),
        app: app.to_owned(),
    };
    socket
        .send(Message::text(serde_json::to_string(&mine).ok()?))
        .ok()?;
    (text(socket.read())? == WELCOME).then(|| next_key(key, &nonce, &bridge.nonce))
}

/// Whether our bridge listens there, and not some other program.
fn alive(address: &Address) -> bool {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, address.port));
    let Ok(stream) = TcpStream::connect_timeout(&at, Duration::from_millis(500)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let url = format!("ws://127.0.0.1:{}/", address.port);
    tungstenite::client(url, stream).is_ok_and(|(mut socket, _)| {
        greet_bridge(&mut socket, CONTROL, &address.token, "").is_some()
    })
}

/// The bridge, started if there is none.
fn bridge() -> Result<Address, String> {
    if let Some(address) = read_address().filter(alive) {
        return Ok(address);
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
        if let Some(address) = read_address().filter(alive) {
            return Ok(address);
        }
    }
    Err("The bridge for pages does not start.".into())
}

/// Scheme, host and port as a browser says them: `http://localhost:8080`.
fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let host = rest.split(['/', '?', '#']).next()?;
    // Without a name and password.
    let host = host.rsplit('@').next()?.to_ascii_lowercase();
    let usual = if scheme == "https" { ":443" } else { ":80" };
    let host = host.strip_suffix(usual).unwrap_or(&host);
    (!host.is_empty()).then(|| format!("{scheme}://{host}"))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The key of a link: only this program and the bridge can make it, for one page of one
/// site, and its name says how old it is.
fn link_key(token: &str, name: &str, origin: &str) -> String {
    prove(token, &["link", name, origin])
}

/// The address with the way to the bridge behind the `#`.
fn with_key(url: &str, address: &Address) -> Result<String, String> {
    let origin = origin(url).ok_or("This address names no computer.")?;
    let word = secret().map_err(|e| e.to_string())?;
    let name = format!("{}-{}", now(), &word[..16]);
    let key = link_key(&address.token, &name, &origin);
    let sign = if url.contains('#') { '&' } else { '#' };
    Ok(format!(
        "{url}{sign}{PAGE_KEY}{}.{name}.{key}",
        address.port
    ))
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
    let mut address = bridge()?;
    let dir = std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().into_owned());
    if address.dir != dir {
        address.dir = dir;
        write_address(&address)?;
    }
    let link = with_key(&url, &address)?;
    if !browse {
        return Ok(format!(
            "{link}\nOpen this in a browser on this computer within ten minutes. It works once. Then \
             `sagui-inspect apps` lists the page.\n"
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
         with the feature `inspect`, and does this address not lead to another one? The console \
         of the browser may say more."
            .into(),
    )
}

struct Bridge {
    token: String,
    port: u16,
    door: Arc<Door>,
    /// Names of links that were used, which do not work again.
    used: Mutex<HashSet<String>>,
    /// Keys of pages that were connected, by name, with their site: they come back when
    /// they are loaded again.
    keys: Mutex<HashMap<String, (String, String)>>,
    /// The numbers of the open pages, and since when there is none.
    pages: Mutex<(HashSet<u32>, Instant)>,
}

impl Bridge {
    fn new(port: u16) -> std::io::Result<Self> {
        Ok(Self {
            token: secret()?,
            port,
            door: Arc::default(),
            used: Mutex::default(),
            keys: Mutex::default(),
            pages: Mutex::new((HashSet::new(), Instant::now())),
        })
    }
}

/// Waits for pages. Ends when there was none for a while.
pub fn serve() -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let bridge = Arc::new(Bridge::new(port).map_err(|e| e.to_string())?);
    write_address(&Address {
        port,
        token: bridge.token.clone(),
        dir: read_address().map_or(String::new(), |a| a.dir),
    })?;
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
    bridge.wait(&listener);
    Ok(())
}

impl Bridge {
    fn wait(self: &Arc<Self>, listener: &TcpListener) {
        for stream in listener.incoming().flatten() {
            let Ok(close) = stream.closer() else {
                continue;
            };
            let place = self.door.enter(close);
            let bridge = self.clone();
            std::thread::spawn(move || {
                let _ = bridge.greet(stream, place);
            });
        }
    }

    /// The key of that name, if a page of `origin` may use it.
    fn key(&self, name: &str, origin: Option<&str>) -> Option<String> {
        if name == CONTROL {
            // A page always says where it is from.
            return origin.is_none().then(|| self.token.clone());
        }
        let origin = origin?;
        if let Some((key, site)) = self.keys.lock().unwrap().get(name) {
            return (site == origin).then(|| key.clone());
        }
        let made: u64 = name.split('-').next()?.parse().ok()?;
        let fresh = now().saturating_sub(made) <= LINK.as_secs() && made <= now() + 5;
        (fresh && name.len() < 64 && !self.used.lock().unwrap().contains(name))
            .then(|| link_key(&self.token, name, origin))
    }

    /// Talks to one page until it is gone.
    fn greet(&self, stream: TcpStream, mut place: Place) -> Option<()> {
        stream.set_nodelay(true).ok()?;
        let other = stream.try_clone().ok()?;
        // Until it has shown who it is, a page has little time and may say little.
        let stream = Timed {
            stream,
            until: Some(Instant::now() + GREETING_TIME),
        };
        let small = WebSocketConfig::default()
            .read_buffer_size(4096)
            .max_message_size(Some(1024))
            .max_frame_size(Some(1024));
        // A site that points a name of its own to this computer is turned away.
        let ours = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        let mut origin = None;
        #[allow(clippy::result_large_err)] // The type is that of the crate.
        let check = |ask: &Ask, answer: Response| {
            let header = |name| ask.headers().get(name).and_then(|h| h.to_str().ok());
            origin = header("origin").map(str::to_owned);
            if header("host").is_some_and(|h| ours.iter().any(|o| o == h)) {
                Ok(answer)
            } else {
                let mut no = ErrorResponse::new(None);
                *no.status_mut() = StatusCode::FORBIDDEN;
                Err(no)
            }
        };
        let mut page = tungstenite::accept_hdr_with_config(stream, check, Some(small)).ok()?;
        let hello: PageHello = said(&mut page)?;
        if hello.version != VERSION {
            let _ = page.send(Message::text(format!(
                "this page speaks version {} and the inspector version {VERSION}. Install the \
                 sagui-inspector that matches the sagui of the page.",
                hello.version
            )));
            let _ = page.close(None);
            return None;
        }
        let key = self.key(&hello.key, origin.as_deref())?;
        let nonce = secret().ok()?;
        let mine = BridgeProof {
            proof: prove(&key, &["bridge", &hello.nonce, &nonce]),
            nonce: nonce.clone(),
        };
        page.send(Message::text(serde_json::to_string(&mine).ok()?))
            .ok()?;
        let proof: PageProof = said(&mut page)?;
        if !same(&proof.proof, &prove(&key, &["page", &hello.nonce, &nonce])) {
            return None;
        }
        if hello.key != CONTROL && !self.renew(&hello, &nonce, &key, &origin?) {
            return None;
        }
        if !place.is_known() {
            return None;
        }
        page.send(Message::text(WELCOME)).ok()?;
        if hello.key == CONTROL {
            return None;
        }
        page.get_mut().until = None;
        page.get_ref().stream.set_read_timeout(None).ok()?;
        let large = |config: &mut WebSocketConfig| {
            config.max_message_size = Some(LONGEST);
            config.max_frame_size = Some(LONGEST);
        };
        page.set_config(large);
        let number = self.enter()?;
        let dir = read_address().map_or(String::new(), |a| a.dir);
        let app = tidy_name(&proof.app);
        if let Ok((jobs, open)) = listen(&app, number, dir, || {}) {
            let writer = WebSocket::from_raw_socket(other, Role::Server, None);
            carry(page, writer, jobs, open, number);
        }
        self.leave(number);
        Some(())
    }

    /// Uses up a link, and remembers the key that the page has from now on. `false` if
    /// somebody else was faster with the same link.
    fn renew(&self, hello: &PageHello, nonce: &str, key: &str, origin: &str) -> bool {
        let mut keys = self.keys.lock().unwrap();
        // The page does not say if it got our welcome, so its old key goes on working.
        if !keys.contains_key(&hello.key) {
            let mut used = self.used.lock().unwrap();
            let old = now().saturating_sub(LINK.as_secs());
            used.retain(|name| {
                let made = name.split('-').next().and_then(|t| t.parse::<u64>().ok());
                made.is_some_and(|t| t >= old)
            });
            if !used.insert(hello.key.clone()) {
                return false;
            }
        }
        if keys.len() > 200 {
            keys.clear();
        }
        let (name, next) = next_key(key, &hello.nonce, nonce);
        keys.insert(name, (next, origin.to_owned()));
        true
    }

    fn enter(&self) -> Option<u32> {
        let number = free_number().ok()?;
        self.pages.lock().unwrap().0.insert(number);
        Some(number)
    }

    fn leave(&self, number: u32) {
        let mut pages = self.pages.lock().unwrap();
        pages.0.remove(&number);
        pages.1 = Instant::now();
    }
}

/// A picture of a large window is the longest answer.
const LONGEST: usize = 48 << 20;

fn said<T: serde::de::DeserializeOwned>(page: &mut WebSocket<Timed<TcpStream>>) -> Option<T> {
    match page.read() {
        Ok(Message::Text(text)) => serde_json::from_str(text.as_str()).ok(),
        _ => None,
    }
}

/// A title as the name of an application in a list.
fn tidy_name(title: &str) -> String {
    let mut name = title.to_owned();
    clean(&mut name, 60);
    let name = name.trim();
    if name.is_empty() { "page" } else { name }.to_owned()
}

type Waiting = Arc<Mutex<HashMap<u64, Box<dyn FnOnce(Reply) + Send>>>>;

/// Carries requests to the page and its answers back, until it is closed.
fn carry(
    mut page: WebSocket<Timed<TcpStream>>,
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
    use tungstenite::client::IntoClientRequest;

    const SITE: &str = "http://localhost:8080";

    fn start() -> (Arc<Bridge>, Address) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let bridge = Arc::new(Bridge::new(port).unwrap());
        let address = Address {
            port,
            token: bridge.token.clone(),
            dir: String::new(),
        };
        let inner = bridge.clone();
        std::thread::spawn(move || inner.wait(&listener));
        (bridge, address)
    }

    /// Opens the connection as a browser does for a page of `site`.
    fn page(port: u16, host: &str, site: Option<&str>) -> Option<WebSocket<TcpStream>> {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(6)))
            .unwrap();
        let mut request = format!("ws://{host}/").into_client_request().unwrap();
        if let Some(site) = site {
            request
                .headers_mut()
                .insert("origin", site.parse().unwrap());
        }
        Some(tungstenite::client(request, stream).ok()?.0)
    }

    /// Name and key out of a link.
    fn link(address: &Address) -> (String, String) {
        let link = with_key(&format!("{SITE}/#a=b"), address).unwrap();
        let (url, place) = link.split_once("&sagui-inspect=").unwrap();
        assert_eq!(url, "http://localhost:8080/#a=b");
        assert!(!link.contains(&address.token));
        let mut parts = place.split('.').skip(1).map(str::to_owned);
        (parts.next().unwrap(), parts.next().unwrap())
    }

    #[test]
    fn an_origin_is_what_a_browser_says() {
        sagui_inspect::protocol::keep_cards_in(std::env::temp_dir().join("sagui-inspect-tests"));
        assert_eq!(
            origin("http://LocalHost:80/a?b#c").unwrap(),
            "http://localhost"
        );
        assert_eq!(origin("https://a.b:443").unwrap(), "https://a.b");
        assert_eq!(origin("https://a.b:80/").unwrap(), "https://a.b:80");
        assert_eq!(origin("http://[::1]:8080/x").unwrap(), "http://[::1]:8080");
        assert_eq!(origin("http://"), None);
    }

    /// Also when it answers with everything it was told.
    #[test]
    fn another_program_on_the_port_learns_nothing_and_is_not_trusted() {
        sagui_inspect::protocol::keep_cards_in(std::env::temp_dir().join("sagui-inspect-tests"));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = Address {
            port: listener.local_addr().unwrap().port(),
            token: secret().unwrap(),
            dir: String::new(),
        };
        let thief = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            let heard = socket.read().unwrap().to_string();
            let fake = BridgeProof {
                nonce: "0".repeat(48),
                proof: "0".repeat(64),
            };
            let _ = socket.send(Message::text(serde_json::to_string(&fake).unwrap()));
            (heard, socket.read().map(|m| m.to_string()))
        });
        assert!(!alive(&address));
        let (heard, then) = thief.join().unwrap();
        assert!(!heard.contains(&address.token));
        assert!(
            !then.is_ok_and(|m| m.contains("proof")),
            "it was given a proof"
        );
    }

    #[test]
    fn only_a_page_with_a_link_is_listed_and_a_link_works_once() {
        sagui_inspect::protocol::keep_cards_in(std::env::temp_dir().join("sagui-inspect-tests"));
        let (bridge, address) = start();
        let port = address.port;
        let here = format!("127.0.0.1:{port}");
        // Other tests may do the same at this moment.
        let title = format!("bridge test page {}", std::process::id());
        let listed = || apps().into_iter().find(|c| c.app == title);
        let try_with = |site: Option<&str>, name: &str, key: &str| {
            let mut socket = page(port, &here, site).unwrap();
            let next = greet_bridge(&mut socket, name, key, &title);
            next.map(|next| (socket, next))
        };
        assert!(alive(&address));
        // A name that leads to this computer is not this computer.
        assert!(page(port, &format!("evil.example:{port}"), Some(SITE)).is_none());
        // A page cannot act as our own program, even with the token.
        assert!(try_with(Some(SITE), CONTROL, &address.token).is_none());
        let (name, key) = link(&address);
        // Not with another key, from another site or from none, and that uses up nothing.
        assert!(try_with(Some(SITE), &name, &"0".repeat(64)).is_none());
        assert!(try_with(Some("http://evil.example"), &name, &key).is_none());
        assert!(try_with(None, &name, &key).is_none());
        let old = format!("{}-0123456789abcdef", now() - LINK.as_secs() - 9);
        let stale = link_key(&address.token, &old, SITE);
        assert!(try_with(Some(SITE), &old, &stale).is_none());
        assert!(listed().is_none());

        let (mut good, next) = try_with(Some(SITE), &name, &key).unwrap();
        assert!(
            try_with(Some(SITE), &name, &key).is_none(),
            "a link worked twice"
        );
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

        // Loaded again, the page has the key it made, which the bridge made as well.
        assert!(try_with(Some("http://evil.example"), &next.0, &next.1).is_none());
        assert!(try_with(Some(SITE), &next.0, &next.1).is_some());
        drop(bridge);
    }

    #[test]
    fn a_stranger_has_little_time_and_room() {
        sagui_inspect::protocol::keep_cards_in(std::env::temp_dir().join("sagui-inspect-tests"));
        let (_bridge, address) = start();
        let here = format!("127.0.0.1:{}", address.port);
        let mut loud = page(address.port, &here, Some(SITE)).unwrap();
        let _ = loud.send(Message::text("x".repeat(100_000)));
        assert!(loud.read().is_err());
        let started = Instant::now();
        let mut silent = page(address.port, &here, Some(SITE)).unwrap();
        assert!(silent.read().is_err());
        assert!(started.elapsed() < GREETING_TIME + Duration::from_secs(2));
        // However many there are, they do not keep out who has the key.
        let crowd: Vec<_> = (0..40)
            .map(|_| TcpStream::connect(("127.0.0.1", address.port)).unwrap())
            .collect();
        for _ in 0..5 {
            assert!(alive(&address));
        }
        drop(crowd);
    }
}
