# Theming

A `Theme` holds the colours, sizes and text styles of the application. It is a
small `Copy` value, so you build one, pass it around and compare it.

## Presets and modifiers

| Constructor | Look |
| --- | --- |
| `Theme::sagui()` | The default: near-black main button, purple for what is checked, selected or focused |
| `Theme::windows()` | Windows 11: blue main button, smaller corners, stronger input bottom edge |

Both start light. Chain what you want to change, in any order:

```rust,ignore
let theme = Theme::sagui()
    .dark()                  // or .light()
    .accent(Accent::Blue)    // Indigo, Blue, Purple, Pink, Red, Orange,
                             // Amber, Green, Teal, Cyan or Custom(color)
    .radius(10.0)            // control corners; containers and checkboxes follow
    .density(Density::Touch); // Compact 26, Comfortable 32, Touch 44 DIP
```

`.accent` replaces the accent, its text, selection, pill and focus colours in
both modes; in the Windows theme the main button follows too. `Indigo` and
`Blue` are tuned by hand. Other accents are derived so that text keeps a
contrast of at least 4.5:1, so a very light colour is darkened in light mode and
a very dark one is lightened in dark mode.

## Applying it

```rust,ignore
// Follows the system's light/dark setting, also while running.
App::new().theme(Theme::windows())

// The mode was chosen, so it stays dark on a light system.
App::new().theme(Theme::sagui().dark())

// Follows the system, with a theme of your own for each mode.
App::new().theme((light, dark))

// Overrides whatever the theme says.
App::new().theme(Theme::sagui()).theme_mode(ThemeMode::Light)

// The application decides: a signal, memo or closure is used as is.
let night = signal(false);
App::new().theme(move || {
    if night.get() {
        Theme::sagui().dark()
    } else {
        Theme::sagui()
    }
})
```

| `App::theme(..)` | `ThemeMode::System` (default) | `ThemeMode::Light` / `Dark` |
| --- | --- | --- |
| A theme | Follows the system | That mode |
| A theme made with `.dark()` or `.light()` | Stays as chosen | That mode |
| `(light, dark)` | The one the system asks for | That one of the two |
| Signal, memo or closure | Its value | Its value |

On Linux and the BSDs the setting is the desktop portal's `color-scheme`, followed
as it changes. Without a portal, "the system" is light.

Only `.dark()` and `.light()` choose a mode. The native title bar follows the
theme's `dark` flag. With a pair it follows the system, so give a dark theme as
the second one.

`theme_scope(theme, view)` restyles one part of the window.

## Changing single values

```rust,ignore
let theme = Theme::sagui().configure(|t| {
    t.button.radius = 0.0;
    t.colors.window = Color::from_hex(0xF4F1EA);
});
```

Nothing is recomputed from an edit, so put `configure` last. Changing between
light and dark (by `.dark()`, `.light()` or by following the system) loads the
colours of that mode again, which drops colour edits; size edits stay. To keep
your own colours in both modes and still follow the system, pass a pair, which
is used exactly as configured:

```rust,ignore
let light = Theme::sagui().configure(|t| t.colors.window = Color::from_hex(0xF4F1EA));
let dark = Theme::sagui().dark().configure(|t| t.colors.window = Color::from_hex(0x14130F));
App::new().theme((light, dark))
```

For one button, `.style` receives the finished style:

```rust,ignore
button("Flat").style(|style, _theme, _flags| ButtonStyle {
    radius: 0.0,
    ..style
})
```

## Tokens

- `theme.colors`: `window`, `surface`, `surface_raised`, `hover`, `pressed`,
  `text`, `muted`, `disabled_text`, `disabled_fill`, `hairline` (containers),
  `control` (checkbox, radio, switch outlines), `field` and `field_bottom`
  (inputs), `accent`, `on_accent`, `accent_ink`, `selection`,
  `selection_inactive`, `pill`, `on_pill`, `primary` (and `_hover`, `_pressed`),
  `on_primary`, `danger`, `success`, `warning` (each with a `_soft` background),
  `focus_ring`, `focus_soft`, `tree_line`, `track`, `scrollbar`, `shadow`,
  `scrim`.
- `theme.metrics`: shared heights, icon and checkbox size, corner radii, gaps
  and window padding.
- `theme.typography`: `title`, `heading`, `body`, `label`, `caption`, `code`,
  each with size, line height and weight.
- `theme.button`, `input`, `check`, `container`, `row`, `floating`: sizes that
  belong to one kind of widget.
- `theme.motion`: how long a hover or press look takes to fade (`fade`) and
  how long a switch thumb, tab underline, segment or disclosure arrow takes to
  move (`slide`).

`metrics` and the per-widget groups are filled together by the presets,
`.radius` and `.density`. Editing one by hand does not change the other.

The colours of highlighted code in `code_box` are not theme tokens. It has one
fixed palette for light themes and one for dark themes.

## Text

`label` and `text_block` take `.title()`, `.heading()`, `.field_label()`,
`.description()`, `.caption()` and `.code()`, and the colours `.muted()`,
`.danger()`, `.warning()` and `.success()`. They follow the theme when it
changes. `.font_size`, `.font_weight` and `.color` override them.
`text_block` and `markup_text_block` also take `.padding`.

`.italic()` slants a `label`, a `text_block` or one `Run` of a
`markup_text_block`. It combines with `.bold()` and `.monospace()`, and in a
`FontSpec` it is `FontSpec::new(family, weight).italic()`. No theme style is
italic.

```rust,ignore
label("Draft").italic();
markup_text_block(vec![
    Run::new("Saved as "),
    Run::new("report.pdf").italic(),
]);
```

The slant of the last letter reaches past the text's advance, so these widgets
are a little wider than the advance: 0.2 of the font size. A custom widget that
draws italic text with `draw_text_styled` should leave that room itself and
include it in `paint_bounds`, on both sides, since a `j` also reaches back.

## Motion

Hover and press looks appear at once and fade out. Switches, underline tabs,
segmented controls and expander arrows move to their new place, and expanders
and the navigation pane slide open and shut. Menu and list
rows highlight at once. `App::reduced_motion(true)` turns all of it off; without
that call Windows, macOS and the web follow the system setting, and Linux
keeps the motion on. A window at rest draws no frames and sets no timers.

A custom widget keeps a `Transition` and asks it for the value while painting:

```rust,ignore
// struct Lamp { glow: Transition, on: bool }
fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
    let slide = cx.theme().motion.slide;
    let on = f64::from(u8::from(self.on));
    let glow = self.glow.toward(cx, u32::from(self.on), on, slide);
    // paint with `glow`, from 0 to 1
}
```

## Custom widgets

`PaintCx::theme()` and `TreeLayoutCx::theme()` return the theme in effect,
including any `theme_scope`:

```rust,ignore
fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
    let theme = cx.theme();
    cx.fill_rect(bounds, theme.colors.surface);
}
```
