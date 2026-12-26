# `sagui-i18n`

The texts of a [sagui](https://github.com/Levyks/sagui) application in every language, as typed fields. Each language is a TOML file; a missing message, a wrong parameter or a wrong plural form stops the build.

```rust,ignore
use sagui::prelude::*;

sagui_i18n::load! {
    en: "locales/en.toml",
    pt_br: "locales/pt-BR.toml",
}
```

A message is then a field, such as `t.greetings.hello`, and follows the language while the application runs. Its version always matches that of `sagui`.

Guide: [Translations](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/translations.md). Documentation: [docs.rs/sagui-i18n](https://docs.rs/sagui-i18n). Licence: MIT.
