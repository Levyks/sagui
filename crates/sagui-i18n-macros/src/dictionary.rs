//! A language file, read and compared with the one of the default language.
use std::collections::BTreeSet;
use toml::de::{DeTable, DeValue};

pub const FORMS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

pub enum Message {
    Text(String),
    /// Texts by plural form, as in [`FORMS`].
    Plural(Vec<(usize, String)>),
}

pub enum Node {
    Group(Vec<(String, Node)>),
    Message { text: Message, line: usize },
}

pub struct Dictionary {
    pub tag: String,
    pub root: Vec<(String, Node)>,
}

/// What sets a translation apart from the default language.
#[derive(Default)]
pub struct Differences {
    /// Messages it does not have, with a text of the default language.
    pub missing: Vec<(String, String)>,
    /// What is wrong in it, with the line.
    pub mistakes: Vec<String>,
}

/// The plural forms whole numbers need in a language, and those it may also have.
fn forms_of(tag: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    let language = tag.split('-').next().unwrap_or(tag).to_lowercase();
    Some(match language.as_str() {
        "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" => (&["other"], &[]),
        "en" | "de" | "nl" | "sv" | "da" | "no" | "nb" | "nn" | "fi" | "et" | "hu" | "tr"
        | "el" | "bg" => (&["one", "other"], &[]),
        "es" | "it" | "ca" | "pt" | "fr" => (&["one", "other"], &["many"]),
        "ru" | "uk" | "be" | "pl" => (&["one", "few", "many", "other"], &[]),
        "cs" | "sk" => (&["one", "few", "other"], &["many"]),
        "ro" => (&["one", "few", "other"], &[]),
        "he" => (&["one", "two", "other"], &[]),
        "ar" => (&["zero", "one", "two", "few", "many", "other"], &[]),
        _ => return None,
    })
}

/// The names in braces, in order. `{{` and `}}` are plain braces.
pub fn parameters(text: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        let brace = &rest[at..=at];
        let after = &rest[at + 1..];
        if let Some(plain) = after.strip_prefix(brace) {
            rest = plain;
        } else if let (true, Some(end)) = (brace == "{", after.find('}')) {
            let name = &after[..end];
            if !is_name(name) {
                return Err(format!(
                    "`{{{name}}}` is no parameter name; for a plain brace write {{{{"
                ));
            }
            if !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
            rest = &after[end + 1..];
        } else {
            return Err(format!(
                "a single `{brace}`; for a plain brace write it twice"
            ));
        }
    }
    Ok(names)
}

fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'))
        && !matches!(name, "self" | "super" | "crate")
}

impl Message {
    pub fn texts(&self) -> Vec<&str> {
        match self {
            Self::Text(text) => vec![text],
            Self::Plural(forms) => forms.iter().map(|(_, text)| text.as_str()).collect(),
        }
    }

    /// Checked while reading, so there are no errors left here.
    pub fn parameters(&self) -> Vec<String> {
        let mut all = match self {
            Self::Text(_) => Vec::new(),
            Self::Plural(_) => vec!["count".to_owned()],
        };
        for name in self
            .texts()
            .into_iter()
            .flat_map(|t| parameters(t).unwrap_or_default())
        {
            if !all.contains(&name) {
                all.push(name);
            }
        }
        all
    }
}

struct Reader<'a> {
    tag: &'a str,
    source: &'a str,
    errors: Vec<String>,
}

impl Reader<'_> {
    fn line(&self, at: usize) -> usize {
        self.source[..at].matches('\n').count() + 1
    }

    fn table(&mut self, path: &str, table: &DeTable<'_>) -> Vec<(String, Node)> {
        let mut entries: Vec<_> = table.iter().collect();
        entries.sort_by_key(|(key, _)| key.span().start);
        let mut nodes = Vec::new();
        for (key, value) in entries {
            let name = key.get_ref().to_string();
            let line = self.line(key.span().start);
            let path = if path.is_empty() {
                name.clone()
            } else {
                format!("{path}.{name}")
            };
            if !is_name(&name) {
                self.errors.push(format!(
                    "line {line}: `{path}`: a key is lower case letters, digits and _, as a Rust field"
                ));
                continue;
            }
            let node = match value.get_ref() {
                DeValue::String(text) => {
                    self.check(&path, line, text);
                    Node::Message {
                        text: Message::Text(text.to_string()),
                        line,
                    }
                }
                DeValue::Table(table) if is_plural(table) => Node::Message {
                    text: self.plural(&path, line, table),
                    line,
                },
                DeValue::Table(table) => Node::Group(self.table(&path, table)),
                _ => {
                    self.errors.push(format!(
                        "line {line}: `{path}` is neither a text nor a table"
                    ));
                    continue;
                }
            };
            nodes.push((name, node));
        }
        nodes
    }

    fn check(&mut self, path: &str, line: usize, text: &str) {
        if let Err(e) = parameters(text) {
            self.errors.push(format!("line {line}: `{path}`: {e}"));
        }
    }

    fn plural(&mut self, path: &str, line: usize, table: &DeTable<'_>) -> Message {
        let mut forms = Vec::new();
        for (at, form) in FORMS.iter().enumerate() {
            if let Some((_, value)) = table.iter().find(|(key, _)| key.get_ref() == form)
                && let DeValue::String(text) = value.get_ref()
            {
                self.check(path, line, text);
                forms.push((at, text.to_string()));
            }
        }
        let has = |form: &str| forms.iter().any(|(at, _)| FORMS[*at] == form);
        let tag = self.tag;
        match forms_of(tag) {
            None => self.errors.push(format!(
                "line {line}: `{path}`: the plurals of `{tag}` are not known yet"
            )),
            Some((needed, optional)) => {
                for form in needed.iter().filter(|form| !has(form)) {
                    self.errors.push(format!(
                        "line {line}: `{path}` has no `{form}`, which `{tag}` needs"
                    ));
                }
                for form in FORMS
                    .iter()
                    .filter(|f| has(f) && !needed.contains(f) && !optional.contains(f))
                {
                    self.errors.push(format!(
                        "line {line}: `{path}` has `{form}`, which `{tag}` never uses"
                    ));
                }
            }
        }
        Message::Plural(forms)
    }
}

