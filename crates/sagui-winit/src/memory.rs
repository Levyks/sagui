//! `App::remember_window`: where the main window was, kept in a small file.

use crate::extra::{self, Moment};
use crate::sys::dpi::{LogicalSize, PhysicalPosition};
use crate::sys::event_loop::ActiveEventLoop;
use crate::sys::window::{Window, WindowAttributes, WindowId};
use sagui_core::app::App;
use sagui_core::geometry::Size;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use web_time::{Duration, Instant};

/// How long a window is left alone before its place is written.
const SETTLE: Duration = Duration::from_millis(500);
/// The first line of the file.
const HEADER: &str = "sagui-window 1";
/// Sizes outside of these, in logical pixels, are not a window somebody left.
const SIZES: std::ops::RangeInclusive<f64> = 64.0..=16384.0;
const FARTHEST: i32 = 100_000;

/// Where the windows were and how large, when they were last closed.
#[doc(hidden)]
pub fn remember_window(app: App) -> App {
    let mut memory = Memory::default();
    extra::add(app, move |moment| memory.at(moment))
}

#[derive(Default)]
struct Memory {
    /// `None` where the system has no folder for it: nothing is kept.
    dir: Option<PathBuf>,
    /// The window being made.
    next: Option<Kept>,
    windows: Vec<Kept>,
    writing: Option<JoinHandle<()>>,
}

/// One window and its file.
struct Kept {
    file: PathBuf,
    /// What the file holds, or is about to.
    saved: Option<Saved>,
    /// The size a window that was never anything but maximized goes back to.
    initial: (f64, f64),
    changed: Option<Instant>,
    window: Weak<Window>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Saved {
    /// The outer corner in physical pixels, where the system tells it.
    position: Option<(i32, i32)>,
    /// The inner size in logical pixels, of the window when not maximized.
    size: (f64, f64),
    maximized: bool,
}

/// A screen, in physical pixels.
#[derive(Debug, Clone, Copy)]
struct Screen {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
}

/// What to make the window with: the size within what the application allows, and
/// the place only if the title bar can be reached there.
fn restore(saved: Saved, screens: &[Screen], min: Option<Size>, max: Option<Size>) -> Saved {
    let (mut width, mut height) = saved.size;
    if let Some(min) = min {
        (width, height) = (width.max(min.width), height.max(min.height));
    }
    if let Some(max) = max {
        (width, height) = (width.min(max.width), height.min(max.height));
    }
    let position = saved.position.filter(|&(x, y)| {
        screens.iter().any(|screen| {
            let scale = screen.scale;
            let (wide, bar) = (width * scale, 32.0 * scale);
            let (x, y) = (f64::from(x), f64::from(y));
            let (left, top) = (f64::from(screen.x), f64::from(screen.y));
            let right = left + f64::from(screen.width);
            let bottom = top + f64::from(screen.height);
            (x + wide).min(right) - x.max(left) >= wide.min(120.0 * scale)
                && (y + bar).min(bottom) - y.max(top) >= 16.0 * scale
        })
    });
    Saved {
        position,
        size: (width, height),
        maximized: saved.maximized,
    }
}

fn write_text(saved: Saved) -> String {
    let (x, y) = match saved.position {
        Some((x, y)) => (x.to_string(), y.to_string()),
        None => ("-".to_owned(), "-".to_owned()),
    };
    let (width, height) = saved.size;
    let maximized = u8::from(saved.maximized);
    format!("{HEADER}\n{x} {y} {width} {height} {maximized}\n")
}

/// The file is input: anything unexpected in it means there is none.
fn read_text(text: &str) -> Option<Saved> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let mut fields = lines.next()?.split(' ');
    let (x, y) = (fields.next()?, fields.next()?);
    let position = if (x, y) == ("-", "-") {
        None
    } else {
        let near = |v: &str| {
            v.parse()
                .ok()
                .filter(|v: &i32| v.unsigned_abs() <= FARTHEST as u32)
        };
        Some((near(x)?, near(y)?))
    };
    // A NaN or an infinity is in no range.
    let size = |v: &str| v.parse().ok().filter(|v: &f64| SIZES.contains(v));
    let size = (size(fields.next()?)?, size(fields.next()?)?);
    let maximized = match fields.next()? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    (fields.next().is_none() && lines.next().is_none()).then_some(Saved {
        position,
        size,
        maximized,
    })
}

fn load(path: &Path) -> Option<Saved> {
    // Ours is far shorter. A directory or a pipe in its place is not read.
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(256).read_to_string(&mut text).ok()?;
    read_text(&text)
}

