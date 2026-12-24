//! No widget writes a colour, a corner radius or a text size of its own: those
//! are the theme's. This reads the sources, so that a literal is caught even in
//! a state that no test draws.

use std::path::{Path, PathBuf};

/// Literals that are right as they are: file, what the line contains, and why.
const ALLOWED: &[(&str, &str, &str)] = &[
    // No colour at all.
    ("button.rs", "Color::rgba(0, 0, 0, 0)", "transparent"),
    // Black or white, whichever reads on a fill: see `Theme::foreground_on`.
    ("button.rs", "if ink == Color::WHITE", "contrast ink"),
    ("button.rs", "Color::BLACK", "away from the ink"),
    ("button.rs", "Color::WHITE", "away from the ink"),
    ("button.rs", "Color::rgb(", "a mix of two theme colours"),
    // A theme or caller colour with another opacity.
    (
        "decorators.rs",
        "Color::rgba(color.r",
        "layers of the given shadow",
    ),
    ("dynamic.rs", "Color::rgba(s.r", "the theme surface, fading"),
    // What a colour picker offers and shows is data, the same in every theme.
    (
        "colorpicker.rs",
        "Color::",
        "swatches, spectrum, parsing, checkerboard",
    ),
    // Token colours of highlighted code. The theme has no tokens for them yet.
    ("syntax.rs", "Color::from_hex(", "syntax palette"),
];

/// Files that belong to work under way, with what they still have to fix.
/// Take a file out once it is clean; the test says when.
const PENDING: &[(&str, &str)] = &[
    ("combobox.rs", "radius and text size; to be removed"),
    (
        "gridview.rs",
        "radius, text size, stripe colour; to be removed",
    ),
    ("listbox.rs", "radius and text size; to be removed"),
    ("treeview.rs", "radii and text size; to be removed"),
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs")
            && path.file_name().is_some_and(|n| n != "tests.rs")
        {
            out.push(path);
        }
    }
}

/// The code of a file: without its unit tests and comments.
fn code(source: &str) -> String {
    let end = source.find("#[cfg(test)]\nmod ").unwrap_or(source.len());
    source[..end]
        .lines()
        .map(|line| {
            let line = line.split("//").next().unwrap_or_default();
            format!("{line}\n")
        })
        .collect()
}

/// The arguments of the call whose `(` is at `open`, split at its own commas.
fn arguments(code: &str, open: usize) -> Vec<&str> {
    let (mut depth, mut from, mut found) = (0, open + 1, Vec::new());
    for (i, c) in code[open..].char_indices() {
        let i = open + i;
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    found.push(code[from..i].trim());
                    break;
                }
            }
            ',' if depth == 1 => {
                found.push(code[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
    }
    found.retain(|a| !a.is_empty());
    found
}

fn number(text: &str) -> Option<f64> {
    let text = text.trim_end_matches("f64").trim_end_matches("f32");
    text.replace('_', "").parse().ok()
}

/// Line numbers, from 1, with what is wrong there.
fn literals(source: &str) -> Vec<(usize, &'static str)> {
    let code = code(source);
    let line = |at: usize| code[..at].matches('\n').count() + 1;
    let mut found = Vec::new();
    for word in [
        "Color::rgb(",
        "Color::rgba(",
        "Color::from_hex(",
        "Color::WHITE",
        "Color::BLACK",
    ] {
        found.extend(code.match_indices(word).map(|(at, _)| (line(at), "colour")));
    }
    // The radius is the last argument of these.
    for word in ["rounded(", "RoundedRect::from_rect(", "ChildClip::rounded("] {
        for (at, _) in code.match_indices(word) {
            let args = arguments(&code, at + word.len() - 1);
            let last = args.last().and_then(|a| number(a));
            if args.len() > 1 && last.is_some_and(|r| r > 0.0) {
                found.push((line(at), "radius"));
            }
        }
    }
    // A bare number among the arguments of a text call is its size.
    for word in ["draw_text(", "draw_text_styled(", "measure_text("] {
        for (at, _) in code.match_indices(word) {
            let args = arguments(&code, at + word.len() - 1);
            if args.iter().any(|a| number(a).is_some_and(|n| n >= 6.0)) {
                found.push((line(at), "text size"));
            }
        }
    }
    for word in ["font_size = ", "font_size: ", "size: "] {
        for (at, _) in code.match_indices(word) {
            let rest = &code[at + word.len()..];
            let value = rest.split([',', ';', '\n', ' ', '}']).next().unwrap_or("");
            if value.contains('.') && number(value).is_some_and(|n| n >= 6.0) {
                found.push((line(at), "text size"));
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

#[test]
fn widgets_write_no_colour_radius_or_text_size_of_their_own() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    let mut used = vec![false; ALLOWED.len()];
    let mut wrong = String::new();
    for path in files {
        let name = path.strip_prefix(&root).unwrap().to_string_lossy();
        let name = name.replace('\\', "/");
        let source = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        let lines: Vec<&str> = source.lines().collect();
        let mut found = literals(&source);
        found.retain(|&(line, _)| {
            let allowed = ALLOWED
                .iter()
                .position(|(file, part, _)| *file == name && lines[line - 1].contains(part));
            if let Some(i) = allowed {
                used[i] = true;
            }
            allowed.is_none()
        });
        if PENDING.iter().any(|(file, _)| *file == name) {
            if found.is_empty() {
                wrong.push_str(&format!("\n{name}: is clean, take it out of PENDING"));
            }
        } else {
            for (line, what) in found {
                let text = lines[line - 1].trim();
                wrong.push_str(&format!("\n{name}:{line}: {what}: {text}"));
            }
        }
    }
    for ((file, part, _), used) in ALLOWED.iter().zip(used) {
        if !used {
            wrong.push_str(&format!(
                "\n{file}: nothing left for the allowance {part:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[test]
fn the_reader_finds_each_kind_of_literal() {
    let source = r#"
        let a = Color::rgb(1, 2, 3);
        let b = chrome::rounded(rect, 4.0);
        cx.draw_text(
            text,
            origin,
            13.5,
            color,
        );
        self.font_size = 14.0;
        // Color::WHITE in a comment
        let c = chrome::rounded(rect, theme.row.radius);
    "#;
    let found: Vec<_> = literals(source).into_iter().map(|f| f.1).collect();
    assert_eq!(found, ["colour", "radius", "text size", "text size"]);
}
