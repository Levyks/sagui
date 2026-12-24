//! The side of the application: listens, and answers on the thread of its windows.

use crate::engine;
use crate::problems::{self, Pixels};
use crate::protocol::{
    self, Answer, Card, Item, Op, Picture, Reply, Request, Status, VERSION, WindowInfo,
};
use sagui_core::color::{Brush, Color};
use sagui_core::geometry::{Point, Rect};
use sagui_core::id::NodeId;
use sagui_core::render::{RenderCommand, RenderList};
use sagui_core::tree::UiTree;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::time::Duration;

/// A line longer than this is not a request.
const LONGEST: u64 = 4 << 20;

pub struct Job {
    request: Request,
    answer: SyncSender<Reply>,
}

/// Draws a window, with what should be drawn on top. The text says if that is not how
/// the window itself draws.
pub type Picturing<'a> =
    dyn FnMut(&mut UiTree, &[RenderCommand]) -> Option<(Pixels, Option<String>)> + 'a;

/// One window, as the host lends it for an answer.
pub struct Window<'a> {
    pub info: WindowInfo,
    pub tree: &'a mut UiTree,
    /// Draws the window as it is now, with what should be drawn on top. The text says
    /// if that is not how the window itself draws.
    pub picture: Box<Picturing<'a>>,
}

/// What the host has to do after an answer.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct After {
    /// Windows that got input.
    pub touched: Vec<usize>,
    pub redraw: bool,
    pub resize: Option<(usize, f64, f64)>,
    pub raise: Option<usize>,
}

/// Lives as long as the application can be inspected.
pub struct Connector {
    jobs: Receiver<Job>,
    card: PathBuf,
    name: String,
    /// Window and widget.
    selected: Option<(usize, NodeId)>,
    highlight: Option<(usize, NodeId)>,
    picking: bool,
    hovered: Option<(usize, NodeId)>,
    before: Vec<Item>,
    revision: u64,
}

impl Drop for Connector {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.card);
    }
}

