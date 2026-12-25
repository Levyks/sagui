//! The inspector window, itself a sagui application.

use crate::session::Pick;
use crate::watch::{self, News, Wish};
use sagui::core::host::{system_dark, ui_dispatcher};
use sagui::core::render::PaintCx;
use sagui::core::style::{FontFamily, FontSpec, FontWeight};
use sagui::icons;
use sagui::prelude::*;
use sagui::widgets::syntax::{TokenKind, token_color};
use sagui::widgets::{Run, hstack, markup_text_block};
use sagui_inspect::protocol::{Details, Item, Performance, Problem, Status};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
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
            // All that the row shows and that does not change all the time, so that the
            // search finds it.
            let mut label = item.kind.clone();
            if !item.name.is_empty() {
                label += &format!(" {:?}", item.name);
            }
            label += &format!(" {}", item.id);
            if let Some(source) = &item.source {
                label += &format!(" {}", file_of(source));
            }
            out.push(Node {
                id: item.id.clone(),
                label,
                children: take(items, at, item.depth + 1),
            });
        }
        out
    }
    take(items, &mut 0, 0)
}

/// The last part of a path.
fn file_of(source: &str) -> &str {
    source.rsplit(['/', '\\']).next().unwrap_or(source)
}

/// Small and tight, since a developer reads much at once and has a mouse.
fn dense() -> Theme {
    Theme::sagui()
        .density(Density::Compact)
        .radius(3.0)
        .configure(|t| {
            t.metrics.control_height = 22.0;
            t.metrics.row_height = 19.0;
            t.metrics.icon_size = 12.0;
            t.metrics.check_size = 13.0;
            t.metrics.gap_label = 4.0;
            t.button.height = 22.0;
            t.button.padding_x = 7.0;
            t.button.padding_y = 2.0;
            t.input.height = 22.0;
            t.input.padding_x = 6.0;
            t.input.padding_y = 2.0;
            t.check.size = 13.0;
            t.check.gap = 3.0;
            t.container.radius = 0.0;
            t.row.height = 19.0;
            t.row.radius = 0.0;
            t.row.padding_x = 4.0;
            t.floating.padding = 2.0;
            t.floating.row_height = 22.0;
            for style in [
                &mut t.typography.body,
                &mut t.typography.label,
                &mut t.typography.code,
            ] {
                style.size = 12.0;
                style.line_height = 16.0;
            }
            t.typography.heading.size = 12.0;
            t.typography.heading.line_height = 16.0;
            t.typography.caption.size = 11.0;
            t.typography.caption.line_height = 14.0;
        })
}

const MONO: f64 = 12.0;

/// Colours as in an editor, for the light or dark window.
#[derive(Clone, Copy)]
struct Ink(Memo<bool>);

impl Ink {
    fn theme(self) -> Theme {
        if self.0.get() {
            dense().dark()
        } else {
            dense().light()
        }
    }

    fn of(self, kind: TokenKind) -> Color {
        token_color(kind, &self.theme())
    }

    fn run(self, kind: TokenKind, text: impl Into<String>) -> Run {
        Run::new(text).monospace().color(self.of(kind))
    }

    fn muted(self, text: impl Into<String>) -> Run {
        Run::new(text).monospace().color(self.theme().colors.muted)
    }

    fn runs(self, words: Vec<(Option<TokenKind>, String)>) -> Vec<Run> {
        words
            .into_iter()
            .map(|(kind, word)| match kind {
                Some(kind) => self.run(kind, word),
                None => self.muted(word),
            })
            .collect()
    }
}

/// A widget as one line of code, `input "Name" = "Ada"`, with a colour for each part.
fn words(item: &Item) -> Vec<(Option<TokenKind>, String)> {
    let mut words = vec![(Some(TokenKind::Tag), item.kind.clone())];
    if !item.name.is_empty() {
        words.push((Some(TokenKind::StringLit), format!(" {:?}", item.name)));
    }
    if let Some(value) = &item.value {
        words.push((None, " =".into()));
        words.push((Some(TokenKind::AttrValue), format!(" {value:?}")));
    }
    words
}

