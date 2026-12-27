//! Typed translations for [sagui](https://docs.rs/sagui) applications.
//!
//! One TOML file for each language, all of them in the program. The first language is
//! the default and gives the messages their shape:
//!
//! ```toml
//! [greetings]
//! hello = "Hello!"
//! welcome = "Welcome back, {name}!"
//!
//! [cart]
//! items = { one = "{count} item", other = "{count} items" }
//! ```
//!
//! ```
//! use sagui::prelude::*;
//!
//! sagui_i18n::load! {
//!     en: "examples/locales/en.toml",
//!     pt_br: "examples/locales/pt-BR.toml",
//! }
//!
//! fn cart(name: RwSignal<String>, count: RwSignal<i32>) -> impl View {
//!     let t = translations();
//!     col![
//!         text(t.greetings.hello),         // follows the language
//!         text(t.greetings.welcome(name)), // and the signal
//!         text(t.cart.items(count)),       // in the right plural form
//!     ]
//! }
//! ```
//!
//! The language is that of the window: `App::localization` or
//! `App::localization_signal`. One without a file shows the default. Where a plain
//! `String` is wanted, such as for a toast, a message gives the text as it is now.
//!
//! The [guide](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/translations.md)
//! has the rest: plurals, unfinished languages, languages sagui has no pack for.
mod argument;
mod plural;

pub use argument::{Argument, Count, Grouped, Value, grouped};
/// Reads the language files, relative to the package, and declares `translations()`.
///
/// ```
/// mod texts {
///     sagui_i18n::load! {
///         en: "examples/locales/en.toml",
///         pt_br: "examples/locales/pt-BR.toml",
///     }
/// }
/// let t = texts::translations();
/// assert_eq!(t.cart.items(1).get(), "1 item");
/// assert_eq!(t.cart.items(2).get(), "2 items");
/// ```
///
/// It also declares `LANGUAGES`, the tags of the files, and `locale_for_user([..])`. That
/// takes a `Localization` for each file, in the same order, and gives the closest to the
/// languages the user chose in the system:
///
/// ```no_run
/// # mod texts {
/// #     sagui_i18n::load! {
/// #         en: "examples/locales/en.toml",
/// #         pt_br: "examples/locales/pt-BR.toml",
/// #     }
/// # }
/// use sagui::{localization::packs, prelude::*};
/// let locale = texts::locale_for_user([packs::english(), packs::brazilian_portuguese()]);
/// App::new().localization(locale).run(|| text(texts::translations().greetings.hello));
/// ```
///
/// A name is a language tag with `_` for `-`. What a file lacks, has too much or gets
/// wrong is a compile error. `fr: partial("locales/fr.toml")` may lack messages: they
/// show the default language, and a warning lists them.
pub use sagui_i18n_macros::load;

use argument::Read;
use plural::Form;
use sagui_core::host;
use sagui_core::localization::{Localization, closest};
use sagui_core::reactive::{IntoReactive, ReactiveProp, ReadSignal};
use sagui_widgets::label::{IntoTextSource, TextSource};
use std::rc::Rc;

/// What [`load!`] builds messages from.
#[doc(hidden)]
pub mod __private {
    pub use crate::plural::Form;
    use crate::{Filled, Read, Text};
    use sagui_core::localization::{Localization, closest};

    pub enum Message {
        Text(&'static str),
        Plural(&'static [(Form, &'static str)]),
        /// Not translated yet: the default language has it.
        Missing,
    }

    /// One message in every language, the default one first.
    pub struct Entry {
        pub tags: &'static [&'static str],
        pub texts: &'static [Message],
    }

    pub const fn text(entry: &'static Entry) -> Text {
        Text(entry)
    }

    /// Whether the languages of `packs` are those of the files, in their order. Else the
    /// controls could speak one language and the application another.
    ///
    /// # Panics
    ///
    /// If they are not.
    pub fn check(packs: &[Localization], tags: &[&str]) {
        for (at, pack) in packs.iter().enumerate() {
            let tag = &pack.formats().language_tag;
            assert!(
                closest(&[tag], tags) == Some(at),
                "locale_for_user takes a Localization for each file of load!, in the same \
                 order: number {} is {tag:?}, but the file is {:?}",
                at + 1,
                tags[at],
            );
        }
    }

    pub fn fill(entry: &'static Entry, values: Vec<(&'static str, Read)>) -> Filled {
        Filled {
            entry,
            values: values.into(),
        }
    }
}
use __private::{Entry, Message};

