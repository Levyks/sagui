//! Keeps an eye on the application from a thread of its own, so that a slow answer never
//! holds up the inspector's window.

use crate::session::{Pick, Session};
use sagui_inspect::protocol::{Details, Item, Op, Performance, Problem, Reply, Status};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// What the window wants.
#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    Select(Option<String>),
    /// Outlines the selected widget in the application, or not.
    Outline(bool),
    Pick(bool),
    Theme(Option<bool>),
    /// All widgets, or only those that mean something to a user.
    Full(bool),
    Window(usize),
    Raise,
}

/// What is new. Parts that did not change are left out.
#[derive(Debug, Clone, Default)]
pub struct News {
    /// The state of the connection, or why there is none.
    pub status: Option<Result<Status, String>>,
    /// Where the application was started.
    pub dir: Option<String>,
    pub items: Option<Vec<Item>>,
    pub details: Option<Option<Details>>,
    pub problems: Option<Vec<Problem>>,
    pub performance: Option<Performance>,
}

struct Watch {
    pick: Pick,
    session: Option<Session>,
    full: bool,
    outline: bool,
    window: usize,
    selected: Option<String>,
    revision: Option<u64>,
    /// When the problems were last looked for: that draws the whole window.
    checked: Option<Instant>,
    stale: bool,
    /// Not before this, so that the application spends little of its time on answers,
    /// however large its window is and however much moves in it.
    next: Instant,
}

/// The part of the time that the application may spend on us: one in so many.
const SHARE: u32 = 8;

/// Runs until the window is gone.
pub fn run(pick: Pick, wishes: &Receiver<Wish>, mut tell: impl FnMut(News) -> bool) {
    let mut w = Watch {
        pick,
        session: None,
        full: false,
        outline: true,
        window: 0,
        selected: None,
        revision: None,
        checked: None,
        stale: false,
        next: Instant::now(),
    };
    let mut last_error = String::new();
    loop {
        let mut wish = match wishes.recv_timeout(Duration::from_millis(150)) {
            Ok(wish) => Some(wish),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut news = News::default();
        let outcome = (|| {
            w.connect(&mut news)?;
            while let Some(one) = wish.take() {
                w.grant(one)?;
                wish = wishes.try_recv().ok();
            }
            w.look(&mut news)
        })();
        match outcome {
            Ok(()) => last_error.clear(),
            Err(message) => {
                w.session = None;
                if message != last_error {
                    news = News {
                        status: Some(Err(message.clone())),
                        ..News::default()
                    };
                    last_error = message;
                } else {
                    news = News::default();
                }
            }
        }
        let empty = news.status.is_none()
            && news.items.is_none()
            && news.details.is_none()
            && news.problems.is_none()
            && news.performance.is_none();
        if !empty && !tell(news) {
            return;
        }
    }
}

impl Watch {
    fn connect(&mut self, news: &mut News) -> Result<(), String> {
        if self.session.is_some() {
            return Ok(());
        }
        // After a rebuild the application is another process with the same name.
        let session = self.pick.open().or_else(|e| {
            if self.pick.pid.is_some() && self.pick.app.is_some() {
                Pick {
                    pid: None,
                    app: self.pick.app.clone(),
                    look: false,
                }
                .open()
            } else {
                Err(e)
            }
        })?;
        self.pick = Pick {
            pid: Some(session.client.card.pid),
            app: Some(session.client.card.app.clone()),
            look: false,
        };
        news.dir = Some(session.client.card.dir.clone());
        self.session = Some(session);
        self.selected = None;
        self.revision = None;
        self.checked = None;
        Ok(())
    }

    fn ask(&mut self, op: Op) -> Result<Reply, String> {
        let session = self.session.as_mut().ok_or("not connected")?;
        session.window = Some(self.window);
        session.ask(op)
    }

    /// Asks for something that may fail because the widget has just gone.
    fn try_ask(&mut self, op: Op) -> Result<Option<Reply>, String> {
        match self.ask(op) {
            Ok(reply) => Ok(Some(reply)),
            Err(e) if e.contains("connection") => Err(e),
            Err(_) => Ok(None),
        }
    }

    fn grant(&mut self, wish: Wish) -> Result<(), String> {
        match wish {
            Wish::Select(target) => {
                self.try_ask(Op::Select { target })?;
            }
            Wish::Outline(on) => {
                self.outline = on;
                let target = self.selected.clone().filter(|_| on);
                self.try_ask(Op::Highlight { target })?;
            }
            Wish::Pick(on) => {
                self.try_ask(Op::Pick { on })?;
            }
            Wish::Theme(dark) => {
                self.try_ask(Op::Theme { dark, keep: false })?;
            }
            Wish::Full(on) => {
                self.full = on;
                self.revision = None;
            }
            Wish::Window(index) => {
                self.window = index;
                self.revision = None;
                self.checked = None;
            }
            Wish::Raise => {
                self.try_ask(Op::Raise)?;
            }
        }
        Ok(())
    }

    fn look(&mut self, news: &mut News) -> Result<(), String> {
        let Reply::Status(status) = self.ask(Op::Status)? else {
            return Err("unexpected answer".into());
        };
        if status.selected.is_some() && status.selected_window != self.window {
            self.window = status.selected_window;
            self.revision = None;
        }
        if self.window >= status.windows.len() {
            self.window = 0;
            self.revision = None;
        }
        let picked = status.selected != self.selected;
        if picked {
            self.selected = status.selected.clone();
            let target = self.selected.clone().filter(|_| self.outline);
            self.try_ask(Op::Highlight { target })?;
        }
        let started = Instant::now();
        let first = self.revision.is_none();
        // A picked widget is looked at at once: the application may not have drawn the
        // page yet that it is on.
        let moved =
            picked || self.revision != Some(status.revision) && (first || started >= self.next);
        if moved {
            self.revision = Some(status.revision);
            self.stale = true;
            if let Some(Reply::Tree { items }) = self.try_ask(Op::Tree {
                under: None,
                full: self.full,
            })? {
                news.items = Some(items);
            }
            if let Some(Reply::Performance(p)) = self.try_ask(Op::Performance)? {
                news.performance = Some(p);
            }
        }
        if moved || picked {
            news.details = Some(match self.selected.clone() {
                Some(target) => match self.try_ask(Op::Show { target })? {
                    Some(Reply::Details(d)) => Some(*d),
                    _ => None,
                },
                None => None,
            });
        }
        if self.stale
            && self
                .checked
                .is_none_or(|at| at.elapsed() > Duration::from_millis(900))
        {
            if started < self.next && !first {
                news.status = Some(Ok(status));
                return Ok(());
            }
            if let Some(Reply::Problems { problems }) = self.try_ask(Op::Problems)? {
                news.problems = Some(problems);
            }
            self.checked = Some(Instant::now());
            self.stale = false;
        }
        if moved || picked {
            let rest = (started.elapsed() * SHARE).max(Duration::from_millis(250));
            self.next = Instant::now() + rest.min(Duration::from_secs(10));
        }
        news.status = Some(Ok(status));
        Ok(())
    }
}