/// The same with size, id and states. What does not fit in the row is cut, and shown in
/// full beside the tree.
fn line(ink: Ink, item: &Item) -> impl View + use<> {
    let [x0, y0, x1, y1] = item.bounds;
    let mut words = words(item);
    words.push((
        None,
        format!("  {:.0}x{:.0} {} ", x1 - x0, y1 - y0, item.id),
    ));
    for state in &item.state {
        words.push((Some(TokenKind::AttrName), format!(" {state}")));
    }
    let labels: Vec<AnyView> = words
        .into_iter()
        .map(|(kind, word)| {
            label(word)
                .monospace()
                .font_size(MONO)
                .color(move || kind.map_or_else(|| ink.theme().colors.muted, |k| ink.of(k)))
                .boxed()
        })
        .collect();
    hstack(labels).clip_to_bounds(true)
}

/// What the window shows, and the way to the thread that watches the application.
#[derive(Clone)]
struct State {
    status: RwSignal<Option<Status>>,
    trouble: RwSignal<Option<String>>,
    dir: RwSignal<String>,
    nodes: RwSignal<Vec<Node>>,
    /// The same widgets by id, with what changes often.
    items: RwSignal<HashMap<String, Item>>,
    /// Headings that are folded.
    folded: RwSignal<HashSet<String>>,
    ink: Ink,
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
    /// Selected before the tree listed it.
    unseen: RwSignal<Option<String>>,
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
            items: signal(HashMap::new()),
            folded: signal(HashSet::new()),
            ink: Ink(system_dark()),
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
            unseen: signal(None),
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
        self.items
            .set_if_changed(items.iter().map(|i| (i.id.clone(), i.clone())).collect());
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
        if let Some(id) = self.unseen.get_untracked() {
            self.reveal(&id);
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
        let known = self.items.with_untracked(|items| items.contains_key(id));
        self.unseen.set_if_changed((!known).then(|| id.to_owned()));
        self.expanded.update(|open| open.extend(around));
        self.scroll.scroll_to_key(id.to_owned());
    }
}

pub fn open(pick: Pick) {
    App::new()
        .title("sagui inspector")
        .theme(dense())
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
        .tooltip("Then click a widget in the app")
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
        button("Show app")
            .quiet()
            .enabled({
                let status = state.status;
                move || status.with(Option::is_some)
            })
            .on_click({
                let state = state.clone();
                move || state.wish(Wish::Raise)
            }),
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
            .width(96),
    ]
    .gap(6)
    .align(Alignment::Center)
    .padding(Insets::new(4.0, 3.0, 4.0, 3.0))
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
    ]
    .gap(6)
    .align(Alignment::Center)
    .padding(Insets::new(6.0, 1.0, 6.0, 1.0))
    .fill_width()
}

/// In place of the page while there is no application.
fn waiting(state: State) -> impl View {
    let trouble = state.trouble;
    empty_state("Waiting for the application").description(move || {
        format!(
            "{} This window connects by itself once it runs.",
            trouble.get().unwrap_or_default()
        )
    })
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
    let nodes = state.nodes;
    Effect::new(move || {
        // Again with each new tree: it may list the widget only now.
        nodes.with(|_| ());
        row.set_if_changed(chosen.get());
    });
    Effect::new(move || {
        if let Some(id) = row.get() {
            chosen.set_if_changed(Some(id));
        }
    });
    let (items, ink) = (state.items, state.ink);
    let left = col![
        row![
            text_input(query)
                .accessible_label("Search widgets")
                .placeholder("Search by name, kind, id or file")
                .flex(1),
            checkbox("All", full)
                .tooltip("Also what widgets are made of")
                .on_change({
                    let state = state.clone();
                    move |on| state.wish(Wish::Full(on))
                }),
        ]
        .gap(8)
        .align(Alignment::Center)
        .padding(Insets::new(4.0, 3.0, 6.0, 3.0))
        .fill_width(),
        separator(),
        tree(state.nodes, |n: &Node| n.id.clone())
            .children(|n| &n.children)
            .label(|n| &n.label)
            .selected(row)
            .expanded(state.expanded)
            .filter_text(query)
            .scroll_handle(state.scroll)
            .row(move |row| {
                let key = row.key;
                let item = memo(move || items.with(|items| items.get(&key).cloned()));
                switch(item, move |item| match item {
                    Some(item) => line(ink, item).boxed(),
                    None => spacer().boxed(),
                })
            })
            .trailing(move |row| {
                let (key, id) = (row.key.clone(), row.key);
                row![
                    show(
                        move || bad.with(|b| b.contains(&key)),
                        icon(icons::TRIANGLE_ALERT).accessible_label("Has a problem"),
                    ),
                    label(move || items.with(|items| {
                        items
                            .get(&id)
                            .and_then(|i| i.source.as_deref())
                            .map_or(String::new(), |s| file_of(s).to_owned())
                    }))
                    .monospace()
                    .font_size(MONO)
                    .muted(),
                ]
                .gap(4)
                .padding(Insets::new(8.0, 0.0, 0.0, 0.0))
                .align(Alignment::Center)
            })
            .empty(|| text("No widgets").muted())
            .accessible_label("Widgets")
            .flex(1),
        separator(),
        path(&state),
    ];
    hsplitter(signal(0.6), left, side(state))
}

