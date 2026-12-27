//! The side of the application: answers on the thread of its windows.

use crate::engine;
use crate::job::Job;
use crate::problems::{self, Pixels};
use crate::protocol::{Item, Op, Picture, Reply, Request, Status, WindowInfo};
use sagui_core::color::{Brush, Color};
use sagui_core::geometry::{Point, Rect};
use sagui_core::id::NodeId;
use sagui_core::render::{RenderCommand, RenderList};
use sagui_core::tree::UiTree;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::Receiver;

/// Draws a window, with what should be drawn on top. The text says if that is not how
/// the window itself draws.
pub type Picturing<'a> =
    dyn FnMut(&mut UiTree, &[RenderCommand]) -> Option<(Pixels, Option<String>)> + 'a;

/// One window, as the host lends it for an answer.
pub struct Window<'a> {
    /// What the host knows the window by, never used again for another one.
    pub key: u64,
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
    pub maximize: Option<usize>,
    pub raise: Option<usize>,
}

/// Lives as long as the application can be inspected.
pub struct Connector {
    jobs: Receiver<Job>,
    /// Takes the application off the list when it ends.
    #[cfg(all(feature = "listen", not(target_arch = "wasm32")))]
    _open: Option<crate::listen::Open>,
    name: String,
    pid: u32,
    /// The keys of the windows there were. The place of one is its number, which is part of
    /// the ids of its widgets.
    keys: Vec<u64>,
    /// The words of the outline, made anew only for another widget, since that reads the
    /// whole window.
    title: RefCell<Option<(u32, NodeId, String)>>,
    /// Number of the window, and widget.
    selected: Option<(u32, NodeId)>,
    highlight: Option<(u32, NodeId)>,
    picking: bool,
    hovered: Option<(u32, NodeId)>,
    /// By connection: the window that was acted in last, and how it was before.
    acted: HashMap<u64, (u32, Before)>,
    revision: u64,
}

struct Before {
    items: Vec<Item>,
    modal: Option<NodeId>,
}

