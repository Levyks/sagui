//! An editor for a small drawing language. The picture follows as you type,
//! mistakes are listed and lead to their line, and files are tabs. The language
//! itself is in `turtle.rs`.
pub mod turtle;

use sagui::{
    icons,
    prelude::syntax::{CLike, Language},
    prelude::*,
    widget_prelude::PaintCx,
};
use std::collections::HashSet;
use turtle::{Drawing, Problem};

static RULES: CLike =
    CLike::EMPTY.keywords(turtle::WORDS).line_comment("#");
const TURTLE: Language = Language::c_like("turtle", &RULES).indent_after("{");

#[derive(Clone)]
struct File {
    name: String,
    text: String,
    saved: String,
}

impl File {
    fn new(name: &str, text: &str) -> Self {
        let text = text.replace('\r', "");
        Self { name: name.into(), saved: text.clone(), text }
    }
}

/// What the tree shows: a folder, or a file by name.
struct Entry {
    name: String,
    inside: Vec<Entry>,
}

#[derive(Clone, Copy)]
struct Studio {
    files: Signal<Vec<File>>,
    entries: Signal<Vec<Entry>>,
    tabs: Signal<Vec<String>>,
    current: Signal<Option<String>>,
    /// The handle of each open editor.
    editors: Signal<Vec<(String, TextHandle)>>,
    drawing: Memo<Drawing>,
    /// How much of the drawing is shown, in percent.
    until: Signal<f64>,
    finding: Signal<bool>,
    naming: Signal<bool>,
}

pub fn view() -> impl View {
    let files = signal(vec![
        File::new("flower.turtle", include_str!("files/flower.turtle")),
        File::new("snowflake.turtle", include_str!("files/snowflake.turtle")),
        File::new("spiral.turtle", include_str!("files/spiral.turtle")),
        File::new("tree.turtle", include_str!("files/tree.turtle")),
        File::new("guide.txt", include_str!("files/guide.txt")),
    ]);
    let current = signal(Some("flower.turtle".to_owned()));
    let studio = Studio {
        files,
        entries: signal(entries(&files.get())),
        tabs: signal(
            ["flower.turtle", "tree.turtle", "guide.txt"].map(String::from).to_vec(),
        ),
        current,
        editors: signal(Vec::new()),
        drawing: Memo::new(move || {
            let name = current.get().filter(|name| name.ends_with(".turtle"));
            files.with(|files| {
                match files.iter().find(|f| Some(&f.name) == name.as_ref()) {
                    Some(file) => turtle::draw(&file.text),
                    None => Drawing::default(),
                }
            })
        }),
        until: signal(100.0),
        finding: signal(false),
        naming: signal(false),
    };

    responsive(move |size| {
        let wide = Memo::new(move || size.get().width >= 760.0);
        col![
            switch(wide, move |wide| if *wide {
                hsplitter(
                    signal(0.19),
                    studio.explorer(),
                    hsplitter(signal(0.54), studio.editor(), studio.picture())
                        .min_first(260.0)
                        .min_second(200.0),
                )
                .min_first(150.0)
                .min_second(460.0)
                .boxed()
            } else {
                vsplitter(signal(0.42), studio.picture(), studio.editor()).boxed()
            })
            .flex(1),
            separator(),
            studio.status(wide),
            studio.palette(),
            dialog(studio.naming, move || studio.new_file())
                .title("New drawing")
                .width(320.0),
        ]
    })
}

fn entries(files: &[File]) -> Vec<Entry> {
    let file = |f: &File| Entry { name: f.name.clone(), inside: Vec::new() };
    let (drawings, others): (Vec<_>, Vec<_>) =
        files.iter().partition(|f| f.name.ends_with(".turtle"));
    let mut all = vec![Entry {
        name: "drawings".into(),
        inside: drawings.into_iter().map(file).collect(),
    }];
    all.extend(others.into_iter().map(file));
    all
}

impl Studio {
    fn open(self, name: &str) {
        if !self.tabs.with(|tabs| tabs.iter().any(|t| t == name)) {
            self.tabs.update(|tabs| tabs.push(name.to_owned()));
        }
        self.current.set(Some(name.to_owned()));
    }

    fn close(self, at: usize) {
        let gone = self.tabs.with(|tabs| tabs[at].clone());
        self.editors.update(|editors| editors.retain(|(name, _)| *name != gone));
        self.tabs.update(|tabs| {
            tabs.remove(at);
        });
        if self.current.get() == Some(gone) {
            self.current
                .set(self.tabs.with(|tabs| tabs.get(at.saturating_sub(1)).cloned()));
        }
    }

    fn file<T>(self, name: &str, read: impl Fn(&File) -> T) -> Option<T> {
        self.files.with(|files| files.iter().find(|f| f.name == name).map(read))
    }

    fn change(self, name: &str, change: impl Fn(&mut File)) {
        self.files
            .update(|files| files.iter_mut().filter(|f| f.name == name).for_each(change));
    }

    fn is_changed(self, name: &str) -> bool {
        self.file(name, |f| f.text != f.saved).unwrap_or(false)
    }

