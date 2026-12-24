//! The inspector window, itself a sagui application.

use crate::session::Pick;
use crate::watch::{self, News, Wish};
use sagui::core::host::ui_dispatcher;
use sagui::core::render::PaintCx;
use sagui::icons;
use sagui::prelude::*;
use sagui_inspect::protocol::{Details, Item, Performance, Problem, Status};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};

/// A widget of the application with those inside it.
#[derive(Debug, Clone, PartialEq)]
struct Node {
    id: String,
    label: String,
    children: Vec<Node>,
}

/// Nests the list, in which parents come first and say how deep they are.
fn nest(items: &[Item]) -> Vec<Node> {
    fn take(items: &[Item], at: &mut usize, depth: usize) -> Vec<Node> {
        let mut out = Vec::new();
        while let Some(item) = items.get(*at).filter(|i| i.depth >= depth) {
            *at += 1;
            let name = if item.name.is_empty() {
                String::new()
            } else {
                format!(" {:?}", item.name)
            };
            out.push(Node {
                id: item.id.clone(),
                label: format!("{}{name}", item.kind),
                children: take(items, at, item.depth + 1),
            });
        }
        out
    }
    take(items, &mut 0, 0)
}

/// What the window shows, and the way to the thread that watches the application.
#[derive(Clone)]
struct State {
    status: RwSignal<Option<Status>>,
    trouble: RwSignal<Option<String>>,
    dir: RwSignal<String>,
    nodes: RwSignal<Vec<Node>>,
    details: RwSignal<Option<Details>>,
    problems: RwSignal<Vec<Problem>>,
    performance: RwSignal<Performance>,
    history: RwSignal<Vec<f64>>,
    selected: RwSignal<Option<String>>,
    /// What the application has as selected, to tell its changes from ours.
    theirs: RwSignal<Option<String>>,
    expanded: RwSignal<HashSet<String>>,
    page: RwSignal<Page>,
    /// The search and "All", kept while the application is built anew.
    query: RwSignal<String>,
    full: RwSignal<bool>,
    scroll: ScrollHandle,
    wishes: Rc<Sender<Wish>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Widgets,
    Problems,
    Performance,
}

impl State {
    fn new(wishes: Sender<Wish>) -> Self {
        Self {
            status: signal(None),
            trouble: signal(None),
            dir: signal(String::new()),
            nodes: signal(Vec::new()),
            details: signal(None),
            problems: signal(Vec::new()),
            performance: signal(Performance::default()),
            history: signal(Vec::new()),
            selected: signal(None),
            theirs: signal(None),
            expanded: signal(HashSet::new()),
            page: signal(Page::Widgets),
            query: signal(String::new()),
            full: signal(false),
            scroll: scroll_handle(),
            wishes: Rc::new(wishes),
        }
    }

    fn wish(&self, wish: Wish) {
        let _ = self.wishes.send(wish);
    }

    fn receive(&self, news: News) {
        if let Some(dir) = news.dir {
            self.dir.set(dir);
        }
        if let Some(items) = news.items {
            self.show_items(&items);
        }
        if let Some(details) = news.details {
            self.details.set_if_changed(details);
        }
        if let Some(problems) = news.problems {
            self.problems.set_if_changed(problems);
        }
        if let Some(p) = news.performance {
            if p.frames != self.performance.with_untracked(|old| old.frames) {
                self.history.update(|h| {
                    h.push(p.frame_ms);
                    if h.len() > 120 {
                        h.remove(0);
                    }
                });
            }
            self.performance.set_if_changed(p);
        }
        match news.status {
            Some(Ok(status)) => {
                self.trouble.set_if_changed(None);
                if status.selected != self.theirs.get_untracked() {
                    self.theirs.set(status.selected.clone());
                    if status.selected != self.selected.get_untracked() {
                        self.selected.set(status.selected.clone());
                        if let Some(id) = &status.selected {
                            self.page.set(Page::Widgets);
                            self.reveal(id);
                        }
                    }
                }
                self.status.set_if_changed(Some(status));
            }
            Some(Err(message)) => {
                self.trouble.set_if_changed(Some(message));
                self.status.set_if_changed(None);
                self.theirs.set_if_changed(None);
                self.selected.set_if_changed(None);
                self.details.set_if_changed(None);
                self.nodes.set_if_changed(Vec::new());
                self.problems.set_if_changed(Vec::new());
                self.history.set_if_changed(Vec::new());
            }
            None => {}
        }
    }