impl Connector {
    /// Starts to listen. `wake` runs on another thread and must have the host call
    /// [`answer`](Self::answer) soon.
    #[cfg(all(feature = "listen", not(target_arch = "wasm32")))]
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Self> {
        let name = own_name().unwrap_or_else(|| "app".into());
        let dir =
            std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().into_owned());
        let pid = std::process::id();
        let (jobs, open) = crate::listen::listen(&name, pid, dir, wake)?;
        Ok(Self {
            _open: Some(open),
            pid,
            ..Self::over(jobs, name)
        })
    }

    /// Answers what comes in on `jobs`, however it gets there.
    pub fn over(jobs: Receiver<Job>, name: String) -> Self {
        Self {
            jobs,
            #[cfg(all(feature = "listen", not(target_arch = "wasm32")))]
            _open: None,
            name,
            pid: 0,
            keys: Vec::new(),
            title: RefCell::default(),
            selected: None,
            highlight: None,
            picking: false,
            hovered: None,
            acted: HashMap::new(),
            revision: 0,
        }
    }

    /// Counts a drawn frame.
    pub fn drew(&mut self) {
        self.revision += 1;
    }

    pub fn picking(&self) -> bool {
        self.picking
    }

    fn number(&mut self, key: u64) -> u32 {
        let at = self.keys.iter().position(|k| *k == key);
        let at = at.unwrap_or_else(|| {
            self.keys.push(key);
            self.keys.len() - 1
        });
        at as u32
    }

    /// The pointer moved while picking. True if another widget is under it now.
    pub fn point_at(&mut self, window: u64, tree: &UiTree, at: Point) -> bool {
        let number = self.number(window);
        let now = tree.node_at(at).map(|id| (number, id));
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
    pub fn marks(&mut self, window: u64, tree: &UiTree) -> Vec<RenderCommand> {
        let window = self.number(window);
        let of = |it: Option<(u32, NodeId)>| {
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
        let mut title = self.title.borrow_mut();
        if title
            .as_ref()
            .is_none_or(|(w, i, _)| (*w, *i) != (window, id))
        {
            *title = Some((window, id, engine::title(tree, id)));
        }
        let says = format!(
            "{}  {:.0} x {:.0}",
            title.as_ref().map_or("", |(_, _, says)| says),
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
            (job.answer)(reply);
        }
        after
    }

    fn reply(&mut self, request: Request, windows: &mut [Window<'_>], after: &mut After) -> Reply {
        if matches!(request.op, Op::Bye) {
            self.acted.remove(&request.from);
            return Reply::Done;
        }
        let numbers: Vec<u32> = windows.iter().map(|w| self.number(w.key)).collect();
        let front = windows.iter().position(|w| w.info.focused).unwrap_or(0);
        let index = match (
            request.window,
            request.op.target().and_then(engine::window_of),
        ) {
            (Some(index), _) => index,
            // An id says which window it is in.
            (None, Some(number)) => match numbers.iter().position(|n| *n == number) {
                Some(index) => index,
                None => return error("The window of this widget is closed.".into()),
            },
            // The window that was acted in, which may have closed by that.
            (None, None) if matches!(request.op, Op::Changes) => {
                match self.acted.get(&request.from) {
                    None => front,
                    Some((acted, _)) => match numbers.iter().position(|n| n == acted) {
                        Some(index) => index,
                        None => return error("The window has closed.".into()),
                    },
                }
            }
            (None, None) => front,
        };
        let status = |me: &Self, windows: &[Window<'_>]| {
            let chosen = me.selected.and_then(|(number, id)| {
                let at = numbers.iter().position(|n| *n == number)?;
                windows[at].tree.bounds(id)?;
                Some((at, engine::in_window(number, || engine::id_text(id))))
            });
            Reply::Status(Status {
                app: me.name.clone(),
                pid: me.pid,
                revision: me.revision,
                selected: chosen.as_ref().map(|(_, id)| id.clone()),
                selected_window: chosen.map_or(0, |(w, _)| w),
                picking: me.picking,
                windows: windows
                    .iter()
                    .map(|w| {
                        let mut info = w.info.clone();
                        // The browser has no title for a canvas.
                        if info.title.is_empty() {
                            info.title.clone_from(&me.name);
                        }
                        info
                    })
                    .collect(),
            })
        };
        if matches!(request.op, Op::Status | Op::Hello { .. }) {
            return status(self, windows);
        }
        if let Op::Theme { dark, .. } = request.op {
            for w in windows.iter_mut() {
                w.tree.try_dark(dark);
            }
            after.redraw = true;
            return Reply::Done;
        }
        let count = windows.len();
        let Some(window) = windows.get_mut(index) else {
            return error(format!(
                "There is no window {index}. The application has {count}."
            ));
        };
        let number = numbers[index];
        engine::in_window(number, || self.work(request, index, number, window, after))
    }

    /// Does what is about one window.
    fn work(
        &mut self,
        request: Request,
        index: usize,
        number: u32,
        window: &mut Window<'_>,
        after: &mut After,
    ) -> Reply {
        let find = |tree: &UiTree, target: &Option<String>| -> Result<Option<NodeId>, String> {
            target
                .as_deref()
                .map(|t| engine::find(tree, t).map(|s| s.id))
                .transpose()
        };
        let from = request.from;
        match request.op {
            // Answered for the whole application.
            Op::Hello { .. } | Op::Bye | Op::Status | Op::Theme { .. } => Reply::Done,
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
                let mut told = engine::details(window.tree, &target);
                // Its problems quote what is drawn.
                if told.as_ref().is_ok_and(|d| !d.problems.is_empty()) {
                    told =
                        engine::without_secrets(window.tree, |tree| engine::details(tree, &target));
                }
                match told {
                    Ok(details) => Reply::Details(Box::new(details)),
                    Err(message) => error(message),
                }
            }
            Op::Problems => {
                engine::settle(window.tree);
                let picture = &mut window.picture;
                Reply::Problems {
                    problems: engine::without_secrets(window.tree, |tree| {
                        let pixels = picture(tree, &[]).map(|(p, _)| p);
                        problems::all(tree, pixels.as_ref())
                    }),
                }
            }
            Op::Select { target } => match find(window.tree, &target) {
                Ok(id) => {
                    self.selected = id.map(|id| (number, id));
                    after.redraw = true;
                    Reply::Done
                }
                Err(message) => error(message),
            },
            Op::Highlight { target } => match find(window.tree, &target) {
                Ok(id) => {
                    let next = id.map(|id| (number, id));
                    self.title.replace(None);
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
                let before = Before {
                    items: engine::everything(window.tree),
                    modal: window.tree.modal(),
                };
                self.acted.insert(from, (number, before));
                let done = engine::act(window.tree, target.as_deref(), &action);
                if !after.touched.contains(&index) {
                    after.touched.push(index);
                }
                match done {
                    Ok(()) => self.changes(from, window.tree),
                    Err(message) => error(message),
                }
            }
            Op::Changes => {
                engine::settle(window.tree);
                self.changes(from, window.tree)
            }
            Op::Shot {
                target,
                mark,
                still,
            } => {
                engine::settle(window.tree);
                after.redraw = true;
                let picture = &mut window.picture;
                engine::without_secrets(window.tree, |tree| {
                    shot(tree, picture, target.as_deref(), mark, still)
                })
            }
            Op::Resize { width, height } => {
                if !(80.0..=8000.0).contains(&width) || !(60.0..=8000.0).contains(&height) {
                    return error("Give a size from 80x60 to 8000x8000.".into());
                }
                after.resize = Some((index, width, height));
                Reply::Done
            }
            Op::Maximize => {
                after.maximize = Some(index);
                Reply::Done
            }
            Op::Performance => Reply::Performance(engine::performance(window.tree)),
            Op::Raise => {
                after.raise = Some(index);
                Reply::Done
            }
        }
    }

    fn changes(&self, from: u64, tree: &UiTree) -> Reply {
        let Some((_, before)) = self.acted.get(&from) else {
            return Reply::Changes {
                changes: Vec::new(),
            };
        };
        let mut changes = engine::differences(&before.items, &engine::everything(tree));
        if tree.modal().is_some() && before.modal.is_none() {
            changes.push(
                "The rest of the window is still there, behind this, and cannot be used until \
                 it is closed."
                    .into(),
            );
        }
        Reply::Changes { changes }
    }
}

/// A picture of a window or of one widget, which is scrolled into view for it and back.
fn shot(
    tree: &mut UiTree,
    picture: &mut Box<Picturing<'_>>,
    target: Option<&str>,
    mark: bool,
    still: bool,
) -> Reply {
    if let Some(target) = target.filter(|_| still) {
        match engine::find(tree, target) {
            Ok(spot) if spot.bounds.intersect(spot.clip) == spot.bounds => {}
            Ok(spot) => {
                return error(format!(
                    "{} is not all in view, and an inspector that only looks does not scroll. Take \
                     a picture of the window.",
                    spot.text
                ));
            }
            Err(message) => return error(message),
        }
    }
    let before = target.and_then(|t| engine::places(tree, t));
    let area = match target.map(|t| engine::reveal(tree, t)).transpose() {
        Ok(spot) => spot.map(|s| s.bounds.intersect(s.clip)),
        Err(message) => return error(message),
    };
    let mut marks = Vec::new();
    if mark {
        let pixels = picture(tree, &[]).map(|(p, _)| p);
        let red = Color {
            r: 0xe5,
            g: 0x1c,
            b: 0x23,
            a: 255,
        };
        let problems = problems::all(tree, pixels.as_ref());
        for p in problems.iter().filter(|p| !p.target.is_empty()) {
            let [x0, y0, x1, y1] = p.bounds;
            marks.push(RenderCommand::StrokeRect {
                rect: Rect::new(x0, y0, x1, y1).inset(-1.5),
                brush: Brush::Solid(red),
                width: 2.0,
            });
        }
    }
    let reply = match picture(tree, &marks) {
        Some((pixels, note)) => match encode(&pixels, area) {
            Ok(mut picture) => {
                picture.note = note;
                Reply::Picture(picture)
            }
            Err(message) => error(message),
        },
        None => error(
            "This build has no renderer that can make a picture. Enable the feature sw.".into(),
        ),
    };
    if let Some(before) = before {
        engine::scroll_back(tree, &before);
    }
    reply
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

#[cfg(all(
    feature = "listen",
    not(any(target_arch = "wasm32", target_os = "android"))
))]
fn own_name() -> Option<String> {
    let program = std::env::current_exe().ok()?;
    Some(program.file_stem()?.to_string_lossy().into_owned())
}

/// All applications on Android are the same program. The process has the package's name.
#[cfg(all(feature = "listen", target_os = "android"))]
fn own_name() -> Option<String> {
    let line = std::fs::read("/proc/self/cmdline").ok()?;
    let name = line.split(|b| *b == 0).next()?;
    Some(String::from_utf8_lossy(name).into_owned())
}
