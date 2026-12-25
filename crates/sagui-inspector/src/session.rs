//! What the command line, the MCP server and the window all do with an application.

use sagui_inspect::client::{Client, apps};
use sagui_inspect::protocol::{
    Action, Card, Item, Op, Performance, Picture, Problem, Reply, Status,
};
use std::time::{Duration, Instant};

/// Which application to talk to.
#[derive(Debug, Clone, Default)]
pub struct Pick {
    pub pid: Option<u32>,
    pub app: Option<String>,
}

impl Pick {
    pub fn card(&self) -> Result<Card, String> {
        let all = apps();
        let mut found: Vec<Card> = all
            .iter()
            .filter(|c| self.pid.is_none_or(|p| p == c.pid))
            .filter(|c| {
                self.app
                    .as_ref()
                    .is_none_or(|a| c.app.eq_ignore_ascii_case(a) || *a == c.pid.to_string())
            })
            .cloned()
            .collect();
        if found.is_empty()
            && let Some(card) = self.app.as_deref().and_then(crate::android::again)
        {
            return Ok(card);
        }
        if found.is_empty() {
            return Err(if all.is_empty() {
                "No sagui application is running that can be inspected. It needs the feature \
                 `inspect` of sagui and a debug build: `cargo run --features sagui/inspect`."
                    .into()
            } else {
                format!(
                    "{} is not running. Running: {}.",
                    match (&self.app, self.pid) {
                        (Some(app), _) => app.clone(),
                        (None, Some(pid)) => format!("pid {pid}"),
                        (None, None) => "The application".into(),
                    },
                    names(&all)
                )
            });
        }
        if found.len() > 1 && self.pid.is_none() && self.app.is_none() {
            return Err(format!(
                "Several applications are running: {}. Choose with --app or --pid.",
                names(&all)
            ));
        }
        Ok(found.remove(0))
    }

    pub fn open(&self) -> Result<Session, String> {
        Ok(Session {
            client: Client::connect(&self.card()?)?,
            window: None,
        })
    }
}

fn names(cards: &[Card]) -> String {
    cards
        .iter()
        .map(|c| format!("{} (pid {})", c.app, c.pid))
        .collect::<Vec<_>>()
        .join(", ")
}

pub struct Session {
    pub client: Client,
    pub window: Option<usize>,
}

fn odd<T>(reply: Reply) -> Result<T, String> {
    Err(format!(
        "The application gave an unexpected answer: {reply:?}"
    ))
}

impl Session {
    pub fn ask(&mut self, op: Op) -> Result<Reply, String> {
        self.client.ask(self.window, op)
    }

    pub fn status(&mut self) -> Result<Status, String> {
        match self.ask(Op::Status)? {
            Reply::Status(status) => Ok(status),
            other => odd(other),
        }
    }

    pub fn tree(&mut self, under: Option<String>, full: bool) -> Result<Vec<Item>, String> {
        match self.ask(Op::Tree { under, full })? {
            Reply::Tree { items } => Ok(items),
            other => odd(other),
        }
    }

    pub fn problems(&mut self) -> Result<Vec<Problem>, String> {
        match self.ask(Op::Problems)? {
            Reply::Problems { problems } => Ok(problems),
            other => odd(other),
        }
    }

    pub fn performance(&mut self) -> Result<Performance, String> {
        match self.ask(Op::Performance)? {
            Reply::Performance(p) => Ok(p),
            other => odd(other),
        }
    }

    pub fn picture(&mut self, target: Option<String>, mark: bool) -> Result<Picture, String> {
        match self.ask(Op::Shot { target, mark })? {
            Reply::Picture(p) => Ok(p),
            other => odd(other),
        }
    }

