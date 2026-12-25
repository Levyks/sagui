//! An application can say anything, by mistake or on purpose: texts without end, numbers
//! that would fill the memory, signs that confuse a terminal. What comes from it is cut to
//! a size that makes sense before anything else looks at it.

use crate::protocol::{Details, Item, Problem, Reply, Status};

/// The longest answer, a picture of a large window.
pub const ANSWER: u64 = 48 << 20;
const ITEMS: usize = 20_000;
const DEPTH: usize = 100;
const LIST: usize = 1000;
const WORD: usize = 100;
const TEXT: usize = 400;
/// An error lists what else there is.
const MESSAGE: usize = 4000;

/// One line without signs that do something instead of showing something.
fn clean(text: &mut String, most: usize) {
    let odd = |c: char| {
        c.is_control()
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}')
    };
    if text.len() > most || text.chars().any(odd) {
        let cut = text.chars().nth(most).is_some();
        *text = text
            .chars()
            .take(most)
            .map(|c| if odd(c) { ' ' } else { c })
            .collect();
        if cut {
            text.push('\u{2026}');
        }
    }
}

fn message(text: &mut String) {
    // Its lines stay.
    let mut lines: Vec<String> = text.lines().take(60).map(str::to_owned).collect();
    lines.iter_mut().for_each(|l| clean(l, TEXT));
    *text = lines.join("\n");
    if text.len() > MESSAGE {
        *text = text.chars().take(MESSAGE).collect();
    }
}

fn option(text: &mut Option<String>, most: usize) {
    if let Some(text) = text {
        clean(text, most);
    }
}

fn item(i: &mut Item) {
    clean(&mut i.id, WORD);
    clean(&mut i.kind, WORD);
    clean(&mut i.name, TEXT);
    i.state.truncate(12);
    i.state.iter_mut().for_each(|s| clean(s, TEXT));
    option(&mut i.value, TEXT);
    option(&mut i.source, TEXT);
    clean(&mut i.widget, WORD);
}

fn problem(p: &mut Problem) {
    clean(&mut p.kind, WORD);
    clean(&mut p.target, WORD);
    clean(&mut p.widget, TEXT);
    clean(&mut p.what, TEXT);
    clean(&mut p.fix, TEXT);
    option(&mut p.source, TEXT);
}

fn details(d: &mut Details) {
    item(&mut d.item);
    d.sections.truncate(10);
    for (title, facts) in &mut d.sections {
        clean(title, WORD);
        facts.truncate(40);
        for (name, value) in facts {
            clean(name, WORD);
            clean(value, TEXT);
        }
    }
    d.path.truncate(DEPTH);
    for (id, name) in &mut d.path {
        clean(id, WORD);
        clean(name, TEXT);
    }
    d.problems.truncate(LIST);
    d.problems.iter_mut().for_each(problem);
}

fn status(s: &mut Status) {
    clean(&mut s.app, WORD);
    option(&mut s.selected, WORD);
    s.windows.truncate(64);
    for w in &mut s.windows {
        clean(&mut w.title, TEXT);
        clean(&mut w.renderer, WORD);
    }
}

/// Cuts an answer to size.
pub fn cut(reply: &mut Reply) {
    match reply {
        Reply::Done | Reply::Performance(_) => {}
        Reply::Error { message: text } => message(text),
        Reply::Status(s) => status(s),
        Reply::Tree { items } => {
            items.truncate(ITEMS);
            let mut most = 0;
            for i in items {
                item(i);
                // Nothing is deeper than one step below the one before it.
                i.depth = i.depth.min(most).min(DEPTH);
                most = i.depth + 1;
            }
        }
        Reply::Details(d) => details(d),
        Reply::Problems { problems } => {
            problems.truncate(LIST);
            problems.iter_mut().for_each(problem);
        }
        Reply::Changes { changes } => {
            changes.truncate(100);
            changes.iter_mut().for_each(|c| clean(c, 2 * TEXT));
        }
        Reply::Picture(p) => option(&mut p.note, TEXT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_cut_to_size() {
        let deep = |depth, name: &str| Item {
            depth,
            name: name.into(),
            ..Item::default()
        };
        let mut reply = Reply::Tree {
            items: vec![
                deep(1_000_000_000_000_000_000, "a\u{1b}[31m\u{202e}b\nc"),
                deep(7, &"x".repeat(20_000_000)),
                deep(1, "\u{1f469}\u{200d}\u{1f680}"),
            ],
        };
        cut(&mut reply);
        let Reply::Tree { items } = reply else {
            panic!()
        };
        assert_eq!(items.iter().map(|i| i.depth).collect::<Vec<_>>(), [0, 1, 1]);
        assert_eq!(items[0].name, "a [31m b c");
        assert!(items[1].name.len() < 500);
        // An emoji of several parts stays whole.
        assert_eq!(items[2].name, "\u{1f469}\u{200d}\u{1f680}");
        let mut reply = Reply::Error {
            message: "one\ntwo\u{7}\n".to_owned() + &"y".repeat(1_000_000),
        };
        cut(&mut reply);
        assert!(
            matches!(&reply, Reply::Error { message } if message.starts_with("one\ntwo \n") && message.len() < 5000)
        );
    }
}
