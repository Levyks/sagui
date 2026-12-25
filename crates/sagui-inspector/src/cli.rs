//! The command line.

use crate::session::{Pick, Session, changes_text, problems_text, sheet, tree_text};
use sagui_inspect::client::apps;
use sagui_inspect::protocol::{Action, Details, Op, Reply};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

const HELP: &str = "\
sagui-inspect: look into a running sagui application and use it.

The application needs the feature `inspect` of sagui and a debug build.

  sagui-inspect                       open the inspector window (also Ctrl+Shift+I in the app)
  sagui-inspect run -- cargo run ..   start an app in the background and wait for its window
  sagui-inspect web URL [--no-open]   open a page with a sagui app in the browser
  sagui-inspect android [PACKAGE] [--device SERIAL]   an app on a device or emulator
  sagui-inspect apps                  running apps that can be inspected
  sagui-inspect status                windows, sizes, theme and renderer

Look
  tree [--under WIDGET] [--full] [--no-source]
  show WIDGET                         every detail, and why it has its size
  selected                            the widget picked in the inspector window
  problems                            cut-off text, covered controls, low contrast and more
  shot FILE.png [--of WIDGET] [--mark]    a picture; --mark outlines the problems
  sheet FILE.png [--small WxH] [--large WxH]    three sizes, light and dark
  performance

Use
  click | double-click | right-click | hover | focus | reveal WIDGET
  fill WIDGET TEXT                    replace the text of a field
  type [--in WIDGET] TEXT             type into what has the focus
  press KEYS [--in WIDGET]            such as Ctrl+S, Enter or \"Down Down Enter\"
  scroll [WIDGET] [--down N | --up N | --right N | --left N]
  drag WIDGET WIDGET
  wait TEXT [--gone] [--seconds N]
  resize WxH        theme light|dark|own        select WIDGET

