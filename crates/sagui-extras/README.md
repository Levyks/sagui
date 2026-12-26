# `sagui-extras`

Widgets for [sagui](https://github.com/Levyks/sagui) that most applications do not need. So far there is one: `hex_view`, which shows bytes as hex and text, with selection, highlights and copying, for any number of bytes.

```rust,ignore
use sagui::prelude::*;
use sagui_extras::{HexHighlight, hex_view};

hex_view(b"hello".to_vec())
    .highlights(vec![HexHighlight::new(0..2, BadgeTone::Accent).label("header")])
    .height(240)
```

Its version always matches that of `sagui`.

Documentation: [docs.rs/sagui-extras](https://docs.rs/sagui-extras). Licence: MIT.