    fn show_items(&self, items: &[Item]) {
        let first = self.nodes.with_untracked(Vec::is_empty);
        self.nodes.set_if_changed(nest(items));
        // Rows of long lists stay closed.
        let mut inside: HashMap<usize, (String, usize)> = HashMap::new();
        let mut open = Vec::new();
        for i in items {
            if i.depth > 0
                && let Some((id, n)) = inside.get_mut(&(i.depth - 1))
            {
                *n += 1;
                if *n == 1 {
                    open.push(id.clone());
                }
            }
            inside.insert(i.depth, (i.id.clone(), 0));
        }
        if first {
            self.expanded.set(open.into_iter().collect());
        }
    }

    /// Opens what is around a widget and scrolls to it.
    fn reveal(&self, id: &str) {
        fn path(nodes: &[Node], id: &str, out: &mut Vec<String>) -> bool {
            nodes.iter().any(|n| {
                let found = n.id == id || path(&n.children, id, out);
                if found && n.id != id {
                    out.push(n.id.clone());
                }
                found
            })
        }
        let mut around = Vec::new();
        self.nodes
            .with_untracked(|nodes| path(nodes, id, &mut around));
        self.expanded.update(|open| open.extend(around));
        self.scroll.scroll_to_key(id.to_owned());
    }
}

pub fn open(pick: Pick) {
    App::new()
        .title("sagui inspector")
        .size(1000, 680)
        .run(move || view(pick));
}

fn view(pick: Pick) -> impl View {
    let (send, wishes) = channel();
    let state = State::new(send);
    let dispatcher = ui_dispatcher().expect("the window has a dispatcher");
    let news = {
        let state = state.clone();
        dispatcher.channel(64, move |news: News| state.receive(news))
    };
    std::thread::spawn(move || {
        // A window that is busy gets the next news instead.
        watch::run(pick, &wishes, |n| {
            !matches!(news.send(n), Err(SendError::Closed(_)))
        });
    });
    page(state)
}

fn page(state: State) -> impl View {
    // Our own choice in the tree or the list of problems goes to the application.
    Effect::new({
        let state = state.clone();
        move || {
            let mine = state.selected.get();
            if mine != state.theirs.get_untracked() {
                state.theirs.set(mine.clone());
                state.wish(Wish::Select(mine));
            }
        }
    });
    let body = {
        let state = state.clone();
        move |page: &Option<Page>| match page {
            None => waiting(state.clone()).boxed(),
            Some(Page::Widgets) => widgets(state.clone()).boxed(),
            Some(Page::Problems) => problems(state.clone()).boxed(),
            Some(Page::Performance) => performance(state.clone()).boxed(),
        }
    };
    let shown = {
        let (page, trouble) = (state.page, state.trouble);
        memo(move || trouble.with(Option::is_none).then(|| page.get()))
    };
    col![
        top(state.clone()),
        separator(),
        switch(shown, body).flex(1),
        separator(),
        bottom(state),
    ]
}

fn top(state: State) -> impl View {
    let picking = {
        let status = state.status;
        memo(move || status.with(|s| s.as_ref().is_some_and(|s| s.picking)))
    };
    let theme = signal("App's own");
    let outline = signal(true);
    Effect::new({
        let state = state.clone();
        let before = signal("App's own");
        move || {
            let now = theme.get();
            if before.get_untracked() != now {
                before.set(now);
                state.wish(Wish::Theme(match now {
                    "Light" => Some(false),
                    "Dark" => Some(true),
                    _ => None,
                }));
            }
        }
    });
    let count = state.problems;
    row![
        button(move || if picking.get() {
            "Click a widget in the app".to_owned()
        } else {
            "Pick".to_owned()
        })
        .icon(icons::SEARCH)
        .on_click({
            let state = state.clone();
            move || state.wish(Wish::Pick(!picking.with_untracked(|p| *p)))
        }),
        segmented(
            [Page::Widgets, Page::Problems, Page::Performance],
            state.page
        )
        .label(move |p| match p {
            Page::Widgets => "Widgets",
            Page::Problems => "Problems",
            Page::Performance => "Performance",
        })
        .accessible_label("Page"),
        show(
            move || count.with(|p| !p.is_empty()),
            badge(move || count.with(|p| p.len().to_string())).tone(BadgeTone::Danger)
        ),
        spacer(),
        checkbox("Outline in app", outline).on_change({
            let state = state.clone();
            move |on| state.wish(Wish::Outline(on))
        }),
        select_of(signal(vec!["App's own", "Light", "Dark"]))
            .accessible_label("Theme of the app")
            .selected(Binding::new(
                move || Some(theme.get()),
                move |t| theme.set(t.unwrap_or("App's own"))
            ))
            .width(130),
    ]
    .gap(10)
    .align(Alignment::Center)
    .padding(Insets::new(12.0, 8.0, 12.0, 8.0))
    .fill_width()
}