impl Connector {
    /// Starts to listen. `wake` runs on another thread and must have the host call
    /// [`answer`](Self::answer) soon.
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut secret = [0u8; 24];
        getrandom::fill(&mut secret).map_err(|e| std::io::Error::other(e.to_string()))?;
        let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();
        let name = std::env::current_exe()
            .ok()
            .and_then(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "app".into());
        let card = Card {
            version: VERSION,
            app: name.clone(),
            pid: std::process::id(),
            port: listener.local_addr()?.port(),
            token: token.clone(),
            started: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            dir: std::env::current_dir()
                .map_or(String::new(), |d| d.to_string_lossy().into_owned()),
        };
        let path = write_card(&card)?;
        let (send, jobs) = channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        std::thread::Builder::new()
            .name("sagui-inspect".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (send, wake, token) = (send.clone(), wake.clone(), token.clone());
                    let _ = std::thread::Builder::new()
                        .name("sagui-inspect".into())
                        .spawn(move || serve(stream, &token, &send, &*wake));
                }
            })?;
        Ok(Self {
            jobs,
            card: path,
            name,
            selected: None,
            highlight: None,
            picking: false,
            hovered: None,
            before: Vec::new(),
            revision: 0,
        })
    }

    /// Counts a drawn frame.
    pub fn drew(&mut self) {
        self.revision += 1;
    }

    pub fn picking(&self) -> bool {
        self.picking
    }

    /// The pointer moved while picking. True if another widget is under it now.
    pub fn point_at(&mut self, window: usize, tree: &UiTree, at: Point) -> bool {
        let now = tree.node_at(at).map(|id| (window, id));
        std::mem::replace(&mut self.hovered, now) != now
    }

    /// The pointer was pressed while picking.
    pub fn take(&mut self) {
        self.selected = self.hovered.take().or(self.selected);
        self.stop_picking();
    }

    pub fn stop_picking(&mut self) {
        self.picking = false;
        self.hovered = None;
    }

    /// What to draw above a window: an outline of the widget in question.
    pub fn marks(&self, window: usize, tree: &UiTree) -> Vec<RenderCommand> {
        let of = |it: Option<(usize, NodeId)>| {
            it.filter(|(w, _)| *w == window)
                .and_then(|(_, id)| Some((id, tree.bounds(id)?)))
        };
        let Some((id, bounds)) = of(self.hovered).or_else(|| of(self.highlight)) else {
            return Vec::new();
        };
        let blue = Color {
            r: 0x1d,
            g: 0x7a,
            b: 0xff,
            a: 255,
        };
        let mut out = vec![
            RenderCommand::FillRect {
                rect: bounds,
                brush: Brush::Solid(blue.with_alpha(40)),
            },
            RenderCommand::StrokeRect {
                rect: bounds.inset(-0.5),
                brush: Brush::Solid(blue),
                width: 1.5,
            },
        ];
        let item = engine::outline(tree, Some(id), true).into_iter().next();
        let says = format!(
            "{}  {:.0} x {:.0}",
            item.map_or(String::new(), |i| if i.name.is_empty() {
                i.kind
            } else {
                format!(
                    "{} {:?}",
                    i.kind,
                    i.name.chars().take(30).collect::<String>()
                )
            }),
            bounds.width(),
            bounds.height()
        );
        let size = tree.measure_plain(&says, 12.0);
        let view = tree.viewport();
        let y = if bounds.y0 >= size.height + 6.0 {
            bounds.y0 - size.height - 6.0
        } else {
            bounds.y1.min(view.height - size.height - 6.0) + 2.0
        };
        let x = bounds.x0.min(view.width - size.width - 10.0).max(0.0);
        out.push(RenderCommand::FillRect {
            rect: Rect::new(x, y, x + size.width + 10.0, y + size.height + 4.0),
            brush: Brush::Solid(blue),
        });
        out.push(RenderCommand::DrawText {
            text: says,
            origin: Point::new(x + 5.0, y + 2.0),
            font_size: 12.0,
            font: Default::default(),
            color: Color {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            },
        });
        out
    }

    /// Answers what has come in.
    pub fn answer(&mut self, windows: &mut [Window<'_>]) -> After {
        let mut after = After::default();
        while let Ok(job) = self.jobs.try_recv() {
            let reply = self.reply(job.request, windows, &mut after);
            let _ = job.answer.send(reply);
        }
        after
    }

    fn reply(&mut self, request: Request, windows: &mut [Window<'_>], after: &mut After) -> Reply {
        let front = windows.iter().position(|w| w.info.focused).unwrap_or(0);
        let index = request.window.unwrap_or(front);
        let status = |me: &Self, windows: &[Window<'_>]| {
            let chosen = me.selected.filter(|(w, id)| {
                windows
                    .get(*w)
                    .is_some_and(|w| w.tree.bounds(*id).is_some())
            });
            Reply::Status(Status {
                app: me.name.clone(),
                pid: std::process::id(),
                revision: me.revision,
                selected: chosen.map(|(_, id)| engine::id_text(id)),
                selected_window: chosen.map_or(0, |(w, _)| w),
                picking: me.picking,
                windows: windows.iter().map(|w| w.info.clone()).collect(),
            })
        };
        if matches!(request.op, Op::Status | Op::Hello { .. }) {
            return status(self, windows);
        }
        let count = windows.len();
        let Some(window) = windows.get_mut(index) else {
            return error(format!(
                "There is no window {index}. The application has {count}."
            ));
        };
        let find = |tree: &UiTree, target: &Option<String>| -> Result<Option<NodeId>, String> {
            target
                .as_deref()
                .map(|t| engine::find(tree, t).map(|s| s.id))
                .transpose()
        };
        match request.op {
            Op::Hello { .. } | Op::Status => Reply::Done,
            Op::Tree { under, full } => {
                engine::settle(window.tree);
                match find(window.tree, &under) {
                    Ok(under) => Reply::Tree {
                        items: engine::outline(window.tree, under, full),
                    },
                    Err(message) => error(message),
                }
            }
            Op::Show { target } => {
                engine::settle(window.tree);
                match engine::details(window.tree, &target) {
                    Ok(details) => Reply::Details(Box::new(details)),
                    Err(message) => error(message),
                }
            }
            Op::Problems => {
                engine::settle(window.tree);
                let pixels = (window.picture)(window.tree, &[]).map(|(p, _)| p);
                Reply::Problems {
                    problems: problems::all(window.tree, pixels.as_ref()),
                }
            }
            Op::Select { target } => match find(window.tree, &target) {
                Ok(id) => {
                    self.selected = id.map(|id| (index, id));
                    after.redraw = true;
                    Reply::Done
                }
                Err(message) => error(message),
            },
            Op::Highlight { target } => match find(window.tree, &target) {
                Ok(id) => {
                    let next = id.map(|id| (index, id));
                    after.redraw |= next != self.highlight;
                    self.highlight = next;
                    Reply::Done
                }
                Err(message) => error(message),
            },
            Op::Pick { on } => {
                self.picking = on;
                self.hovered = None;
                after.redraw = true;
                if on {
                    after.raise = Some(index);
                }
                Reply::Done
            }
            Op::Act { target, action } => {
                engine::settle(window.tree);
                self.before = engine::outline(window.tree, None, false);
                let done = engine::act(window.tree, target.as_deref(), &action);
                if !after.touched.contains(&index) {
                    after.touched.push(index);
                }
                match done {
                    Ok(()) => self.changes(window.tree),
                    Err(message) => error(message),
                }
            }
            Op::Changes => {
                engine::settle(window.tree);
                self.changes(window.tree)
            }
            Op::Shot { target, mark } => {
                engine::settle(window.tree);
                let area = match target
                    .as_deref()
                    .map(|t| engine::reveal(window.tree, t))
                    .transpose()
                {
                    Ok(spot) => spot.map(|s| s.bounds.intersect(s.clip)),
                    Err(message) => return error(message),
                };
                after.redraw = true;
                let mut marks = Vec::new();
                if mark {
                    let pixels = (window.picture)(window.tree, &[]).map(|(p, _)| p);
                    let red = Color {
                        r: 0xe5,
                        g: 0x1c,
                        b: 0x23,
                        a: 255,
                    };
                    for p in problems::all(window.tree, pixels.as_ref()) {
                        let [x0, y0, x1, y1] = p.bounds;
                        marks.push(RenderCommand::StrokeRect {
                            rect: Rect::new(x0, y0, x1, y1).inset(-1.5),
                            brush: Brush::Solid(red),
                            width: 2.0,
                        });
                    }
                }
                match (window.picture)(window.tree, &marks) {
                    Some((pixels, note)) => match encode(&pixels, area) {
                        Ok(mut picture) => {
                            picture.note = note;
                            Reply::Picture(picture)
                        }
                        Err(message) => error(message),
                    },
                    None => error("This build has no renderer that can make a picture. Enable the feature sw.".into()),
                }
            }
            Op::Resize { width, height } => {
                if !(80.0..=8000.0).contains(&width) || !(60.0..=8000.0).contains(&height) {
                    return error("Give a size from 80x60 to 8000x8000.".into());
                }
                after.resize = Some((index, width, height));
                Reply::Done
            }
            Op::Theme { dark } => {
                for w in windows.iter_mut() {
                    w.tree.try_dark(dark);
                }
                after.redraw = true;
                Reply::Done
            }
            Op::Performance => Reply::Performance(engine::performance(window.tree)),
            Op::Raise => {
                after.raise = Some(index);
                Reply::Done
            }
        }
    }

    fn changes(&self, tree: &UiTree) -> Reply {
        let now = engine::outline(tree, None, false);
        Reply::Changes {
            changes: engine::differences(&self.before, &now),
        }
    }
}

fn error(message: String) -> Reply {
    Reply::Error { message }
}

/// Appends what should be drawn on top.
pub fn overlay(list: &mut RenderList, marks: &[RenderCommand]) {
    for mark in marks {
        list.push(mark.clone());
    }
}

fn encode(pixels: &Pixels, area: Option<Rect>) -> Result<Picture, String> {
    use base64::Engine;
    let edge = |v: f64, max: u32| (v * pixels.scale).round().clamp(0.0, f64::from(max)) as usize;
    let whole = Rect::new(0.0, 0.0, f64::from(pixels.width), f64::from(pixels.height));
    // With a little around it, so that one sees where it ends.
    let area = area.map_or(whole, |a| a.inset(-8.0));
    let (x0, x1) = (edge(area.x0, pixels.width), edge(area.x1, pixels.width));
    let (y0, y1) = (edge(area.y0, pixels.height), edge(area.y1, pixels.height));
    if x1 <= x0 || y1 <= y0 {
        return Err("There is nothing of it to see.".into());
    }
    let mut data = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        let row = y * pixels.width as usize * 4;
        data.extend_from_slice(&pixels.rgba[row + x0 * 4..row + x1 * 4]);
    }
    let (width, height) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&data).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(Picture {
        width,
        height,
        scale: pixels.scale,
        png: base64::engine::general_purpose::STANDARD.encode(out),
        note: None,
    })
}