/// All at once: a part file, then its name. A failure leaves what was there.
fn store(path: &Path, saved: Saved) {
    let part = path.with_extension("part");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&part, write_text(saved)).is_ok() {
        let _ = std::fs::rename(&part, path);
    }
}

/// The folder the system has for what an application remembers about itself.
fn state_dir(app_id: &str) -> Option<PathBuf> {
    let var = |name| {
        let dir = PathBuf::from(std::env::var_os(name)?);
        dir.is_absolute().then_some(dir)
    };
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_STATE_HOME").or_else(|| var("HOME").map(|home| home.join(".local/state")))
    };
    base.map(|base| base.join(app_id))
}

impl Kept {
    /// What the window says now, on top of what was saved. Nothing changes while
    /// it is minimized or fullscreen, and a maximized one keeps its other size.
    fn read(&self, window: &Window) -> Option<Saved> {
        if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
            return None;
        }
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let size = (size.width, size.height);
        if !SIZES.contains(&size.0) || !SIZES.contains(&size.1) {
            return None;
        }
        let maximized = window.is_maximized();
        if maximized {
            let normal = self.saved.unwrap_or(Saved {
                position: None,
                size: self.initial,
                maximized,
            });
            return Some(Saved {
                maximized,
                ..normal
            });
        }
        Some(Saved {
            position: window.outer_position().ok().map(|p| (p.x, p.y)),
            size,
            maximized,
        })
    }

    /// What is to be written now, if anything.
    fn update(&mut self) -> Option<(PathBuf, Saved)> {
        self.changed = None;
        let now = self.read(&*self.window.upgrade()?)?;
        if self.saved == Some(now) {
            return None;
        }
        self.saved = Some(now);
        Some((self.file.clone(), now))
    }

    /// Puts the window where it was.
    fn place(
        &mut self,
        attrs: &mut WindowAttributes,
        event_loop: &ActiveEventLoop,
        min: Option<Size>,
        max: Option<Size>,
    ) {
        let Some(saved) = self.saved else {
            return;
        };
        let screens: Vec<Screen> = event_loop
            .available_monitors()
            .map(|monitor| Screen {
                x: monitor.position().x,
                y: monitor.position().y,
                width: monitor.size().width,
                height: monitor.size().height,
                scale: monitor.scale_factor(),
            })
            .collect();
        let saved = restore(saved, &screens, min, max);
        attrs.inner_size = Some(LogicalSize::new(saved.size.0, saved.size.1).into());
        attrs.maximized = saved.maximized;
        if let Some((x, y)) = saved.position {
            attrs.position = Some(PhysicalPosition::new(x, y).into());
        }
    }
}

impl Memory {
    fn at(&mut self, moment: &mut Moment<'_>) {
        match moment {
            Moment::Start { app_id, .. } => {
                let Some(app_id) = app_id else {
                    panic!("App::remember_window needs App::app_id");
                };
                self.dir = state_dir(app_id);
            }
            Moment::Make {
                name,
                attrs,
                event_loop,
                min,
                max,
            } => {
                self.next = None;
                let Some(dir) = &self.dir else {
                    return;
                };
                let file = dir.join(match name {
                    Some(name) => format!("window-{name}"),
                    None => "window".to_owned(),
                });
                let initial = attrs.inner_size.map(|size| size.to_logical::<f64>(1.0));
                let mut kept = Kept {
                    saved: load(&file),
                    file,
                    initial: initial.map_or((0.0, 0.0), |s| (s.width, s.height)),
                    changed: None,
                    window: Weak::new(),
                };
                kept.place(attrs, event_loop, *min, *max);
                self.next = Some(kept);
            }
            Moment::Made(window) => {
                if let Some(mut kept) = self.next.take() {
                    // A window manager may not listen about a window it does not
                    // have yet.
                    #[cfg(all(unix, not(target_os = "macos")))]
                    if kept.saved.is_some_and(|saved| saved.maximized) {
                        window.set_maximized(true);
                    }
                    kept.window = Arc::downgrade(window);
                    self.windows.push(kept);
                }
            }
            Moment::Changed(id) => {
                if let Some(kept) = self.windows.iter_mut().find(|k| is(k, *id)) {
                    kept.changed = Some(Instant::now());
                }
            }
            Moment::Closing(id) => {
                if let Some(index) = self.windows.iter().position(|k| is(k, *id)) {
                    let write = self.windows.swap_remove(index).update();
                    if let Some((file, saved)) = write {
                        self.wait();
                        self.writing = Some(std::thread::spawn(move || store(&file, saved)));
                    }
                }
            }
            Moment::Idle(next) => self.tick(next),
            Moment::Exit => {
                self.wait();
                for (file, saved) in self.windows.iter_mut().filter_map(Kept::update) {
                    store(&file, saved);
                }
            }
        }
    }