A WIDGET is its name (Save), its kind and name (\"button Save\"), an id from the tree
(#12), or one inside another (\"dialog Delete > button Delete\").

Every command takes --app NAME (or pid), --pid N, --window N and --json.
mcp starts an MCP server on standard input and output with the same abilities, and
mcp --read-only one that looks and cannot act.
";

/// Words and options of a command.
struct Words {
    words: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

const FLAGS: [&str; 8] = [
    "read-only",
    "no-open",
    "full",
    "no-source",
    "mark",
    "gone",
    "json",
    "help",
];

impl Words {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let (mut words, mut options) = (Vec::new(), Vec::new());
        let mut args = args.into_iter();
        let mut plain = false;
        while let Some(arg) = args.next() {
            match arg.strip_prefix("--") {
                Some("") if !plain => plain = true,
                Some(name) if !plain => {
                    let value = if FLAGS.contains(&name) {
                        None
                    } else {
                        Some(args.next().ok_or(format!("--{name} needs a value"))?)
                    };
                    options.push((name.to_owned(), value));
                }
                _ => words.push(arg),
            }
        }
        Ok(Self { words, options })
    }

    fn flag(&mut self, name: &str) -> bool {
        let before = self.options.len();
        self.options.retain(|(n, _)| n != name);
        self.options.len() != before
    }

    fn option(&mut self, name: &str) -> Option<String> {
        let at = self.options.iter().position(|(n, _)| n == name)?;
        self.options.remove(at).1
    }

    fn number(&mut self, name: &str) -> Result<Option<f64>, String> {
        self.option(name)
            .map(|v| {
                v.parse()
                    .map_err(|_| format!("--{name} needs a number, not {v:?}"))
            })
            .transpose()
    }

    fn next(&mut self, what: &str) -> Result<String, String> {
        if self.words.is_empty() {
            return Err(format!(
                "This command needs {what}. See sagui-inspect --help."
            ));
        }
        Ok(self.words.remove(0))
    }

    /// The rest, so that names with spaces need no quotes.
    fn rest(&mut self, what: &str) -> Result<String, String> {
        let text = std::mem::take(&mut self.words).join(" ");
        if text.is_empty() {
            Err(format!(
                "This command needs {what}. See sagui-inspect --help."
            ))
        } else {
            Ok(text)
        }
    }

    fn done(&self) -> Result<(), String> {
        if let Some((name, _)) = self.options.first() {
            return Err(format!(
                "This command has no option --{name}. See sagui-inspect --help."
            ));
        }
        match self.words.first() {
            Some(word) => Err(format!(
                "{word:?} is one word too many. See sagui-inspect --help."
            )),
            None => Ok(()),
        }
    }
}

pub fn size(text: &str) -> Result<(f64, f64), String> {
    let bad = || format!("{text:?} is not a size such as 480x600");
    let (w, h) = text.split_once(['x', 'X', '×']).ok_or_else(bad)?;
    Ok((
        w.trim().parse().map_err(|_| bad())?,
        h.trim().parse().map_err(|_| bad())?,
    ))
}

pub fn details_text(d: &Details) -> String {
    let mut out = format!("{}  {}\n", d.item.line(), d.item.id);
    if let Some(source) = &d.item.source {
        out += &format!("made at {source}\n");
    }
    for (title, facts) in &d.sections {
        out += &format!("\n{title}\n");
        for (name, value) in facts {
            out += &format!("  {name:<15} {value}\n");
        }
    }
    out += "\nInside\n";
    for (id, name) in &d.path {
        out += &format!("  {name}  {id}\n");
    }
    if !d.problems.is_empty() {
        out += &format!("\n{}", problems_text(&d.problems));
    }
    out
}

pub fn run(mut args: Vec<String>) -> ExitCode {
    let command = if args.is_empty() {
        "window".to_owned()
    } else {
        args.remove(0)
    };
    if matches!(command.as_str(), "help" | "--help" | "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if matches!(command.as_str(), "--version" | "-V") {
        println!("sagui-inspect {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    // Options may come first, for the window.
    let (command, args) = if command.starts_with("--") {
        args.insert(0, command);
        ("window".to_owned(), args)
    } else {
        (command, args)
    };
    match execute(&command, args) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn json(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value)
        .map(|s| s + "\n")
        .map_err(|e| e.to_string())
}

fn execute(command: &str, args: Vec<String>) -> Result<String, String> {
    if command == "run" {
        return start(args);
    }
    let mut words = Words::parse(args)?;
    if words.flag("help") {
        return Ok(HELP.into());
    }
    let as_json = words.flag("json");
    let whole = |v: Option<f64>| v.map(|v| v as usize);
    let pick = Pick {
        pid: words.number("pid")?.map(|v| v as u32),
        app: words.option("app"),
        look: false,
    };
    let window = whole(words.number("window")?);
    match command {
        "window" => {
            words.done()?;
            crate::window::open(pick);
            return Ok(String::new());
        }
        "web" => {
            let browse = !words.flag("no-open");
            let url = words.next("the address of the page")?;
            words.done()?;
            keep_output_to_ourselves();
            return crate::web::open(&url, browse);
        }
        "android" => {
            let device = words.option("device");
            let package = (!words.words.is_empty()).then(|| words.words.remove(0));
            words.done()?;
            keep_output_to_ourselves();
            return crate::android::open(package.as_deref(), device.as_deref());
        }
        "web-bridge" => {
            words.done()?;
            return crate::web::serve().map(|()| String::new());
        }
        "mcp" => {
            let may = if words.flag("read-only") {
                crate::mcp::May::Look
            } else {
                crate::mcp::May::Use
            };
            words.done()?;
            return crate::mcp::serve(pick, may).map(|()| String::new());
        }
        "apps" => {
            words.done()?;
            let all = apps();
            if as_json {
                let list: Vec<_> = all
                    .iter()
                    .map(|c| serde_json::json!({"app": c.app, "pid": c.pid}))
                    .collect();
                return json(&list);
            }
            if all.is_empty() {
                return Err(pick.card().unwrap_err());
            }
            return Ok(all
                .iter()
                .map(|c| format!("{}  pid {}\n", c.app, c.pid))
                .collect());
        }
        _ => {}
    }
    const WIDGET: &str = "a widget, such as Save or #12";
    let target = |words: &mut Words| words.rest(WIDGET);
    // Read all arguments before anything is done with them.
    let session = |words: &Words| -> Result<Session, String> {
        words.done()?;
        let mut session = pick.open()?;
        session.window = window;
        Ok(session)
    };
    let act = |mut s: Session, target: Option<String>, action: Action| -> Result<String, String> {
        let changes = s.act(target, action)?;
        if as_json {
            json(&changes)
        } else {
            Ok(changes_text(&changes))
        }
    };
    match command {
        "status" => {
            let status = session(&words)?.status()?;
            if as_json {
                return json(&status);
            }
            let mut out = format!("{}  pid {}\n", status.app, status.pid);
            for (i, w) in status.windows.iter().enumerate() {
                out += &format!(
                    "window {i}: {:?}, {:.0}x{:.0} at {:.0}%, {}, {}{}\n",
                    w.title,
                    w.width,
                    w.height,
                    w.scale * 100.0,
                    if w.dark { "dark" } else { "light" },
                    w.renderer,
                    if w.focused { ", in front" } else { "" }
                );
            }
            if let Some(id) = status.selected {
                out += &format!("selected: {id} in window {}\n", status.selected_window);
            }
            Ok(out)
        }
        "tree" => {
            let under = words.option("under");
            let (full, no_source) = (words.flag("full"), words.flag("no-source"));
            let mut s = session(&words)?;
            let items = s.tree(under, full)?;
            if as_json {
                return json(&items);
            }
            let mut out = tree_text(&items, !no_source);
            let n = s.problems()?.len();
            if n > 0 {
                out += &format!(
                    "\n{n} problem{}: see `sagui-inspect problems`\n",
                    if n == 1 { "" } else { "s" }
                );
            }
            Ok(out)
        }
        "show" | "selected" => {
            let wanted = if command == "show" {
                Some(target(&mut words)?)
            } else {
                None
            };
            let mut s = session(&words)?;
            let wanted = match wanted {
                Some(wanted) => wanted,
                None => {
                    let status = s.status()?;
                    s.window = Some(status.selected_window);
                    status.selected.ok_or(
                        "Nothing is selected. Pick a widget in the inspector window, or use `select`.",
                    )?
                }
            };
            match s.ask(Op::Show { target: wanted })? {
                Reply::Details(d) if as_json => json(&d),
                Reply::Details(d) => Ok(details_text(&d)),
                other => Err(format!("unexpected answer: {other:?}")),
            }
        }
        "problems" => {
            let problems = session(&words)?.problems()?;
            if as_json {
                json(&problems)
            } else {
                Ok(problems_text(&problems))
            }
        }
        "performance" => {
            let p = session(&words)?.performance()?;
            if as_json {
                return json(&p);
            }
            Ok(format!(
                "{} frames, now {:.0} a second\none frame    {:.2} ms, {:.2} at worst of 20\n\
                 last frame   layout {:.2}, paint {:.2}, render {:.2} ms\nwidgets      {}\n\
                 drawing      {} commands, {} texts\n",
                p.frames,
                p.fps,
                p.frame_ms,
                p.p95_ms,
                p.layout_ms,
                p.paint_ms,
                p.render_ms,
                p.widgets,
                p.commands,
                p.texts
            ))
        }
        "shot" => {
            let (of, mark) = (words.option("of"), words.flag("mark"));
            let file = words.next("a file such as page.png")?;
            let picture = session(&words)?.picture(of, mark)?;
            std::fs::write(&file, picture.bytes()?).map_err(|e| format!("{file}: {e}"))?;
            let note = picture.note.map_or(String::new(), |n| format!("{n}\n"));
            Ok(format!(
                "{file}: {}x{} pixels\n{note}",
                picture.width, picture.height
            ))
        }
        "sheet" => {
            let small = words.option("small").map(|s| size(&s)).transpose()?;
            let large = words.option("large").map(|s| size(&s)).transpose()?;
            let file = words.next("a file such as sheet.png")?;
            let (data, says) = sheet(&mut session(&words)?, small, large)?;
            std::fs::write(&file, data).map_err(|e| format!("{file}: {e}"))?;
            Ok(format!("{file}: {says}\n"))
        }
        "click" | "double-click" | "right-click" | "hover" | "focus" | "reveal" => {
            let on = target(&mut words)?;
            let action = match command {
                "click" => Action::Click,
                "double-click" => Action::DoubleClick,
                "right-click" => Action::RightClick,
                "hover" => Action::Hover,
                "focus" => Action::Focus,
                _ => Action::Reveal,
            };
            act(session(&words)?, Some(on), action)
        }
        "fill" => {
            let on = words.next(WIDGET)?;
            let text = std::mem::take(&mut words.words).join(" ");
            act(session(&words)?, Some(on), Action::Fill { text })
        }
        "type" => {
            let on = words.option("in");
            let text = words.rest("text")?;
            act(session(&words)?, on, Action::Type { text })
        }
        "press" => {
            let on = words.option("in");
            let keys = words.rest("keys such as Ctrl+S")?;
            act(session(&words)?, on, Action::Press { keys })
        }
        "scroll" => {
            let (mut dx, mut dy) = (0.0, 0.0);
            for (name, x, y) in [
                ("down", 0.0, 1.0),
                ("up", 0.0, -1.0),
                ("right", 1.0, 0.0),
                ("left", -1.0, 0.0),
            ] {
                if let Some(n) = words.number(name)? {
                    dx += x * n;
                    dy += y * n;
                }
            }
            if dx == 0.0 && dy == 0.0 {
                dy = 300.0;
            }
            let on = (!words.words.is_empty())
                .then(|| target(&mut words))
                .transpose()?;
            act(session(&words)?, on, Action::Scroll { dx, dy })
        }
        "drag" => {
            let from = words.next(WIDGET)?;
            let to = words.next("a widget to drag to")?;
            act(session(&words)?, Some(from), Action::Drag { to })
        }
        "wait" => {
            let (gone, seconds) = (words.flag("gone"), words.number("seconds")?.unwrap_or(5.0));
            let text = words.rest("a text")?;
            session(&words)?.wait(&text, gone, seconds)?;
            Ok(format!(
                "{text:?} is {}\n",
                if gone { "gone" } else { "there" }
            ))
        }
        "select" => {
            let on = target(&mut words)?;
            session(&words)?.ask(Op::Select {
                target: Some(on.clone()),
            })?;
            Ok(format!("{on} is selected\n"))
        }
        "resize" => {
            let (w, h) = size(&words.rest("a size such as 480x600")?.replace(' ', "x"))?;
            let got = session(&words)?.resize(w, h)?;
            let mut out = format!("The window is {:.0}x{:.0}\n", got.0, got.1);
            if (got.0 - w).abs() > 1.5 || (got.1 - h).abs() > 1.5 {
                out += "The system or the limits of the window do not allow the size asked for.\n";
            }
            Ok(out)
        }
        "theme" => {
            let dark = match words.next("light, dark or own")?.as_str() {
                "light" => Some(false),
                "dark" => Some(true),
                "own" => None,
                other => return Err(format!("{other:?} is not light, dark or own")),
            };
            session(&words)?.ask(Op::Theme { dark, keep: true })?;
            Ok("Done. It stays until `theme own` or the end of the application\n".into())
        }
        other => Err(format!(
            "There is no command {other:?}. See sagui-inspect --help."
        )),
    }
}

/// Starts a program whose windows do not take the focus, and waits until it can be
/// inspected. The program goes on running.
fn start(mut args: Vec<String>) -> Result<String, String> {
    if args.first().is_some_and(|a| a == "--") {
        args.remove(0);
    }
    if args.is_empty() {
        return Err(
            "Say what to start: sagui-inspect run -- cargo run --features sagui/inspect".into(),
        );
    }
    let known: Vec<u32> = apps().iter().map(|c| c.pid).collect();
    // Not to our own output: it may be closed while the application still writes to it,
    // and whoever waits for its end would wait for the application.
    let log = std::env::temp_dir().join(format!("sagui-inspect-{}.log", std::process::id()));
    let file = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let copy = file.try_clone().map_err(|e| e.to_string())?;
    keep_output_to_ourselves();
    let mut child = Command::new(&args[0])
        .args(&args[1..])
        .env("SAGUI_INSPECT_BACKGROUND", "1")
        .stdin(std::process::Stdio::null())
        .stdout(copy)
        .stderr(file)
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", args[0]))?;
    // A first build can take minutes.
    let until = Instant::now() + Duration::from_secs(600);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(150));
        if let Some(card) = apps().into_iter().find(|c| !known.contains(&c.pid)) {
            // Its window needs a moment more.
            let pick = Pick {
                pid: Some(card.pid),
                app: None,
                look: false,
            };
            for _ in 0..50 {
                if let Ok(status) = pick.open().and_then(|mut s| s.status())
                    && status.windows.iter().any(|w| w.width > 0.0)
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            return Ok(format!(
                "{} is running, pid {}. Its output goes to {}\n",
                card.app,
                card.pid,
                log.display()
            ));
        }
        if let Ok(Some(status)) = child.try_wait() {
            let said = std::fs::read_to_string(&log).unwrap_or_default();
            let lines: Vec<&str> = said.lines().collect();
            let end = lines[lines.len().saturating_sub(60)..].join("\n");
            return Err(format!(
                "{end}\nThe program ended before it could be inspected ({status})."
            ));
        }
    }
    Err(
        "The application cannot be inspected after 10 minutes. Does it use the feature `inspect`?"
            .into(),
    )
}

/// Windows gives every program we start our own output as well, redirected or not. If that
/// is a pipe, its reader would wait until the application ends.
fn keep_output_to_ourselves() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: both take any handle and report one that is not valid as an error.
            unsafe { SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0) };
        }
    }
}
