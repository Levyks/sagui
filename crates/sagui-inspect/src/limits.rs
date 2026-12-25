//! An application can say anything, by mistake or on purpose: texts without end, numbers
//! that would fill the memory, signs that confuse a terminal. What comes from it is cut to
//! a size that makes sense before anything else looks at it.

use crate::protocol::{Details, Item, MORE, Problem, Reply, Status};

/// The longest answer, a picture of a large window.
pub const ANSWER: u64 = 48 << 20;
const ITEMS: usize = 20_000;
const DEPTH: usize = 100;
const LIST: usize = 1000;
const WORD: usize = 100;
const TEXT: usize = 400;
/// An error lists what else there is.
const MESSAGE: usize = 4000;

/// An id is used again, so it is never shortened. One that is longer than this is left out.
const ID: usize = 4000;

/// Signs that do something to the text around them, or that nobody can see.
pub fn is_odd(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') || is_hidden(c)
}

fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}'
        | '\u{34f}'
        | '\u{61c}'
        | '\u{115f}'
        | '\u{1160}'
        | '\u{180e}'
        | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2069}'
        | '\u{3164}'
        | '\u{feff}'
        | '\u{ffa0}'
        | '\u{fff9}'..='\u{fffb}'
        | '\u{e0000}'..='\u{e007f}'
        | '\u{e0100}'..='\u{e01ef}')
}

/// Letters of Arabic, Persian and the scripts of India, which are written differently
/// with a joiner or a non-joiner between them.
fn is_joining(c: char) -> bool {
    matches!(c,
        '\u{620}'..='\u{6ff}'
        | '\u{750}'..='\u{77f}'
        | '\u{8a0}'..='\u{dff}'
        | '\u{fb50}'..='\u{fdff}'
        | '\u{fe70}'..='\u{fefc}')
}

/// The flags of England, Scotland and Wales: a black flag, then letters nobody sees.
const FLAGS: [&str; 3] = [
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
];

fn is_emoji(c: char) -> bool {
    matches!(c, '\u{fe0f}' | '\u{2190}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
}

/// One line without signs that do something instead of showing something.
pub fn clean(text: &mut String, most: usize) {
    if text.len() <= most && !text.chars().any(is_odd) {
        return;
    }
    let mut out = String::new();
    let mut before = None;
    let mut chars = text.chars();
    let mut count = 0;
    loop {
        let flag = FLAGS.iter().find(|f| chars.as_str().starts_with(**f));
        if let Some(flag) = flag.filter(|_| count < most) {
            out.push_str(flag);
            chars = chars.as_str()[flag.len()..].chars();
            before = None;
            count += 1;
            continue;
        }
        let Some(c) = chars.next() else { break };
        let next = chars.clone().next();
        let between = |kind: fn(char) -> bool| before.is_some_and(kind) && next.is_some_and(kind);
        let joins = c == '\u{200d}' && between(is_emoji)
            || matches!(c, '\u{200c}' | '\u{200d}') && between(is_joining);
        if is_hidden(c) && !joins {
            continue;
        }
        if count == most {
            out.push('\u{2026}');
            break;
        }
        out.push(if is_odd(c) && !joins { ' ' } else { c });
        before = Some(c);
        count += 1;
    }
    *text = out;
}

/// Whether an id can be used as it is. The engine writes odd signs in another way.
fn is_id(id: &str) -> bool {
    id.len() <= ID && !id.chars().any(is_odd)
}

fn id(id: &mut String) {
    if !is_id(id) {
        *id = "(an id that is too long)".into();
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
    id(&mut i.id);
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
    id(&mut p.target);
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
    for (place, name) in &mut d.path {
        id(place);
        clean(name, TEXT);
    }
    d.problems.truncate(LIST);
    d.problems.iter_mut().for_each(problem);
}

fn status(s: &mut Status) {
    clean(&mut s.app, WORD);
    s.selected = s.selected.take().filter(|s| is_id(s));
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
            let all = items.len();
            items.truncate(ITEMS);
            items.retain(|i| is_id(&i.id));
            let left = all - items.len();
            if left > 0 {
                items.push(Item {
                    id: MORE.into(),
                    kind: "more".into(),
                    name: format!("{left} widgets are left out: too many, or their ids too long."),
                    ..Item::default()
                });
            }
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
                deep(1, "De\u{200d}le\u{200b}te\u{e0041}\u{feff}\u{2066}!"),
            ],
        };
        cut(&mut reply);
        let Reply::Tree { items } = reply else {
            panic!()
        };
        assert_eq!(
            items.iter().map(|i| i.depth).collect::<Vec<_>>(),
            [0, 1, 1, 1]
        );
        assert_eq!(items[0].name, "a [31mb c");
        assert!(items[1].name.len() < 500);
        // An emoji of several parts stays whole.
        assert_eq!(items[2].name, "\u{1f469}\u{200d}\u{1f680}");
        assert_eq!(items[3].name, "Delete!");
        let cleaned = |text: &str| {
            let mut text = text.to_owned();
            clean(&mut text, 100);
            text
        };
        for c in "\u{61c}\u{e0100}\u{e01ef}\u{ad}\u{34f}\u{115f}\u{1160}\u{3164}\u{ffa0}\u{180e}\u{fff9}\u{fffb}\u{200c}".chars() {
            assert_eq!(cleaned(&format!("De{c}lete")), "Delete", "{c:?}");
        }
        // What belongs to a word or a flag stays.
        let persian = "\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}";
        assert_eq!(cleaned(persian), persian);
        assert_eq!(cleaned(&format!("{persian}\u{200c}")), persian);
        for flag in FLAGS {
            assert_eq!(cleaned(&format!("a {flag} b")), format!("a {flag} b"));
        }
        // Not the same letters behind anything else, nor other letters behind the flag.
        assert_eq!(cleaned(&FLAGS[0].replace('\u{1f3f4}', "a")), "a");
        assert_eq!(cleaned("\u{1f3f4}\u{e0068}\u{e0069}\u{e007f}"), "\u{1f3f4}");
        // An id is whole or not there.
        let with = |id: &str| Item {
            id: id.into(),
            ..Item::default()
        };
        let path = format!("#1/{}", "folder/".repeat(60));
        let mut reply = Reply::Tree {
            items: vec![with(&path), with(&"x".repeat(10_000)), with("#2/a\nb")],
        };
        cut(&mut reply);
        let Reply::Tree { items } = reply else {
            panic!()
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, path);
        assert!(items[1].id == MORE && items[1].name.starts_with("2 widgets"));
        let mut reply = Reply::Error {
            message: "one\ntwo\u{7}\n".to_owned() + &"y".repeat(1_000_000),
        };
        cut(&mut reply);
        assert!(
            matches!(&reply, Reply::Error { message } if message.starts_with("one\ntwo \n") && message.len() < 5000)
        );
    }
}
