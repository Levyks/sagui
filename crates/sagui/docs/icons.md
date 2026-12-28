# Icons

sagui draws vector icons as stroked paths that take the theme's text colour.
The core type is `Icon`. The optional `sagui-icons` crate has every icon of
Lucide 1.96.0, 2212 of them. Find them by name at
[lucide.dev](https://lucide.dev/icons/).

```toml
sagui = { version = "0.6", features = ["icons"] }
```

The feature is off by default. The icon of the application itself, in the title bar
and the taskbar, is in [its own guide](app-icon.md).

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

A disabled icon uses the disabled text colour, whatever colour it was given.

Icons are decorative by default and assistive technology skips them. When an
icon is the only thing that says something, give it a name with
`.accessible_label(..)`, which makes it an image. A button that shows only an icon needs the name on the
button.

## Custom widgets

`PaintCx::draw_icon(icon, rect, color)` strokes the icon in the largest square
centred in `rect`, 1.5 DIP wide at 16 DIP, with round caps and joins.

## Names and size

A constant is named after the current name of its Lucide icon: `circle-check` is
`icons::CIRCLE_CHECK`. The older names that Lucide keeps as aliases are not
there: `file-code-2` is `FILE_CODE_CORNER`. The exceptions are six constants
that `sagui-icons` already had before Lucide renamed their icons, which stay:
`BOLD`, `CIRCLE_ALERT`, `HISTORY`, `TRASH_2`, `TRIANGLE_ALERT` and `UNLINK`. There is no lookup by name and no SVG parser, so a
program links only the icons it names. Each is some tens of bytes.

For an icon picker or a gallery, depend on `sagui-icons` with the `catalog`
feature and use `sagui_icons::ALL`. That keeps every icon in the binary, about
180 KB of drawing data and the names.

## What all of Lucide costs

An icon that you do not name is not in your program. The `icons` feature does
cost download and build time. Measured for `sagui-icons` alone, against the 165
icons it had before, on one Windows machine:

| | 165 icons | all 2212 |
| --- | --- | --- |
| package, compressed | 18 KB | 223 KB |
| package, unpacked | 72 KB | 1.1 MB |
| `cargo check` of the crate | 0.9 to 1.1 s | 2.6 s |
| release build of the crate | 0.7 to 1.2 s | 2.1 s |
| `cargo check` with `catalog` | 0.9 s | 4.1 s |
| documentation of the crate | 0.6 MB | 8.3 MB |

## Sharpness

Straight strokes are moved by at most half a device pixel so that one edge of
each falls on a pixel boundary, at any DPI scale and any icon position. Snapping
only the icon's rectangle would not do this: at 16 DIP one grid unit is two
thirds of a pixel. A 1.5 pixel stroke at 100% is one solid pixel and one half
pixel; at 200% strokes cover exactly three pixels.

## Your own icons

With the `derive` feature, `icon_svg!` turns an SVG file of your application
into an `Icon` while compiling. The path starts at the directory of your
`Cargo.toml`. The program holds only the drawing data: no SVG file and no
parser.

```toml
sagui = { version = "0.6", features = ["derive"] }
```

```rust,ignore
use sagui::core::render::Icon;
use sagui::prelude::*;

const LOGO: Icon = sagui::icon_svg!("icons/logo.svg");

fn mark() -> impl View {
    icon(LOGO).accessible_label("Meters")
}
```

The result is used like any other icon: on buttons, in menus and with
`draw_icon`.

What it reads:

- `path`, `line`, `polyline`, `polygon`, `circle`, `ellipse` and `rect`, with
  rounded corners.
- `g` and `transform`. A stroked shape cannot be stretched or skewed.
- `fill` and `stroke` as `currentColor` or `none`, also in a `style` attribute.
  Where a file says nothing about `fill`, the shape is filled, as SVG does,
  with the colour of the icon.
- `stroke-width`. A width of 2 on a 24-unit grid is the normal one, that of
  the Lucide icons. Other widths are thinner or thicker in proportion.
- `fill-rule`.
- Any `viewBox`. It is scaled to fit a square and centred.

Anything else is a build error that names it: other colours, gradients, text,
images, `use`, clipping, masks, opacity, dashes, and caps or joins that are not
round. Caps and joins that a file leaves out are drawn round. Coordinates are
rounded to a tenth of a unit of the 24-unit grid, and everything that is drawn
must be inside the `viewBox`.

Without the macro, `Icon::from_data` takes the byte format documented on `Icon`.

## Adding Lucide icons

`scripts/generate-icons.py` writes `sagui-icons` from an unpacked
`lucide-static` 1.96.0 package:

```sh
python scripts/generate-icons.py path/to/lucide-static
```

## License

The icons come from [Lucide](https://lucide.dev), under the ISC license. Some
derive from Feather, under the MIT license. Both notices are in
[`crates/sagui-icons/LICENSE-LUCIDE`](https://github.com/Levyks/sagui/blob/main/crates/sagui-icons/LICENSE-LUCIDE).
Ship that notice with any program that uses the icons.