/// A table of texts whose keys are all plural forms, `other` among them.
fn is_plural(table: &DeTable<'_>) -> bool {
    table.iter().any(|(key, _)| key.get_ref() == "other")
        && table.iter().all(|(key, value)| {
            FORMS.contains(&key.get_ref().as_ref()) && matches!(value.get_ref(), DeValue::String(_))
        })
}

fn flatten<'a>(
    path: &str,
    nodes: &'a [(String, Node)],
    out: &mut Vec<(String, &'a Message, usize)>,
) {
    for (name, node) in nodes {
        let path = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}.{name}")
        };
        match node {
            Node::Group(nodes) => flatten(&path, nodes, out),
            Node::Message { text, line } => out.push((path, text, *line)),
        }
    }
}

impl Dictionary {
    pub fn parse(tag: &str, source: &str) -> Result<Self, Vec<String>> {
        let table = DeTable::parse(source).map_err(|e| vec![e.to_string()])?;
        let mut reader = Reader {
            tag,
            source,
            errors: Vec::new(),
        };
        let root = reader.table("", table.get_ref());
        if reader.errors.is_empty() {
            Ok(Self {
                tag: tag.to_owned(),
                root,
            })
        } else {
            Err(reader.errors)
        }
    }

    pub fn messages(&self) -> Vec<(String, &Message, usize)> {
        let mut all = Vec::new();
        flatten("", &self.root, &mut all);
        all
    }

    /// What is wrong with `other`, a translation of this one.
    pub fn differences(&self, other: &Self) -> Differences {
        let (mine, theirs) = (self.messages(), other.messages());
        let mut found = Differences::default();
        for (path, message, _) in &mine {
            let Some((_, translated, line)) = theirs.iter().find(|(p, ..)| p == path) else {
                found
                    .missing
                    .push((path.clone(), message.texts()[0].to_owned()));
                continue;
            };
            if matches!(message, Message::Plural(_)) != matches!(translated, Message::Plural(_)) {
                found.mistakes.push(format!(
                    "line {line}: `{path}` has plural forms in only one of the languages"
                ));
                continue;
            }
            let wanted: BTreeSet<_> = message.parameters().into_iter().collect();
            let used: BTreeSet<_> = translated.parameters().into_iter().collect();
            for name in wanted.difference(&used) {
                found
                    .mistakes
                    .push(format!("line {line}: `{path}` does not use {{{name}}}"));
            }
            for name in used.difference(&wanted) {
                found.mistakes.push(format!(
                    "line {line}: `{path}` uses {{{name}}}, which `{}` does not have",
                    self.tag
                ));
            }
        }
        for (path, _, line) in &theirs {
            if !mine.iter().any(|(p, ..)| p == path) {
                found
                    .mistakes
                    .push(format!("line {line}: `{path}` is not in `{}`", self.tag));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "[a]\nhello = \"Hello, {name}!\"\nitems = { one = \"{count} item\", other = \"{count} items\" }\n";

    fn against_english(tag: &str, text: &str) -> (Vec<String>, Vec<String>) {
        let english = Dictionary::parse("en", EN).unwrap_or_else(|e| panic!("{e:?}"));
        match Dictionary::parse(tag, text) {
            Ok(other) => {
                let found = english.differences(&other);
                let missing = found.missing.into_iter().map(|(path, _)| path);
                (missing.collect(), found.mistakes)
            }
            Err(mistakes) => (Vec::new(), mistakes),
        }
    }

    #[test]
    fn a_complete_translation_has_no_errors() {
        let text = "[a]\nitems = { one = \"{count} item\", other = \"{count} itens\" }\nhello = \"Olá, {name}!\"";
        assert_eq!(against_english("pt-BR", text), (vec![], vec![]));
    }

    #[test]
    fn mistakes_name_the_key_and_the_line() {
        let text = "[a]\nhello = \"Olá, {nome}!\"\nbye = \"Tchau\"";
        let (missing, mistakes) = against_english("pt-BR", text);
        assert_eq!(missing, ["a.items"]);
        assert_eq!(
            mistakes,
            [
                "line 2: `a.hello` does not use {name}",
                "line 2: `a.hello` uses {nome}, which `en` does not have",
                "line 3: `a.bye` is not in `en`",
            ]
        );
        let russian =
            "[a]\nhello = \"{name}\"\nitems = { one = \"a\", two = \"b\", other = \"c\" }";
        assert_eq!(
            against_english("ru", russian).1,
            [
                "line 3: `a.items` has no `few`, which `ru` needs",
                "line 3: `a.items` has no `many`, which `ru` needs",
                "line 3: `a.items` has `two`, which `ru` never uses",
            ]
        );
    }

    #[test]
    fn braces_can_be_plain_and_names_are_checked() {
        assert_eq!(
            parameters("{{x}} {a} {b} {a}"),
            Ok(vec!["a".into(), "b".into()])
        );
        assert!(parameters("{").is_err());
        assert!(parameters("}").is_err());
        assert!(parameters("{first name}").is_err());
        assert!(Dictionary::parse("en", "hello-world = \"x\"").is_err());
    }
}
