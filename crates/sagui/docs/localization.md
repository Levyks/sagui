# Localization (i18n)

This guide is about the language of sagui itself: dates, numbers and the words its controls say. For the texts of your application, see [translations](translations.md).

Sagui catalogs provide built-in messages, calendar names, date order and decimal separators. Your application's own texts, such as field names and validation messages, come from [`sagui-i18n`](translations.md) or from a signal.

## Locale packs

US English (`locale-en`) is the default. Each additional pack has a separate Cargo feature.

| Feature | Constructor | Locale |
| :--- | :--- | :--- |
| `locale-en` | `packs::english()` | US English |
| `locale-pt-br` | `packs::brazilian_portuguese()` | Brazilian Portuguese |
| `locale-es-es` | `packs::spanish()` | Spanish (Spain) |
| `locale-zh-cn` | `packs::simplified_chinese()` | Simplified Chinese |
| `locale-de-de` | `packs::german()` | German |
| `locale-fr-fr` | `packs::french()` | French |
| `locale-ja-jp` | `packs::japanese()` | Japanese |

## The language of the user

An application starts in the language you give it, or in the first pack that is built in. `for_user` gives it the closest to what the user chose in the system. The first one is the default:

```rust
use sagui::localization::{for_user, packs};
use sagui::prelude::*;

fn main() {
    App::new()
        .localization(for_user([packs::english()]))
        .run(|| text("Hello"));
}
```

With texts of your own, call `locale_for_user` of [`sagui-i18n`](translations.md#the-language-of-the-user) instead, which keeps them and sagui's words in the same language.

`sagui::system::languages()` gives the tags themselves, preferred first, and `localization::closest(&wanted, &available)` applies the rule to any list of tags.

| Where | What it reads |
| :--- | :--- |
| Windows | the display languages of the user |
| macOS | the preferred languages |
| Linux | `LANGUAGE`, then `LC_ALL`, `LC_MESSAGES` or `LANG` |
| Browser | `navigator.languages` |
| Android | the languages of the application or the phone |

It is read when you ask: a change in the system shows at the next start. In a test, `ui.system().set_languages(["pt-PT"])` sets it; until then it is `en-US`.

## Switching languages in a mounted view

Enable `locale-pt-br` alongside the default features. Import catalogs from `sagui::localization::packs`. The app supplies a translated field name using the same signal that controls the built-in date and number formats.

```rust
use sagui::localization::packs;
use sagui::prelude::*;

fn main() {
    let locale = signal(packs::english());

    App::new()
        .title("Locale")
        .size(420, 260)
        .localization_signal(locale)
        .run(move || {
            col![
                row![
                    button("English").on_click(move || locale.set(packs::english())),
                    button("Português").on_click(move || {
                        locale.set(packs::brazilian_portuguese())
                    }),
                ].gap(8),
                number_input(signal(1.25))
                    .decimals(2)
                    .label(move || {
                        if locale.with(|l| l.formats().language_tag == "pt-BR") {
                            "Valor".to_owned()
                        } else {
                            "Amount".to_owned()
                        }
                    }),
                date_picker(signal(SimpleDate::new(2026, 12, 31))),
            ].gap(12).padding(20)
        });
}
```

For more than a text or two, use [`sagui-i18n`](translations.md) instead of comparing tags. The same change updates both the displayed numeric label and the accessible name used by `ui.input("Valor")`.

The date changes from `12/31/2026` to `31/12/2026` and the value from `1.25` to `1,25`. Sagui updates the mounted controls in place. Native OS dialogs and tray menu snapshots have separate lifetimes. The placeholder of a `select`, the message of a `busy_indicator`, window titles and the tray tooltip take what a label takes, so a closure that reads the signal keeps them in the current language. For a tray menu see [desktop applications](desktop.md#titles-and-the-tray-in-other-languages). For a static locale, configure `App::new().localization(packs::brazilian_portuguese())`. Run the [localization example](../examples/localization.rs) with `cargo run -p sagui --features locale-pt-br --example localization`.

## What a pack controls

Each catalog includes formatting rules and messages.

- **Date order** (`DateOrder` — MDY / DMY / YMD): `12/31/2026` in US English
  vs `31/12/2026` in Brazilian Portuguese vs `2026-12-31` in ISO-style locales
- **Decimal separator**: `1.25` vs `1,25` — used by `number_input` and number
  formatting (`format_decimal`)
- **Grouping**: `formats().integer(1234567)` and `formats().number(1234.5, 2)`
  write thousands apart in groups of three, with the separators of the language
- **Month and weekday names**, full and abbreviated, including the calendar's
  first-day-of-week column mapping (`month_name`, `weekday_label`,
  `format_month_year`, `format_date`)
- **Built-in messages** (`Message`): the words the controls say themselves, from
  "OK" and "Required" to what a screen reader hears when a column is resized

## Custom catalogs and overrides

Override individual messages on an existing catalog for product-specific terminology.

```rust
use sagui::localization::{Message, packs};
let locale = packs::brazilian_portuguese()
    .with_override(Message::PasswordShow, "Mostrar senha");
```

To build your own catalog, pass `Localization::new` a `LocaleFormats`, your
messages and optionally another catalog for the gaps. A key that neither has
takes its English text if it has one, and is otherwise a `MissingMessage` error.

**Most keys have an English default** (77 of 89), so that a catalog written for an
earlier version still builds. The price is that a missing key is not an error: the
application shows your language and English side by side. There is no call that
lists what fell back, so compare your own list with `Message::ALL`, in a test:

```rust
fn untranslated(mine: &[(Message, &str)]) -> Vec<Message> {
    Message::ALL
        .into_iter()
        .filter(|key| !mine.iter().any(|(listed, _)| listed == key))
        .collect()
}
```

Run it again after each upgrade. A catalog given a fallback fills gaps from that
instead of English, and the same check applies.

## Limits and testing

Plurals of your own texts are part of [`sagui-i18n`](translations.md). There is no gender agreement and no automatic right-to-left layout.

The message of `.required()` follows the locale of the application, also while it is on screen. To word it differently, override `Message::Required`.

For a single-locale test, configure `TestApp::builder().locale(packs::brazilian_portuguese()).mount(view)` with the `headless` and `locale-pt-br` features. For live changes, pass a view and the locale signal to `TestHarness::with_localization_signal`, set the signal, then call `pump_frame()`. Prefer a stable `.test_id("amount")` for cross-language tests and assert the translated label separately.
