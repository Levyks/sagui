//! The side of the inspector.

use crate::limits;
use crate::protocol::{Answer, Card, Op, Reply, Request, VERSION, cards_dir};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

/// A connection to one application.
pub struct Client {
    pub card: Card,
    lines: BufReader<TcpStream>,
    out: TcpStream,
    next: u64,
    /// Closed last.
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    _forward: Option<crate::adb::Forward>,
}

/// Applications that can be inspected, the newest first. Cards of applications that
/// ended without removing them are deleted.
pub fn apps() -> Vec<Card> {
    let mut cards = Vec::new();
    let mut devices: HashMap<String, Vec<u32>> = HashMap::new();
    for entry in std::fs::read_dir(cards_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let card = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Card>(&text).ok());
        let Some(card) = card else { continue };
        let there = match &card.device {
            Some(device) => devices
                .entry(device.serial.clone())
                .or_insert_with(|| on_device(&device.serial))
                .contains(&device.pid),
            None => {
                let at = SocketAddr::from((Ipv4Addr::LOCALHOST, card.port));
                TcpStream::connect_timeout(&at, Duration::from_millis(300)).is_ok()
            }
        };
        if there {
            cards.push(card);
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
    cards.sort_by_key(|c| std::cmp::Reverse((c.started, c.pid)));
    cards
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn on_device(serial: &str) -> Vec<u32> {
    crate::adb::listening(serial).unwrap_or_default()
}
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
fn on_device(_: &str) -> Vec<u32> {
    Vec::new()
}

impl Client {
    pub fn connect(card: &Card) -> Result<Self, String> {
        Self::connect_to(card, false)
    }

    /// With `look`, the application refuses whatever would change something.
    pub fn connect_to(card: &Card, look: bool) -> Result<Self, String> {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        let forward = card
            .device
            .as_ref()
            .map(|d| crate::adb::Forward::open(&d.serial, d.pid))
            .transpose()?;
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        let port = forward.as_ref().map_or(card.port, |f| f.port);
        #[cfg(any(target_arch = "wasm32", target_os = "android"))]
        let port = card.port;
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let out = TcpStream::connect_timeout(&at, Duration::from_secs(2))
            .map_err(|_| format!("{} is no longer running.", card.app))?;
        let _ = out.set_nodelay(true);
        let _ = out.set_read_timeout(Some(Duration::from_secs(25)));
        let lines = BufReader::new(out.try_clone().map_err(|e| e.to_string())?);
        let mut client = Self {
            card: card.clone(),
            lines,
            out,
            next: 0,
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            _forward: forward,
        };
        client.ask(
            None,
            Op::Hello {
                token: card.token.clone(),
                version: VERSION,
                look,
            },
        )?;
        Ok(client)
    }

    /// Sends one request and waits for its answer. An error reply is an `Err`.
    pub fn ask(&mut self, window: Option<usize>, op: Op) -> Result<Reply, String> {
        self.next += 1;
        let request = Request {
            id: self.next,
            window,
            from: 0,
            op,
        };
        let mut line = serde_json::to_string(&request).map_err(|e| e.to_string())?;
        line.push('\n');
        let gone = |_| format!("The connection to {} is gone.", self.card.app);
        self.out.write_all(line.as_bytes()).map_err(gone)?;
        loop {
            let mut line = String::new();
            let read = (&mut self.lines).take(limits::ANSWER).read_line(&mut line);
            if read.is_err() || !line.ends_with('\n') {
                return Err(format!("The connection to {} is gone.", self.card.app));
            }
            let mut answer: Answer = serde_json::from_str(&line).map_err(|e| e.to_string())?;
            limits::cut(&mut answer.reply);
            if answer.id == request.id {
                return match answer.reply {
                    Reply::Error { message } => Err(message),
                    // A page or a device does not know the number it has here.
                    Reply::Status(mut status) => {
                        status.pid = self.card.pid;
                        Ok(Reply::Status(status))
                    }
                    reply => Ok(reply),
                };
            }
        }
    }
}
