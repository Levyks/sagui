# Translations

`sagui-i18n` holds the texts of your application in every language. You write one TOML file for each, and use the messages as fields: `t.greetings.hello`. A misspelled message, a missing translation or a wrong parameter stops the build.

The words sagui's own controls say, and how dates and numbers look, are in [localization](localization.md).

## Start

```toml
[dependencies]
sagui = { version = "0.6", features = ["locale-pt-br"] }
sagui-i18n = "0.6"
```

The first language is the default. Its file gives the others their shape.

```toml
# locales/en.toml
[greetings]
hello = "Hello!"
welcome = "Welcome back, {name}!"

[cart]
items = { one = "{count} item", other = "{count} items" }
```

```toml
# locales/pt-BR.toml
[greetings]
hello = "Olá!"
welcome = "Que bom ver você de novo, {name}!"

[cart]
items = { one = "{count} item", other = "{count} itens" }
```

```rust,ignore
use sagui::localization::packs;
use sagui::prelude::*;

sagui_i18n::load! {
    en: "locales/en.toml",
    pt_br: "locales/pt-BR.toml",
}

fn main() {
    let locale = locale_for_user([packs::english(), packs::brazilian_portuguese()]);
    let locale = signal(locale);
    App::new().localization_signal(locale).run(move || {
        let t = translations();
        let name = signal("Ana".to_owned());
        let count = signal(1);
        col![
            button("Português").on_click(move || locale.set(packs::brazilian_portuguese())),
            text(t.greetings.hello).title(),
            text(t.greetings.welcome(name)),
            text(t.cart.items(count)),
        ]
    });
}
```

The paths start at the folder of `Cargo.toml`. The names are language tags with `_` for `-`. `translations()` is made where the macro is called, so put the call in a module, say `texts`, to use it from the whole application. Calling it costs nothing.

`locale_for_user` starts the application in [the user's language](#the-language-of-the-user). One signal switches everything: your texts, sagui's words, dates and numbers. The [example](https://github.com/Levyks/sagui/blob/main/crates/sagui-i18n/examples/cart.rs) runs with `cargo run -p sagui-i18n --example cart`.

## The language of the user

`load!` declares `locale_for_user`. Give it a `Localization` for each file, in the same order:

```rust,ignore
let locale = locale_for_user([packs::english(), packs::brazilian_portuguese()]);
```

It reads the languages the user chose in the system and returns the closest one you have. Your texts and sagui's own words come from the same choice, so they are never in two languages. A pack that does not belong to its file is a panic at the start, and a missing one a compile error.

The user's languages are tried in their order. For each:

1. the same language and country,
2. the same language in another country, the likely one first: someone in Portugal gets Brazilian Portuguese before English, and someone in Mexico gets Latin American Spanish before that of Spain.

Then comes the user's next language. Traditional and Simplified Chinese count as two languages, as do Cyrillic and Latin Serbian, until nothing else is left. When nothing fits, the first language of `load!` is shown.

`LANGUAGES` has the tags of your files, for a list to choose from. To keep a choice the user made in the application, store its tag and use it instead of asking the system. For parts of this alone, see [localization](localization.md#the-language-of-the-user).

## Messages

- A message without parameters is a field, one with parameters a method: `t.greetings.hello`, `t.greetings.welcome(name)`.
- Tables can be nested: `[cart.empty]` gives `t.cart.empty.title`.
- Keys are lower case letters, digits and `_`.
- For a plain brace, write it twice: `{{` and `}}`.

An error type can be worded by messages too: write `f.write_str(&t.errors.offline.get())` in its `Display`. What [`load` and `task`](async-work.md) show of it then changes with the language.

A parameter takes a text, a number, or a signal, memo or closure of one, and the text on screen follows it. Parameters come in the order the default language first uses them. A translation may use them in another order.

Decimal numbers get the decimal separator of the language. Wrap a number, a signal or a closure in `sagui_i18n::grouped` to write its thousands apart, as in `t.cart.items(grouped(count))`. Nothing limits decimals. To choose, pass a text you formatted yourself.

## Plurals

A table whose keys are plural forms, `other` among them, is a plural. The number is always called `count`.

```toml
items = { one = "{count} item", other = "{count} items" }
```

Each language needs its own forms, and the build says which: English `one` and `other`, Japanese only `other`, Russian `one`, `few`, `many` and `other`. The names are those of [Unicode CLDR](https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html). `one` is not always the number 1: in Brazilian Portuguese it is also 0. So keep `{count}` in the text.

These languages have rules: Arabic, Belarusian, Bulgarian, Catalan, Chinese, Czech, Danish, Dutch, English, Estonian, Finnish, French, German, Greek, Hebrew, Hungarian, Indonesian, Italian, Japanese, Korean, Malay, Norwegian, Polish, Portuguese, Romanian, Russian, Slovak, Spanish, Swedish, Thai, Turkish, Ukrainian and Vietnamese. In any other language a plural is a compile error; messages without plurals work.

## A language that is not finished

```rust,ignore
sagui_i18n::load! {
    en: "locales/en.toml",
    fr: partial("locales/fr.toml"),
}
```

Messages that `fr.toml` lacks show the default language, and a build warning lists them. Every other mistake still stops the build. The warning is that of a deprecated item, the only one a macro can give, so `#![allow(deprecated)]` in the module of the call hides it, and a build that denies warnings fails.

## Where a text is not live

Labels, buttons, captions, hints, placeholders, tooltips, menus, column titles, window titles and the tooltip of a tray icon take a message as it is and follow the language. Some places take a plain `String` instead. There a message gives its text as it is at that moment:

```rust,ignore
toasts.success(t.cart.saved);
let line = format!("{}: {}", t.cart.title.get(), total);
```

That is right for what is soon gone: toasts, notifications, system dialogs. In a closure that is read again, such as `text(move || format!(..))` or the `format_label` of a select, `.get()` follows the language.

Build a tray menu with `menu_builder`, which runs each time the menu opens. The entries of `menu` keep the language they were made in.

```rust,ignore
TrayIconConfig::new("Cart").menu_builder(move || {
    vec![TrayMenuItem::action(t.tray.open, move || open())]
})
```

## A language sagui has no pack for

sagui has packs for seven languages. Your application can have others: give sagui the formats, and as many of its own words as you like. The rest stays in the language of the fallback.

```rust
use sagui::localization::{DateOrder, LocaleFormats, Localization, Message, packs};

fn italian() -> Localization {
    let mut formats = LocaleFormats::default();
    formats.language_tag = "it-IT".into();
    formats.decimal_separator = ',';
    formats.date_order = DateOrder::DayMonthYear;
    formats.hour12 = false;
    Localization::new(
        formats,
        [(Message::Required, "Campo obbligatorio"), (Message::Close, "Chiudi")],
        Some(&packs::english()),
    )
    .expect("English has every message")
}
```

`language_tag` picks your file: `it-IT` takes `it_it`, else any file in Italian, else the default. Month and weekday names are fields of `LocaleFormats` too. See [custom catalogs](localization.md#custom-catalogs-and-overrides).

## What it costs

Measured in 0.5.0 with made-up texts of about 50 bytes: about 16 KB in a Windows program and 6 KB of a compressed browser download, plus about 10 KB of that download for each 500 messages in one more language. A message nothing uses is left out of a release build. All languages are in the program; there is no loading at run time.
