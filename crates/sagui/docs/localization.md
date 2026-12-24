# Localization (i18n)

Sagui catalogs provide built-in messages, calendar names, date order and decimal separators. Supply your application's own translations for field names, validation messages and custom controls.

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

For an application with more than these two languages, use an application catalog keyed by language tag. The same change updates both the displayed numeric label and the accessible name used by `ui.input("Valor")`.

The date changes from `12/31/2026` to `31/12/2026` and the value from `1.25` to `1,25`. Sagui updates the mounted controls in place. Native OS dialogs and tray menu snapshots have separate lifetimes. For a static locale, configure `App::new().localization(packs::brazilian_portuguese())`. Run the [localization example](../crates/sagui/examples/localization.rs) with `cargo run -p sagui --features locale-pt-br --example localization`.

## What a pack controls

Each catalog includes formatting rules and messages.

- **Date order** (`DateOrder` — MDY / DMY / YMD): `12/31/2026` in US English
  vs `31/12/2026` in Brazilian Portuguese vs `2026-12-31` in ISO-style locales
- **Decimal separator**: `1.25` vs `1,25` — used by `number_input` and number
  formatting (`format_decimal`)
- **Month and weekday names**, full and abbreviated, including the calendar's
  first-day-of-week column mapping (`month_name`, `weekday_label`,
  `format_month_year`, `format_date`)
- **Built-in messages** (`Message` enum): catalog entries for dialog buttons, password visibility toggles, and editing commands

## Custom catalogs and overrides

Override individual messages on an existing catalog for product-specific terminology.

```rust
use sagui::localization::{Message, packs};
let locale = packs::brazilian_portuguese()
    .with_override(Message::PasswordShow, "Mostrar senha");
```

To build a custom catalog, pass `Localization::new` a `LocaleFormats` plus an entry for every key in
`Message::ALL`, optionally falling back to another catalog for gaps. Because
missing messages are a typed error (`MissingMessage`), an incomplete catalog
fails loudly at construction instead of silently mixing languages at runtime.
The exception is keys added since 0.3.3 (`Undo`, `Delete`, `SelectAll`): they
default to English, so catalogs written for earlier versions keep working.

## Limits and testing

Use reactive text sources for translated application strings. To supply a localized required-field error, use `.validate(...)` with your own translated message. The default `.required()` message is English. Sagui does not supply application plural rules, gender agreement or automatic right-to-left layout.

For a single-locale test, configure `TestApp::builder().locale(packs::brazilian_portuguese()).mount(view)` with the `headless` and `locale-pt-br` features. For live changes, pass a view and the locale signal to `TestHarness::with_localization_signal`, set the signal, then call `pump_frame()`. Prefer a stable `.test_id("amount")` for cross-language tests and assert the translated label separately.