    /// Acts, gives the application a moment, and says what is different then.
    pub fn act(&mut self, target: Option<String>, action: Action) -> Result<Vec<String>, String> {
        let mut last = match self.ask(Op::Act { target, action })? {
            Reply::Changes { changes } => changes,
            other => return odd(other),
        };
        // Work in the background, transitions and debounced input arrive a little later.
        let until = Instant::now() + Duration::from_millis(1200);
        let mut calm = 0;
        while calm < 3 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(70));
            let Ok(Reply::Changes { changes }) = self.ask(Op::Changes) else {
                return Ok(vec!["The application or its window has closed.".into()]);
            };
            calm = if changes == last { calm + 1 } else { 0 };
            last = changes;
        }
        Ok(last)
    }

    pub fn wait(&mut self, text: &str, gone: bool, seconds: f64) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        loop {
            let there = self
                .tree(None, false)?
                .iter()
                .any(|i| i.line().contains(text));
            if there != gone {
                return Ok(());
            }
            if Instant::now() > until {
                return Err(format!(
                    "{text:?} {} after {seconds} seconds.",
                    if gone {
                        "is still there"
                    } else {
                        "did not appear"
                    }
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Changes the size of the real window and waits until it has it.
    pub fn resize(&mut self, width: f64, height: f64) -> Result<(f64, f64), String> {
        self.ask(Op::Resize { width, height })?;
        let index = self.window.unwrap_or(0);
        let until = Instant::now() + Duration::from_millis(1500);
        let mut got = (0.0, 0.0);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
            let status = self.status()?;
            let w = status.windows.get(index).ok_or("The window is gone.")?;
            got = (w.width, w.height);
            if (w.width - width).abs() < 1.5 && (w.height - height).abs() < 1.5 {
                std::thread::sleep(Duration::from_millis(60));
                break;
            }
        }
        Ok(got)
    }
}

/// The tree as text: two spaces for each level, ids at the end of the line.
pub fn tree_text(items: &[Item], sources: bool) -> String {
    let mut out = String::new();
    for i in items {
        out += &"  ".repeat(i.depth);
        out += &i.line();
        out += &format!("  {}", i.id);
        if sources && let Some(source) = &i.source {
            out += &format!("  {source}");
        }
        out.push('\n');
    }
    out
}

pub fn problems_text(problems: &[Problem]) -> String {
    if problems.is_empty() {
        return "No problems found.\n".into();
    }
    let mut out = format!(
        "{} problem{}\n",
        problems.len(),
        if problems.len() == 1 { "" } else { "s" }
    );
    // One mistake often shows in many places.
    let mut fixes: Vec<&str> = Vec::new();
    for p in problems {
        out += &format!("- {} {}  {}", p.widget, p.what, p.target);
        if let Some(source) = &p.source {
            out += &format!("  {source}");
        }
        out.push('\n');
        if !fixes.contains(&p.fix.as_str()) {
            fixes.push(&p.fix);
            out += &format!("  try: {}\n", p.fix);
        }
    }
    out
}

pub fn changes_text(changes: &[String]) -> String {
    if changes.is_empty() {
        "Nothing changed on screen.\n".into()
    } else {
        changes.iter().map(|c| format!("{c}\n")).collect()
    }
}

/// Light and dark at a small, the present and a large size, in one picture. The window
/// is back as it was afterwards. With what is on it, in words: a size that the window does
/// not take, as on a phone, is left out.
pub fn sheet(
    session: &mut Session,
    small: Option<(f64, f64)>,
    large: Option<(f64, f64)>,
) -> Result<(Vec<u8>, String), String> {
    let status = session.status()?;
    let index = session.window.unwrap_or(0);
    let now = status
        .windows
        .get(index)
        .cloned()
        .ok_or("There is no window.")?;
    let small = small.unwrap_or(((now.width * 0.6).max(320.0), (now.height * 0.7).max(320.0)));
    let large = large.unwrap_or((now.width * 1.4, now.height * 1.2));
    let mut shots: Vec<Vec<(usize, usize, Vec<u8>)>> = Vec::new();
    let mut sizes: Vec<String> = Vec::new();
    let made = (|| {
        for (width, height) in [small, (now.width, now.height), large] {
            let got = session.resize(width, height)?;
            let size = format!("{:.0}x{:.0}", got.0, got.1);
            if sizes.contains(&size) {
                continue;
            }
            sizes.push(size);
            let mut row = Vec::new();
            for dark in [false, true] {
                session.ask(Op::Theme {
                    dark: Some(dark),
                    keep: false,
                })?;
                std::thread::sleep(Duration::from_millis(80));
                row.push(decode(&session.picture(None, false)?.bytes()?)?);
            }
            shots.push(row);
        }
        Ok::<(), String>(())
    })();
    session.ask(Op::Theme {
        dark: None,
        keep: false,
    })?;
    if now.maximized {
        session.ask(Op::Maximize)?;
    } else {
        session.resize(now.width, now.height)?;
    }
    made?;
    let gap = 12;
    let width = shots
        .iter()
        .map(|r| r.iter().map(|s| s.0 + gap).sum::<usize>())
        .max()
        .unwrap_or(0)
        + gap;
    let height = shots
        .iter()
        .map(|r| r.iter().map(|s| s.1).max().unwrap_or(0) + gap)
        .sum::<usize>()
        + gap;
    if width.saturating_mul(height) > 100_000_000 {
        return Err("The pictures are too large for one sheet.".into());
    }
    let mut data = vec![0x88u8; width * height * 4];
    let mut y = gap;
    for row in &shots {
        let mut x = gap;
        for (w, h, pixels) in row {
            for line in 0..*h {
                let to = ((y + line) * width + x) * 4;
                data[to..to + w * 4].copy_from_slice(&pixels[line * w * 4..(line + 1) * w * 4]);
            }
            x += w + gap;
        }
        y += row.iter().map(|s| s.1).max().unwrap_or(0) + gap;
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&data).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    let mut says = format!("{} in light and dark", sizes.join(", "));
    if sizes.len() == 1 {
        says += ". The window does not take another size";
    }
    Ok((out, says))
}

fn decode(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .map_err(|e| e.to_string())?;
    let mut data = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("The picture is too large.")?
    ];
    let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    data.truncate(info.buffer_size());
    Ok((info.width as usize, info.height as usize, data))
}