fn bottom(state: State) -> impl View {
    let says = {
        let (status, trouble) = (state.status, state.trouble);
        move || {
            if trouble.get().is_some() {
                return "Not connected".to_owned();
            }
            status.with(|s| {
                s.as_ref().map_or("Connecting".into(), |s| {
                    let windows: Vec<String> = s
                        .windows
                        .iter()
                        .map(|w| {
                            format!(
                                "{} {:.0} x {:.0} at {:.0}%, {}",
                                w.title,
                                w.width,
                                w.height,
                                w.scale * 100.0,
                                w.renderer
                            )
                        })
                        .collect();
                    format!("{}, pid {}:  {}", s.app, s.pid, windows.join("  |  "))
                })
            })
        }
    };
    let status = state.status;
    let count = memo(move || status.with(|s| s.as_ref().map_or(0, |s| s.windows.len())));
    let window = signal(0usize);
    row![
        label(says)
            .muted()
            .trimming(TextTrimming::CharacterEllipsis)
            .flex(1),
        // Which of its windows, if there are several.
        switch(count, {
            let state = state.clone();
            move |count| {
                let state = state.clone();
                if *count < 2 {
                    return spacer().flex(0).boxed();
                }
                segmented((0..*count).collect::<Vec<usize>>(), window)
                    .label(|i| {
                        ["1", "2", "3", "4", "5", "6", "7", "8", "9"]
                            .get(*i)
                            .copied()
                            .unwrap_or("more")
                    })
                    .accessible_label("Window of the app")
                    .on_change(move |i| state.wish(Wish::Window(i)))
                    .boxed()
            }
        }),
        button("Show app")
            .quiet()
            .enabled(move || count.get() > 0)
            .on_click(move || state.wish(Wish::Raise)),
    ]
    .gap(10)
    .align(Alignment::Center)
    .padding(Insets::new(12.0, 2.0, 12.0, 2.0))
    .fill_width()
}

/// In place of the page while there is no application.
fn waiting(state: State) -> impl View {
    let trouble = state.trouble;
    col![
        spacer(),
        card(
            col![
                text("Waiting for the application").heading(),
                text(move || trouble.get().unwrap_or_default()).wrap(),
                text("This window connects by itself once it runs.")
                    .muted()
                    .wrap(),
            ]
            .gap(8),
        )
        .padding(20)
        .max_width(460.0),
        spacer(),
    ]
    .align(Alignment::Center)
    .fill_width()
}

fn widgets(state: State) -> impl View {
    let (query, full) = (state.query, state.full);
    let bad = {
        let problems = state.problems;
        memo(move || problems.with(|p| p.iter().map(|p| p.target.clone()).collect::<HashSet<_>>()))
    };
    // The tree drops the selection of a widget it does not list, such as one that has just
    // come. The application's selection stays.
    let row = signal(state.selected.get_untracked());
    let chosen = state.selected;
    Effect::new(move || {
        row.set_if_changed(chosen.get());
    });
    Effect::new(move || {
        if let Some(id) = row.get() {
            chosen.set_if_changed(Some(id));
        }
    });
    let left = col![
        row![
            text_input(query)
                .accessible_label("Search widgets")
                .placeholder("Search widgets")
                .icon(icons::SEARCH)
                .flex(1),
            checkbox("All", full)
                .tooltip("Also layout containers")
                .on_change({
                    let state = state.clone();
                    move |on| state.wish(Wish::Full(on))
                }),
        ]
        .gap(10)
        .align(Alignment::Center)
        .fill_width(),
        tree(state.nodes, |n: &Node| n.id.clone())
            .children(|n| &n.children)
            .label(|n| &n.label)
            .selected(row)
            .expanded(state.expanded)
            .filter_text(query)
            .scroll_handle(state.scroll)
            .trailing(move |row| {
                let key = row.key;
                show(
                    move || bad.with(|b| b.contains(&key)),
                    icon(icons::TRIANGLE_ALERT).accessible_label("Has a problem"),
                )
            })
            .empty(|| text("No widgets").muted())
            .accessible_label("Widgets")
            .flex(1),
    ]
    .gap(8)
    .padding(12);
    hsplitter(signal(0.5), left, side(state))
}