/// A message without parameters. Give it to anything that takes a text.
#[derive(Clone, Copy)]
pub struct Text(&'static Entry);

/// A message with its parameters.
#[derive(Clone)]
pub struct Filled {
    entry: &'static Entry,
    values: Rc<[(&'static str, Read)]>,
}

type Locale = Option<ReadSignal<Option<Localization>>>;

impl Text {
    /// The text in the language of the application now. In a closure or memo it is
    /// read again when the language changes.
    pub fn get(self) -> String {
        self.0.show(host::localization(), &[])
    }
}

impl Filled {
    /// As [`Text::get`].
    pub fn get(&self) -> String {
        self.entry.show(host::localization(), &self.values)
    }
}

impl IntoReactive<String> for Text {
    #[inline(never)]
    fn into_reactive(self) -> ReactiveProp<String> {
        live(self.0, Rc::new([]))
    }
}

impl IntoReactive<String> for Filled {
    fn into_reactive(self) -> ReactiveProp<String> {
        live(self.entry, self.values)
    }
}

// Labels and fields take their texts through this one.
impl IntoTextSource for Text {
    #[inline(never)]
    fn into_text_source(self) -> TextSource {
        self.into_reactive().into_text_source()
    }
}

impl IntoTextSource for Filled {
    fn into_text_source(self) -> TextSource {
        self.into_reactive().into_text_source()
    }
}

/// The text as it is now, for what takes a plain one, such as a toast.
impl From<Text> for String {
    fn from(text: Text) -> Self {
        text.get()
    }
}

/// As for [`Text`].
impl From<Filled> for String {
    fn from(text: Filled) -> Self {
        text.get()
    }
}

/// The locale is that of the tree the text is made for, which is known now.
fn live(entry: &'static Entry, values: Rc<[(&'static str, Read)]>) -> ReactiveProp<String> {
    let locale = host::localization();
    ReactiveProp::Dynamic(sagui_core::held::RcFn::new(Rc::new(move || {
        entry.show(locale.or_else(host::localization), &values)
    })))
}

impl Entry {
    fn show(&self, locale: Locale, values: &[(&'static str, Read)]) -> String {
        match locale.and_then(|locale| locale.get()) {
            Some(locale) => {
                let formats = locale.formats();
                self.render(
                    closest(&[&formats.language_tag], self.tags).unwrap_or(0),
                    (formats.decimal_separator, formats.group_separator()),
                    values,
                )
            }
            None => self.render(0, ('.', ','), values),
        }
    }

    fn render(
        &self,
        language: usize,
        marks: (char, char),
        values: &[(&'static str, Read)],
    ) -> String {
        let values: Vec<_> = values.iter().map(|(name, read)| (*name, read())).collect();
        let language = match self.texts[language] {
            Message::Missing => 0,
            _ => language,
        };
        let template = match &self.texts[language] {
            // The macro lets no default language lack one.
            Message::Missing => return String::new(),
            Message::Text(text) => text,
            Message::Plural(forms) => {
                let count = values.iter().find(|(name, _)| *name == "count");
                let form = count.map_or(Form::Other, |(_, n)| {
                    plural::form(self.tags[language], n.number())
                });
                let text = |form| forms.iter().find(|(f, _)| *f == form).map(|(_, text)| text);
                match text(form).or_else(|| text(Form::Other)) {
                    Some(text) => text,
                    None => return String::new(),
                }
            }
        };
        fill(template, marks, &values)
    }
}

/// Replaces each `{name}`. The macro has checked the braces.
fn fill(template: &str, (decimal, group): (char, char), values: &[(&str, Value)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(at) = rest.find(['{', '}']) {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        if after.starts_with(['{', '}']) {
            out.push_str(&rest[at..=at]);
            rest = &after[1..];
            continue;
        }
        let end = after.find('}').unwrap_or(after.len());
        if let Some((_, value)) = values.iter().find(|(name, _)| *name == &after[..end]) {
            value.write(decimal, group, &mut out);
        }
        rest = after.get(end + 1..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn braces_and_values() {
        let values = [("a", Value::Float(1.5)), ("b", Value::Text("{a}".into()))];
        assert_eq!(fill("{{x}} {a} {b}!", (',', '.'), &values), "{x} 1,5 {a}!");
    }
}
