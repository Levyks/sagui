# Localization (i18n)

Sagui's localization covers everything **built-in widgets** say and how they
format values — dialog button text, password-show tooltips, calendar month and
weekday names, date order, decimal separators. Your own strings are yours to
manage (through signals, like any other state); the framework's side is what
this page documents.

## Locale packs

US English (`locale-en`) is the default. Additional built-in packs are opt-in
Cargo features — each one adds only its own tables to the binary:

| Feature | Constructor | Locale |
| :--- | :--- | :--- |
| `locale-pt-br` | `packs::brazilian_portuguese()` | Brazilian Portuguese |
| `locale-es-es` | `packs::spanish()` | Spanish (Spain) |
| `locale-zh-cn` | `packs::simplified_chinese()` | Simplified Chinese |
| `locale-de-de` | `packs::german()` | German |
| `locale-fr-fr` | `packs::french()` | French |
| `locale-ja-jp` | `packs::japanese()` | Japanese |

## Live switching — the important part

The locale can be a **signal**. Because every widget reads it reactively,
switching languages re-renders every widget, menu, and *already-open* dialog
in place — no restart, no rebuild, no re-creation of the window:

```rust
let locale = RwSignal::new(packs::english());

App::new()
    .localization_signal(locale)   // reactive — updates propagate instantly
    .run(move || {
        vstack((
            hstack((
                button("English")
                    .on_click(move |_| locale.set(packs::english())),
                button("Português")
                    .on_click(move |_| locale.set(packs::brazilian_portuguese())),
            )),
            date_picker(RwSignal::new(SimpleDate::new(2026, 12, 31))),
        ))
    });
```

Flip the signal and the date picker's month names, weekday headers, and date
format all change on the next frame. See `examples/localization.rs` for the
full tour. (A non-reactive static locale is also possible — `App::new()
.localization(...)` — for apps that pick a language once at startup.)

## What a pack controls

`LocaleFormats` is the formatting half of a locale:

- **Date order** (`DateOrder` — MDY / DMY / YMD): `12/31/2026` in US English
  vs `31/12/2026` in Brazilian Portuguese vs `2026-12-31` in ISO-style locales
- **Decimal separator**: `1.25` vs `1,25` — used by `NumericUpDown` and number
  formatting (`format_decimal`)
- **Month and weekday names**, full and abbreviated, including the calendar's
  first-day-of-week column mapping (`month_name`, `weekday_label`,
  `format_month_year`, `format_date`)
- **Built-in messages** (`Message` enum): every fixed string the framework
  shows — dialog buttons, password visibility toggles, empty-list text

## Custom catalogs and overrides

Two levels of customization:

**Override individual messages** on any pack — for terminology, branding, or
a dialect difference:

```rust
let locale = packs::brazilian_portuguese()
    .with_override(Message::PasswordShow, "Mostrar senha");
```

**Build a full catalog** for a language without a built-in pack:
`Localization::new` takes a `LocaleFormats` plus an entry for every key in
`Message::ALL`, optionally falling back to another catalog for gaps. Because
missing messages are a typed error (`MissingMessage`), an incomplete catalog
fails loudly at construction instead of silently mixing languages at runtime.
The exception is keys added since 0.3.3 (`Undo`, `Delete`, `SelectAll`): they
default to English, so catalogs written for earlier versions keep working.

## What is deliberately out of scope

- **Your application strings.** Use your own signals/resources; the framework
  doesn't impose a translation-file format on you.
- **Plural rules / gender agreement.** The built-in message set has no
  pluralized strings, so the system doesn't need CLDR plural machinery. If a
  future widget needs it, this design will need revisiting.
- **RTL layout.** No right-to-left mirroring yet — Arabic/Hebrew locales are
  not currently supported.