/// From the window down to the selected widget. Each part selects.
fn path(state: &State) -> impl View + use<> {
    let (details, selected, ink) = (state.details, state.selected, state.ink);
    markup_text_block(move || {
        details.with(|d| {
            let Some(d) = d else {
                return vec![ink.muted("Nothing selected")];
            };
            let mut runs = Vec::new();
            let last = d.path.len().saturating_sub(1);
            for (i, (id, name)) in d.path.iter().enumerate() {
                if i > 0 {
                    runs.push(ink.muted(" > "));
                }
                if i == last {
                    runs.push(ink.run(TokenKind::Tag, name.clone()).bold());
                } else {
                    let id = id.clone();
                    runs.push(
                        ink.run(TokenKind::Tag, name.clone())
                            .link(move |_| selected.set(Some(id.clone()))),
                    );
                }
            }
            runs
        })
    })
    .font_size(MONO - 1.0)
    .padding(Insets::new(6.0, 3.0, 6.0, 3.0))
    .fill_width()
}

/// Everything about the selected widget.
fn side(state: State) -> impl View {
    let details = state.details;
    switch(details, move |d| match d {
        Some(d) => facts(&state, d).boxed(),
        None => empty_state("No widget selected")
            .description("Choose one in the tree, or press Pick and click it in the app.")
            .boxed(),
    })
}

fn facts(state: &State, d: &Details) -> impl View + use<> {
    let ink = state.ink;
    let place = d.item.source.clone();
    let mention = {
        let at = place
            .as_ref()
            .map_or(String::new(), |s| format!(" made at {s}"));
        format!("the {} ({}){at}", d.item.line(), d.item.id)
    };
    let file = place
        .as_ref()
        .and_then(|s| absolute(&state.dir.get_untracked(), s));
    let mut parts: Vec<AnyView> = Vec::new();
    if !d.problems.is_empty() {
        let found = d.problems.iter().map(|p| finding(ink, p).boxed()).collect();
        parts.push(fold(state, "Problems", many(found).gap(4)).boxed());
    }
    for (title, facts) in &d.sections {
        let mut rows: Vec<AnyView> = Vec::new();
        if title == "Layout" {
            rows.push(boxes(ink, d).boxed());
        }
        rows.extend(
            facts
                .iter()
                .map(|(name, value)| fact(ink, name, value).boxed()),
        );
        parts.push(fold(state, title, many(rows)).boxed());
    }
    let head = {
        let mut item = d.item.clone();
        // Said in full below.
        item.value = None;
        let id = item.id.clone();
        markup_text_block(move || {
            let mut runs = ink.runs(words(&item));
            runs.push(ink.muted(format!(" {id}")));
            runs
        })
        .font_size(MONO)
    };
    col![
        row![
            head.flex(1),
            icon_button(icons::COPY, "Copy for AI")
                .quiet()
                .tooltip("Copies which widget this is, to paste into a request")
                .on_click_with(move |cx| cx.clipboard_set(&mention)),
        ]
        .align(Alignment::Center)
        .padding(Insets::new(8.0, 2.0, 4.0, 0.0))
        .fill_width(),
        button(place.unwrap_or_else(|| "made inside sagui".into()))
            .link()
            .tooltip("Open source")
            .enabled(file.is_some())
            .padding(Insets::new(8.0, 0.0, 8.0, 0.0))
            .on_click(move || {
                if let Some((file, line)) = &file {
                    edit(file, *line);
                }
            }),
        separator(),
        scroll(many(parts)).flex(1),
    ]
}

