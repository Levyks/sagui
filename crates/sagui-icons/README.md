# `sagui-icons`

The [Lucide](https://lucide.dev) icons as compact constants for [sagui](https://github.com/Levyks/sagui), such as `CIRCLE_CHECK` for `circle-check`. Only the icons you name are linked into your program, and nothing parses SVG.

```toml
sagui = { version = "0.5", features = ["icons"] }
```

```rust,ignore
use sagui::{icons, prelude::*};

button("Save").icon(icons::SAVE)
```

Documentation: [docs.rs/sagui-icons](https://docs.rs/sagui-icons). Licence: MIT for the code. The icons are Lucide's, under the ISC licence, a part of them from Feather under the MIT licence: see `LICENSE-LUCIDE`.