/// Everything about the selected widget.
fn side(state: State) -> impl View {
    let details = state.details;
    switch(details, move |d| match d {
        Some(d) => facts(&state, d).boxed(),
        None => empty_state("No widget selected")
            .icon(icons::SEARCH)
            .description("Choose one in the tree, or press Pick and click it in the app.")
            .boxed(),
    })
}

fn facts(state: &State, d: &Details) -> impl View + use<> {
    let place = d.item.source.clone();
    let mention = {
        let at = place
            .as_ref()
            .map_or(String::new(), |s| format!(" made at {s}"));
        format!("the {} ({}){at}", d.item.line(), d.item.id)
    };
    let heading = if d.item.name.is_empty() {
        d.item.kind.clone()
    } else {
        format!("{} {:?}", d.item.kind, d.item.name)
    };
    let file = place
        .as_ref()
        .map(|s| absolute(&state.dir.get_untracked(), s));
    let sections = d
        .sections
        .iter()
        .map(|(title, facts)| {
            let rows: Vec<AnyView> = facts
                .iter()
                .map(|(name, value)| fact(name, value).boxed())
                .collect();
            col![text(title.clone()).heading(), many(rows).gap(4)]
                .gap(6)
                .boxed()
        })
        .collect::<Vec<_>>();
    let problems = d
        .problems
        .iter()
        .map(|p| finding(p).boxed())
        .collect::<Vec<_>>();
    let inside: Vec<AnyView> = d
        .path
        .iter()
        .rev()
        .skip(1)
        .take(8)
        .map(|(id, name)| {
            let (id, selected) = (id.clone(), state.selected);
            button(name.clone())
                .link()
                .on_click(move || selected.set(Some(id.clone())))
                .boxed()
        })
        .collect();
    scroll(
        col![
            text(heading).title().wrap(),
            text(place.clone().unwrap_or_else(|| "made inside sagui".into()))
                .muted()
                .wrap()
                .selectable(true),
            wrap_panel((
                button("Open source")
                    .icon(icons::CODE)
                    .enabled(file.is_some())
                    .on_click(move || {
                        if let Some(file) = &file {
                            edit(file);
                        }
                    }),
                button("Copy for AI")
                    .icon(icons::COPY)
                    .tooltip("Copies which widget this is, to paste into a request")
                    .on_click_with(move |cx| cx.clipboard_set(&mention)),
            ))
            .spacing(8),
            many(problems).gap(8),
            many(sections).gap(16),
            text("Inside").heading(),
            many(inside).gap(2),
        ]
        .gap(12)
        .padding(16),
    )
}

fn many(views: Vec<AnyView>) -> sagui::widgets::StackPanel<Vec<AnyView>> {
    sagui::widgets::vstack(views)
}

fn fact(name: &str, value: &str) -> impl View + use<> {
    row![
        text(name.to_owned()).muted().width(110),
        text(value.to_owned()).wrap().selectable(true).flex(1),
    ]
    .gap(8)
    .fill_width()
}

fn finding(p: &Problem) -> impl View + use<> {
    row![
        icon(icons::TRIANGLE_ALERT).accessible_label("Problem"),
        col![
            text(format!("{} {}", p.widget, p.what)).wrap(),
            text(p.fix.clone()).muted().wrap(),
        ]
        .gap(2)
        .flex(1),
    ]
    .gap(10)
    .fill_width()
}