    /// Writes what was left alone long enough, and says when to ask again.
    fn tick(&mut self, next: &mut Option<Instant>) {
        let now = Instant::now();
        let mut sooner = |at: Instant| *next = Some(next.map_or(at, |old| old.min(at)));
        for kept in &mut self.windows {
            let Some(due) = kept.changed.map(|at| at + SETTLE) else {
                continue;
            };
            // The disk is slow: the next one waits, not this thread.
            let busy = self.writing.as_ref().is_some_and(|w| !w.is_finished());
            if now < due || busy {
                sooner(due.max(now + SETTLE / 5));
            } else if let Some((file, saved)) = kept.update() {
                self.writing = Some(std::thread::spawn(move || store(&file, saved)));
            }
        }
    }

    fn wait(&mut self) {
        if let Some(writing) = self.writing.take() {
            let _ = writing.join();
        }
    }
}

fn is(kept: &Kept, id: WindowId) -> bool {
    kept.window
        .upgrade()
        .is_some_and(|window| window.id() == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32) -> Saved {
        Saved {
            position: Some((x, y)),
            size: (800.0, 600.0),
            maximized: false,
        }
    }

    #[test]
    fn a_window_returns_only_where_its_title_bar_can_be_reached() {
        let screen = |x, width, scale| Screen {
            x,
            y: 0,
            width,
            height: 1080,
            scale,
        };
        // A screen, and a second one to its left at another scale.
        let two = [screen(0, 1920, 1.0), screen(-2560, 2560, 1.5)];
        let one = [two[0]];
        for (x, y, screens, returns) in [
            (100, 100, &two[..], true),
            (-7, 0, &two, true),
            (-2000, 100, &two, true),
            (-2000, 100, &one, false),
            (1800, 100, &one, true),
            (1801, 100, &one, false),
            (-680, 100, &one, true),
            (-681, 100, &one, false),
            (100, -16, &one, true),
            (100, -17, &one, false),
            (100, 1064, &one, true),
            (100, 1065, &one, false),
            (100, 100, &[], false),
        ] {
            let restored = restore(at(x, y), screens, None, None);
            assert_eq!(restored.position.is_some(), returns, "{x} {y}");
            assert_eq!(restored.size, (800.0, 600.0));
        }
    }

    #[test]
    fn the_least_and_most_of_the_application_still_hold() {
        let restored = restore(
            at(0, 0),
            &[],
            Some(Size::new(900.0, 100.0)),
            Some(Size::new(1000.0, 500.0)),
        );
        assert_eq!(restored.size, (900.0, 500.0));
    }

    #[test]
    fn what_is_written_is_read_back() {
        for saved in [
            at(-2000, 30),
            Saved {
                position: None,
                size: (640.0, 480.0),
                maximized: true,
            },
        ] {
            assert_eq!(read_text(&write_text(saved)), Some(saved));
        }
    }

    #[test]
    fn a_damaged_or_foreign_file_is_no_file() {
        let good = write_text(at(10, 20));
        assert!(read_text(&good).is_some());
        for bad in [
            "",
            "sagui-window 1",
            "sagui-window 2\n10 20 800 600 0\n",
            "10 20 800 600 0\n",
            "sagui-window 1\n10 20 800 600\n",
            "sagui-window 1\n10 20 800 600 2\n",
            "sagui-window 1\n10 20 800 600 0 1\n",
            "sagui-window 1\n10 20 800 600 0\nmore\n",
            "sagui-window 1\n10 - 800 600 0\n",
            "sagui-window 1\n10 20 NaN 600 0\n",
            "sagui-window 1\n10 20 inf 600 0\n",
            "sagui-window 1\n10 20 800 -600 0\n",
            "sagui-window 1\n10 20 800 1e9 0\n",
            "sagui-window 1\n10 20 800 1 0\n",
            "sagui-window 1\n2000000000 20 800 600 0\n",
            "sagui-window 1\n-2147483648 20 800 600 0\n",
            "sagui-window 1\n99999999999 20 800 600 0\n",
        ] {
            assert_eq!(read_text(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_file_is_replaced_whole() {
        let dir = std::env::temp_dir().join(format!("sagui-memory-{}", std::process::id()));
        let path = dir.join("window");
        assert_eq!(load(&path), None);
        store(&path, at(1, 2));
        store(&path, at(3, 4));
        assert_eq!(load(&path), Some(at(3, 4)));
        assert!(!path.with_extension("part").exists());
        std::fs::write(&path, [0xff; 4000]).unwrap();
        assert_eq!(load(&path), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