fn many(views: Vec<AnyView>) -> sagui::widgets::StackPanel<Vec<AnyView>> {
    sagui::widgets::vstack(views)
}

/// A heading that hides what is below it, for this and every other widget.
fn fold(
    state: &State,
    title: &str,
    content: sagui::widgets::StackPanel<Vec<AnyView>>,
) -> impl View + use<> {
    let (folded, key, title) = (state.folded, title.to_owned(), title.to_owned());
    let open = {
        let key = key.clone();
        memo(move || folded.with(|f| !f.contains(&key)))
    };
    col![
        row![switch(open, move |open| {
            let key = key.clone();
            button(title.clone())
                .quiet()
                .icon(if *open {
                    icons::CHEVRON_DOWN
                } else {
                    icons::CHEVRON_RIGHT
                })
                .padding(Insets::new(4.0, 1.0, 6.0, 1.0))
                .on_click(move || {
                    folded.update(|f| {
                        if !f.remove(&key) {
                            f.insert(key.clone());
                        }
                    });
                })
        })],
        show(open, content.padding(Insets::new(8.0, 0.0, 8.0, 4.0))),
        separator(),
    ]
    .fill_width()
}

/// The widget and its content, drawn as boxes with their sizes.
fn boxes(ink: Ink, d: &Details) -> impl View + use<> {
    let size = {
        let [x0, y0, x1, y1] = d.item.bounds;
        (x1 - x0, y1 - y0)
    };
    // "10 left, 30 top, 394 right, 8 bottom"
    let around: Vec<f64> = d
        .sections
        .iter()
        .flat_map(|(_, facts)| facts)
        .find(|(name, _)| name == "around content")
        .map(|(_, value)| {
            value
                .split(", ")
                .filter_map(|part| part.split(' ').next()?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    custom_paint(240.0, 92.0, move |cx: &mut PaintCx<'_>, area: Rect| {
        let theme = *cx.theme();
        let font = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
        let say = |cx: &mut PaintCx<'_>, text: String, at: Point| {
            // Every character of the font is as wide.
            let wide = text.chars().count() as f64 * 11.0 * 0.55;
            cx.draw_text_styled(
                text,
                Point::new(at.x - wide / 2.0, at.y - 7.0),
                11.0,
                font.clone(),
                theme.colors.text,
            );
        };
        let outer = Rect::new(area.x0 + 0.5, area.y0 + 4.5, area.x0 + 239.5, area.y1 - 4.5);
        let line = ink.of(TokenKind::Tag);
        cx.fill_rect(outer, line.with_alpha(28));
        cx.stroke_rect(outer, line, 1.0);
        let what = format!("{:.0} x {:.0}", size.0, size.1);
        let [left, top, right, bottom] = around[..] else {
            say(cx, what, outer.center());
            return;
        };
        let inner = Rect::new(
            outer.x0 + 44.0,
            outer.y0 + 20.0,
            outer.x1 - 44.0,
            outer.y1 - 20.0,
        );
        let content = ink.of(TokenKind::StringLit);
        cx.fill_rect(inner, content.with_alpha(28));
        cx.stroke_rect(inner, content, 1.0);
        let middle = inner.center();
        say(cx, what, middle);
        say(cx, format!("{left}"), Point::new(outer.x0 + 22.0, middle.y));
        say(
            cx,
            format!("{right}"),
            Point::new(outer.x1 - 22.0, middle.y),
        );
        say(cx, format!("{top}"), Point::new(middle.x, outer.y0 + 10.0));
        say(
            cx,
            format!("{bottom}"),
            Point::new(middle.x, outer.y1 - 10.0),
        );
    })
    .accessible_label("Size of the widget and room around its content")
}

fn fact(ink: Ink, name: &str, value: &str) -> impl View + use<> {
    row![
        text(format!("{name}:"))
            .monospace()
            .font_size(MONO)
            .color(move || ink.of(TokenKind::AttrName)),
        text(value.to_owned())
            .monospace()
            .font_size(MONO)
            .wrap()
            .selectable(true)
            .flex(1),
    ]
    .gap(7)
    .fill_width()
}

fn finding(ink: Ink, p: &Problem) -> impl View + use<> {
    let (widget, what, fix) = (p.widget.clone(), p.what.clone(), p.fix.clone());
    col![
        text(format!("{widget} {what}"))
            .font_size(MONO)
            .color(move || ink.theme().colors.danger)
            .selectable(true)
            .wrap(),
        text(fix).font_size(MONO).muted().wrap(),
    ]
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
                    Column::text("Kind", |p: &Problem| p.kind.as_str()).width(80.0),
                    Column::text("Widget", |p: &Problem| p.widget.as_str()).flex(3),
                    Column::text("What", |p: &Problem| p.what.as_str()).flex(4),
                    Column::computed("Source", |p: &Problem| {
                        file_of(p.source.as_deref().unwrap_or("")).to_owned()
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
        ],
        side(state),
    )
}

fn performance(state: State) -> impl View {
    let (p, history) = (state.performance, state.history);
    let line = move |name: &'static str, value: fn(&Performance) -> String| {
        row![
            text(name).monospace().muted().width(130),
            text(move || p.with(value)).monospace().flex(1)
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
            custom_paint(600.0, 120.0, move |cx: &mut PaintCx<'_>, area: Rect| {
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
        .gap(2)
        .padding(8),
    )
}

/// The file of a source line, if it is there, and the line. The text comes from the
/// application, so nothing else of it reaches the editor.
fn absolute(dir: &str, source: &str) -> Option<(PathBuf, u32)> {
    let (file, line) = source.rsplit_once(':')?;
    let line = line.parse().ok()?;
    // A path on another computer, which only looking at would sign in to. And what an
    // editor takes for an option.
    let odd = |path: &str| {
        path.starts_with(['-', '+'])
            || path.replace('/', "\\").starts_with("\\\\")
            || path.chars().any(char::is_control)
    };
    if odd(file) || odd(dir) || !Path::new(dir).is_absolute() {
        return None;
    }
    // Relative to where the application was started, or to a folder above it.
    Path::new(dir)
        .ancestors()
        .map(|base| base.join(file))
        .find(|full| full.is_file())
        .map(|full| (full, line))
}

/// Opens the editor of `SAGUI_EDITOR`, or VS Code.
fn edit(file: &Path, line: u32) {
    let editor = std::env::var("SAGUI_EDITOR")
        .unwrap_or_else(|_| if cfg!(windows) { "code.cmd" } else { "code" }.into());
    let mut words = editor.split_whitespace();
    let Some(program) = words.next() else { return };
    let mut command = std::process::Command::new(program);
    command.args(words);
    if program.starts_with("code") || program.starts_with("cursor") {
        command.arg("-g");
    }
    let place = format!("{}:{line}", file.display());
    if command.arg(place).spawn().is_err() {
        eprintln!("sagui-inspect: cannot start {editor}. Set SAGUI_EDITOR.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_that_is_there_reaches_the_editor() {
        let here = env!("CARGO_MANIFEST_DIR");
        let (file, line) = absolute(here, "src/window.rs:12").unwrap();
        assert!(file.is_absolute() && file.is_file() && line == 12);
        // Also from a folder above, as cargo says it in a workspace.
        assert!(absolute(here, "crates/sagui-inspector/src/window.rs:1").is_some());
        for bad in [
            "src/window.rs",
            "src/window.rs:x",
            "src/window.rs:-1",
            "src/nothing.rs:1",
            "--install-extension=a:1",
            "+1:1",
            r"\\server\share\a.rs:1",
            "//server/share/a.rs:1",
            "src/window.rs --wait:1",
        ] {
            assert!(absolute(here, bad).is_none(), "{bad}");
        }
        assert!(absolute(r"\\server\share", "a.rs:1").is_none());
        assert!(absolute("", "src/window.rs:1").is_none());
    }
}