    fn handle(self) -> Option<TextHandle> {
        let current = self.current.get()?;
        self.editors.with(|editors| {
            editors.iter().find(|(name, _)| *name == current).map(|(_, h)| *h)
        })
    }

    fn save(self) -> UiAction {
        action("Save")
            .icon(icons::CHECK)
            .shortcut(KeyChord::ctrl(Key::Char('s')))
            .enabled(move || {
                self.current.get().is_some_and(|name| self.is_changed(&name))
            })
            .run(move || {
                if let Some(name) = self.current.get() {
                    self.change(&name, |f| f.saved = f.text.clone());
                }
            })
    }

    fn tidy(self) -> UiAction {
        action("Tidy the lines").keywords("format indent").run(move || {
            if let (Some(editor), Some(name)) = (self.handle(), self.current.get())
                && name.ends_with(".turtle")
                && let Some(text) = self.file(&name, |f| turtle::tidy(&f.text))
            {
                editor.replace_all(text);
            }
        })
    }

    fn explorer(self) -> impl View {
        col![
            row![
                text("Files").heading().flex(1),
                tooltip(
                    icon_button(icons::PLUS, "New drawing")
                        .quiet()
                        .on_click(move || self.naming.set(true)),
                    "New drawing",
                ),
            ]
            .align(Alignment::Center),
            tree(self.entries, |entry| entry.name.clone())
                .accessible_label("Files")
                .children(|entry| &entry.inside)
                .label(|entry| &entry.name)
                .icon(|entry| Some(if entry.name.contains('.') {
                    icons::FILE_TEXT
                } else {
                    icons::FOLDER
                }))
                .expanded(signal(HashSet::from(["drawings".to_owned()])))
                .selected(self.current)
                .activate_on_click()
                .on_activate(move |name| {
                    if name.contains('.') {
                        self.open(name);
                    }
                })
                .flex(1),
        ]
        .gap(8)
        .padding(10)
        .stretch()
    }

    fn editor(self) -> impl View {
        stack![
            show(
                move || self.tabs.with(|tabs| !tabs.is_empty()),
                keyed_tabs(
                    self.tabs,
                    self.current,
                    |name| name.clone(),
                    move |name| if self.is_changed(name) {
                        format!("{name} •")
                    } else {
                        name.clone()
                    },
                    move |name| self.page(name),
                )
                .closable(true)
                .on_close(move |at| self.close(at))
                .on_reorder(move |moved| {
                    self.tabs.update(|tabs| {
                        moved.apply(tabs, |name| name.clone());
                    });
                }),
            ),
            show(
                move || self.tabs.with(Vec::is_empty),
                empty_state("No file is open").icon(icons::FILE_TEXT).action(
                    button("Find a file").on_click(move || self.finding.set(true))
                ),
            ),
        ]
    }

    fn page(self, name: String) -> impl View {
        let editor = text_handle();
        editor.select(0..0);
        self.editors.update(|editors| {
            editors.retain(|(open, _)| *open != name);
            editors.push((name.clone(), editor));
        });
        let (read, write) = (name.clone(), name.clone());
        let text = Binding::new(
            move || self.file(&read, |f| f.text.clone()).unwrap_or_default(),
            move |text: String| self.change(&write, |f| f.text = text.clone()),
        );
        let drawing = name.ends_with(".turtle");
        col![
            code_box(text)
                .language(if drawing { TURTLE } else { syntax::PLAIN })
                .text_handle(editor)
                .accessible_label(name)
                .flex(1),
            show(
                move || drawing && self.drawing.with(|d| !d.problems.is_empty()),
                self.problems(),
            ),
        ]
        .stretch()
    }

    fn problems(self) -> impl View {
        col![for_each(
            move || self.drawing.with(|d| d
                .problems
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<Problem>>()),
            move |_, problem| {
                let line = problem.line;
                button(format!("Line {}: {}", line + 1, problem.text))
                    .icon(icons::TRIANGLE_ALERT)
                    .quiet()
                    .on_click(move || self.go_to(line))
            },
        )]
        .padding(4)
    }

    fn go_to(self, line: usize) {
        let (Some(editor), Some(name)) = (self.handle(), self.current.get()) else {
            return;
        };
        let Some(range) = self.file(&name, |f| {
            let start =
                f.text.split_inclusive('\n').take(line).map(str::len).sum::<usize>();
            let length = f.text[start..].lines().next().map_or(0, str::len);
            start..start + length
        }) else {
            return;
        };
        editor.select(range);
        editor.scroll_to_line(line);
    }

    fn picture(self) -> impl View {
        let count = move || self.drawing.with(|d| d.lines.len());
        col![
            custom_paint(4000.0, 4000.0, move |cx, area| {
                let part = self.until.get() / 100.0;
                self.drawing.with(|d| {
                    paint(cx, area, d, (d.lines.len() as f64 * part).ceil() as usize)
                });
            })
            .accessible_label("The drawing")
            .flex(1),
            row![
                slider(self.until, 0.0, 100.0)
                    .step(1.0)
                    .accessible_label("How much is drawn")
                    .fill_width()
                    .flex(1),
                text(move || format!(
                    "{} lines",
                    (count() as f64 * self.until.get() / 100.0).ceil()
                ))
                .caption()
                .muted(),
            ]
            .gap(12)
            .align(Alignment::Center)
            .padding(12),
        ]
        .stretch()
    }

