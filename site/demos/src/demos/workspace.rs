//! A small code browser: a tree of files, tabs that close and reorder,
//! highlighted source, a split that drags, and a command palette on Ctrl+P.
use sagui::{icons, prelude::*};
use std::collections::HashSet;

struct Entry {
    path: &'static str,
    text: Option<&'static str>,
    inside: Vec<Entry>,
}

fn folder(path: &'static str, inside: Vec<Entry>) -> Entry {
    Entry { path, text: None, inside }
}

fn file(path: &'static str, text: &'static str) -> Entry {
    Entry { path, text: Some(text), inside: Vec::new() }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

const FILES: [(&str, &str); 6] = [
    ("src/main.rs", include_str!("../lib.rs")),
    ("src/counter.rs", include_str!("counter.rs")),
    ("src/equalizer.rs", include_str!("equalizer.rs")),
    ("src/field_notes.rs", include_str!("field_notes.rs")),
    ("src/forms/text_input.rs", include_str!("text_input.rs")),
    ("Cargo.toml", include_str!("../../Cargo.toml")),
];

fn text_of(path: &str) -> &'static str {
    FILES.iter().find(|(p, _)| *p == path).map_or("", |(_, text)| text)
}

fn project() -> Vec<Entry> {
    let open = |path: &'static str| file(path, text_of(path));
    vec![
        folder("src", vec![
            folder("src/forms", vec![open("src/forms/text_input.rs")]),
            open("src/counter.rs"),
            open("src/equalizer.rs"),
            open("src/field_notes.rs"),
            open("src/main.rs"),
        ]),
        open("Cargo.toml"),
    ]
}

pub fn view() -> impl View {
    let tabs = signal(vec!["src/equalizer.rs", "src/counter.rs"]);
    let current = signal(Some("src/equalizer.rs"));
    let filter = signal(String::new());
    let split = signal(0.26);
    let finding = signal(false);
    let numbers = signal(true);

    let open = move |path: &'static str| {
        if !tabs.with(|t| t.contains(&path)) {
            tabs.update(|t| t.push(path));
        }
        current.set(Some(path));
    };
    let close = move |at: usize| {
        let gone = tabs.with(|t| t[at]);
        tabs.update(|t| {
            t.remove(at);
        });
        if current.get() == Some(gone) {
            current.set(tabs.with(|t| t.get(at.saturating_sub(1)).copied()));
        }
    };

    let files = col![
        text_input(filter)
            .placeholder("Filter files")
            .accessible_label("Filter files")
            .icon(icons::SEARCH)
            .clearable(true),
        tree(signal(project()), |entry| entry.path)
            .children(|entry| &entry.inside)
            .label(|entry| name(entry.path))
            .icon(|entry| Some(if entry.text.is_some() { icons::FILE_TEXT } else { icons::FOLDER }))
            .expanded(signal(HashSet::from(["src"])))
            .selected(current)
            .filter_text(filter)
            .activate_on_click()
            .on_activate(move |path| {
                if !text_of(path).is_empty() {
                    open(path);
                }
            })
            .flex(1),
    ]
    .gap(10)
    .padding(12)
    .stretch();

    let editor = stack![
        show(
            move || tabs.with(|t| !t.is_empty()),
            keyed_tabs(tabs, current, |path| *path, |path| name(path).to_owned(), move |path| {
                syntax_viewer(text_of(path).to_owned())
                    .language(if path.ends_with(".rs") { SyntaxLanguage::Rust } else { SyntaxLanguage::Plain })
                    .line_numbers(numbers)
            })
            .closable(true)
            .on_close(close)
            .on_reorder(move |moved| tabs.update(|t| { moved.apply(t, |path| *path); })),
        ),
        show(
            move || tabs.with(Vec::is_empty),
            empty_state("No file is open")
                .icon(icons::FILE_TEXT)
                .description("Choose one on the left, or press Ctrl+P.")
                .action(button("Find a file").on_click(move || finding.set(true))),
        ),
    ];

    col![
        hsplitter(split, files, editor).min_first(170.0).min_second(280.0).flex(1),
        separator(),
        row![
            text(move || current.get().unwrap_or("").to_owned()).caption().muted(),
            spacer(),
            text(move || match current.get() {
                Some(path) => format!("{} lines", text_of(path).lines().count()),
                None => String::new(),
            })
            .caption()
            .muted(),
            checkbox("Line numbers", numbers),
        ]
        .gap(16)
        .align(Alignment::Center)
        .padding(Insets::uniform_xy(14.0, 6.0)),
        command_palette()
            .group("Open", FILES.map(|(path, _)| {
                action(name(path)).icon(icons::FILE_TEXT).keywords(path).run(move || open(path))
            }))
            .group("View", [action("Switch line numbers").run(move || numbers.update(|n| *n = !*n))])
            .shortcut(KeyChord::ctrl(Key::Char('p')))
            .open(finding),
    ]
}