fn write_card(card: &Card) -> std::io::Result<PathBuf> {
    let dir = protocol::cards_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", card.pid));
    let _ = std::fs::remove_file(&path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    options
        .open(&path)?
        .write_all(serde_json::to_string(card)?.as_bytes())?;
    Ok(path)
}

fn say(stream: &mut TcpStream, answer: &Answer) -> std::io::Result<()> {
    let mut line = serde_json::to_string(answer)?;
    line.push('\n');
    stream.write_all(line.as_bytes())
}

/// Compares without telling by its duration how much was right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn serve(stream: TcpStream, token: &str, jobs: &Sender<Job>, wake: &dyn Fn()) {
    let mut marked = false;
    talk(stream, token, jobs, wake, &mut marked);
    if marked {
        // An inspector that is gone leaves nothing drawn in the application.
        for op in [Op::Highlight { target: None }, Op::Pick { on: false }] {
            let (send, _) = sync_channel(1);
            let _ = jobs.send(Job {
                request: Request {
                    id: 0,
                    window: None,
                    op,
                },
                answer: send,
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
                answer: send,
            })
            .is_err()
        {
            return;
        }
        wake();
        let reply = answer.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| {
            error("The application did not answer in 20 seconds. Its window may be busy or blocked.".into())
        });
        if say(&mut out, &Answer { id, reply }).is_err() {
            return;
        }
    }
}