    fn status(self, wide: Memo<bool>) -> impl View {
        let place = move || {
            let (Some(name), Some(editor)) = (self.current.get(), self.handle()) else {
                return String::new();
            };
            let at = editor.selection().end;
            self.file(&name, |f| {
                let before = f.text.get(..at).unwrap_or("");
                let line = before.matches('\n').count() + 1;
                let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
                format!("Line {line}, column {column}")
            })
            .unwrap_or_default()
        };
        row![
            button(self.save()).quiet(),
            icon_button(icons::UNDO, "Undo")
                .quiet()
                .enabled(move || self.handle().is_some_and(|h| h.can_undo()))
                .on_click(move || self.handle().iter().for_each(|h| h.undo())),
            icon_button(icons::REDO, "Redo")
                .quiet()
                .enabled(move || self.handle().is_some_and(|h| h.can_redo()))
                .on_click(move || self.handle().iter().for_each(|h| h.redo())),
            spacer(),
            show(wide, text(place).caption().muted()),
            button("Find")
                .quiet()
                .shortcut_hint("Ctrl+P")
                .on_click(move || self.finding.set(true)),
        ]
        .gap(4)
        .align(Alignment::Center)
        .padding(Insets::uniform_xy(8.0, 4.0))
    }

    fn palette(self) -> impl View {
        dyn_view(
            move || {
                self.files.with(|files| {
                    files.iter().map(|f| f.name.clone()).collect::<Vec<_>>()
                })
            },
            move |names| {
                let open = names.iter().cloned().map(|name| {
                    action(name.clone())
                        .icon(icons::FILE_TEXT)
                        .run(move || self.open(&name))
                });
                command_palette()
                    .group("Open", open.collect::<Vec<_>>())
                    .group(
                        "File",
                        [
                            action("New drawing")
                                .icon(icons::PLUS)
                                .run(move || self.naming.set(true)),
                            self.save(),
                            self.tidy(),
                        ],
                    )
                    .shortcut(KeyChord::ctrl(Key::Char('p')))
                    .open(self.finding)
            },
        )
    }

    fn new_file(self) -> impl View {
        let name = signal(String::new());
        let full = move |name: &str| format!("{}.turtle", name.trim());
        form![
            text_input(name).label("Name").required().validate(move |name| {
                if self.file(&full(name), |_| ()).is_some() {
                    Err("There is one with this name")
                } else if name.contains(['.', '/']) {
                    Err("Leave out dots and slashes")
                } else {
                    Ok(())
                }
            }),
            dialog_buttons((
                button("Cancel").on_click(move || self.naming.set(false)),
                submit_button("Create"),
            )),
        ]
        .gap(16)
        .on_submit(move || {
            let name = full(&name.get());
            self.files.update(|files| {
                files.push(File::new(
                    &name,
                    "repeat 4 {\n    forward 60\n    right 90\n}\n",
                ))
            });
            self.entries.set(self.files.with(|files| entries(files)));
            self.naming.set(false);
            self.open(&name);
        })
    }
}

/// Fits the whole drawing in `area`, and paints its first `count` lines.
fn paint(cx: &mut PaintCx<'_>, area: Rect, drawing: &Drawing, count: usize) {
    let colors = cx.theme().colors;
    let ends = || drawing.lines.iter().flat_map(|l| [l.from, l.to]);
    let least = |f: fn((f64, f64)) -> f64| ends().map(f).fold(f64::INFINITY, f64::min);
    let most = |f: fn((f64, f64)) -> f64| ends().map(f).fold(f64::NEG_INFINITY, f64::max);
    if drawing.lines.is_empty() {
        return;
    }
    let (x0, y0, x1, y1) = (least(|p| p.0), least(|p| p.1), most(|p| p.0), most(|p| p.1));
    let room = 24.0;
    let scale = ((area.width() - 2.0 * room) / (x1 - x0).max(1.0))
        .min((area.height() - 2.0 * room) / (y1 - y0).max(1.0))
        .clamp(0.0, 4.0);
    let place = |(x, y): (f64, f64)| {
        let middle = area.center();
        Point::new(
            middle.x + (x - (x0 + x1) / 2.0) * scale,
            middle.y + (y - (y0 + y1) / 2.0) * scale,
        )
    };
    for line in &drawing.lines[..count.min(drawing.lines.len())] {
        let color = match turtle::COLORS.iter().find(|(name, _)| **name == *line.color) {
            Some((_, hex)) if *hex != 0 => Color::from_hex(*hex),
            _ => colors.text,
        };
        cx.draw_line(place(line.from), place(line.to), color, line.width);
    }
}
