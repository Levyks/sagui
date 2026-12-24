# Icons

sagui draws vector icons as stroked paths that take the theme's text colour.
The core type is `Icon`. The optional `sagui-icons` crate provides 165 desktop
icons from Lucide.

```toml
sagui = { version = "0.5", features = ["icons"] }
```

The feature is off by default.

```rust,ignore
use sagui::icons;
use sagui::prelude::*;

fn toolbar() -> impl View {
    row![
        icon(icons::SAVE),
        icon(icons::TRASH_2).size(20.0).danger(),
        icon(icons::WIFI_OFF).accessible_label("Offline"),
    ]
}
```

## The view

`icon(..)` is 16 DIP large and uses the text colour of the theme around it.

| Method | Effect |
| --- | --- |
| `.size(dip)` | width and height, fixed or reactive; the stroke scales with it |
| `.color(c)` | a fixed or reactive colour |
| `.muted()`, `.accent()`, `.danger()`, `.success()`, `.warning()` | a theme colour |

A disabled icon uses the muted text colour, whatever colour it was given.

Icons are decorative by default and assistive technology skips them. When an
icon is the only thing that says something, give it a name with
`.accessible_label(..)`, which makes it an image. Call it on the icon view
itself, before wrapping modifiers such as `.padding(..)`; after them the name
is reported on a group. A button that shows only an icon needs the name on the
button.

## Custom widgets

`PaintCx::draw_icon(icon, rect, color)` strokes the icon in the largest square
centred in `rect`, 1.5 DIP wide at 16 DIP, with round caps and joins.

## Names and size

A constant is named after its Lucide icon: `circle-check` is
`icons::CIRCLE_CHECK`. There is no lookup by name and no SVG parser, so a
program links only the icons it names. Each is some tens of bytes.

For an icon picker or a gallery, depend on `sagui-icons` with the `catalog`
feature and use `sagui_icons::ALL`. That keeps every icon in the binary.

## Sharpness

Straight strokes are moved by at most half a device pixel so that one edge of
each falls on a pixel boundary, at any DPI scale and any icon position. Snapping
only the icon's rectangle would not do this: at 16 DIP one grid unit is two
thirds of a pixel. A 1.5 pixel stroke at 100% is one solid pixel and one half
pixel; at 200% strokes cover exactly three pixels.

## Your own icons

`Icon::from_data` takes the byte format documented on `Icon`: move, line,
curve and close operations on a 24-unit grid in tenths. To add Lucide icons to
`sagui-icons`, add their names to `scripts/generate-icons.py` and run it with
the path of an unpacked `lucide-static` 1.96.0 package:

```sh
python scripts/generate-icons.py path/to/lucide-static
```

## License

The icons come from [Lucide](https://lucide.dev), under the ISC license. Some
derive from Feather, under the MIT license. Both notices are in
[`crates/sagui-icons/LICENSE-LUCIDE`](../crates/sagui-icons/LICENSE-LUCIDE).
Ship that notice with any program that uses the icons.