fn problems(state: State) -> impl View {
    let (all, selected) = (state.problems, state.selected);
    let chosen = signal(None::<String>);
    let key = |p: &Problem| format!("{} {} {}", p.kind, p.target, p.widget);
    Effect::new(move || {
        if let Some(chosen) = chosen.get()
            && let Some(target) = all.with_untracked(|all| {
                all.iter()
                    .find(|p| key(p) == chosen)
                    .map(|p| p.target.clone())
            })
        {
            selected.set(Some(target));
        }
    });
    hsplitter(
        signal(0.6),
        col![
            table(all, move |p: &Problem| key(p))
                .columns([
                    Column::computed("Problem", |p: &Problem| format!("{} {}", p.widget, p.what))
                        .wrap()
                        .flex(3),
                    Column::computed("Source", |p: &Problem| {
                        // The folder is in the details beside it.
                        let source = p.source.as_deref().unwrap_or("");
                        source.rsplit('/').next().unwrap_or(source).to_owned()
                    })
                    .flex(2),
                ])
                .selected(chosen)
                .empty(|| {
                    empty_state("No problems found")
                        .icon(icons::CIRCLE_CHECK)
                        .description(
                            "Nothing is cut off, covered or out of reach at this window size.",
                        )
                })
                .accessible_label("Problems")
                .flex(1),
        ]
        .padding(12),
        side(state),
    )
}

fn performance(state: State) -> impl View {
    let (p, history) = (state.performance, state.history);
    let line = move |name: &'static str, value: fn(&Performance) -> String| {
        row![
            text(name).muted().width(150),
            text(move || p.with(value)).flex(1)
        ]
        .gap(8)
        .fill_width()
    };
    scroll(
        col![
            text("Frames").heading(),
            line("Drawn", |p| p.frames.to_string()),
            line("A second", |p| format!("{:.0}", p.fps)),
            line("One frame", |p| format!("{:.2} ms, 95 of 100 under {:.2} ms", p.frame_ms, p.p95_ms)),
            text("The last frame").heading(),
            line("Layout", |p| format!("{:.2} ms", p.layout_ms)),
            line("Paint", |p| format!("{:.2} ms", p.paint_ms)),
            line("Render", |p| format!("{:.2} ms", p.render_ms)),
            text("Content").heading(),
            line("Widgets", |p| p.widgets.to_string()),
            line("Drawing commands", |p| format!("{}, {} of them text", p.commands, p.texts)),
            text("Time of recent frames").heading(),
            custom_paint(480.0, 80.0, move |cx: &mut PaintCx<'_>, area: Rect| {
                let theme = *cx.theme();
                history.with(|h| {
                    let top = h.iter().copied().fold(16.7, f64::max);
                    let step = area.width() / 120.0;
                    for (i, ms) in h.iter().enumerate() {
                        let x = area.x0 + i as f64 * step;
                        let bar = Rect::new(x, area.y1 - area.height() * ms / top, x + step * 0.8, area.y1);
                        cx.fill_rect(bar, if *ms > 16.7 { theme.colors.danger } else { theme.colors.accent });
                    }
                });
            }),
            text("Red is over 16.7 ms, too slow for 60 frames a second. A debug build is much slower than a release.").muted().wrap(),
        ]
        .gap(8)
        .padding(20),
    )
}

/// A source line in full, if it is relative to where the application was started or to a
/// folder above it.
fn absolute(dir: &str, source: &str) -> String {
    let (file, line) = source.rsplit_once(':').unwrap_or((source, "1"));
    let mut base = Some(PathBuf::from(dir));
    while let Some(at) = base {
        let full = at.join(file);
        if full.is_file() {
            return format!("{}:{line}", full.display());
        }
        base = at.parent().map(PathBuf::from);
    }
    source.to_owned()
}

/// Opens the editor of `SAGUI_EDITOR`, or VS Code.
fn edit(place: &str) {
    let editor = std::env::var("SAGUI_EDITOR")
        .unwrap_or_else(|_| if cfg!(windows) { "code.cmd" } else { "code" }.into());
    let mut words = editor.split_whitespace();
    let Some(program) = words.next() else { return };
    let mut command = std::process::Command::new(program);
    command.args(words);
    if program.starts_with("code") || program.starts_with("cursor") {
        command.arg("-g");
    }
    if command.arg(place).spawn().is_err() {
        eprintln!("sagui-inspect: cannot start {editor}. Set SAGUI_EDITOR.");
    }
}
