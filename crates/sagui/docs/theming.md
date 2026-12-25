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

A button that switches between light and dark starts from what is on screen. Until the user has chosen, that is what the system is set to, so ask `system_dark()` while the view is built. Otherwise the first click does nothing on a dark system.

```rust
fn theme_button(mode: RwSignal<ThemeMode>) -> impl View {
    let system = system_dark();
    let dark = memo(move || match mode.get() {
        ThemeMode::System => system.get(),
        mode => mode == ThemeMode::Dark,
    });
    let label = move || String::from(if dark.get() { "Light" } else { "Dark" });
    button(label).on_click(move || {
        mode.set(if dark.get_untracked() {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        });
    })
}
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

`theme_scope(theme, view)` restyles one part of the window with a whole theme.
To change a few values and keep the rest of the window's, use
[`theme_scope_with`](#part-of-the-window).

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

## Changing one control

`.style` receives the finished style of the theme for the current state and
returns the one to paint, so you change what you name and keep the rest:

```rust,ignore
button("Flat").style(|style, _theme, _state| ButtonStyle {
    radius: 0.0,
    ..style
});
slider(volume, 0.0, 100.0).style(|style, theme, _state| SliderStyle {
    fill: theme.colors.success,
    track_height: 6.0,
    ..style
});
toggle_switch("Wi-Fi", wifi).style(|style, theme, _state, on| ToggleStyle {
    track: if on { theme.colors.success } else { style.track },
    ..style
});
```

| Control | Style | Fields |
| --- | --- | --- |
| `button` | `ButtonStyle` | `background`, `foreground`, `border`, `radius` |
| `checkbox`, `radio_button`, `radio_group` | `CheckStyle` | `background`, `border`, `mark`, `radius` |
| `toggle_switch` | `ToggleStyle` | `track`, `knob` |
| `slider`, `range_slider` | `SliderStyle` | `track`, `fill`, `thumb`, `border`, `track_height` |
| `progress_bar` | `ProgressStyle` | `track`, `fill`, `radius` |
| `badge`, `count_pill` | `BadgeStyle` | `background`, `foreground`, `border`, `radius` |
| `tab_control`, with `.strip_style` | `TabsStyle` | `indicator`, `text`, `selected_text`, `selected_fill`, `hover`, `radius` |
| `text_box`, `password_box`, `multi_line_text_box`, `numeric_up_down`, `select`, `date_picker`, `date_range_picker`, `time_input`, `color_picker`, `code_box` | `InputStyle` | `background`, `border`, `radius` |

- A check box also tells the closure its `CheckState`, which may be `Mixed`, and
  a switch or radio button whether it is on. A radio group calls it for each
  option, with that option's state. While a switch moves, or the pointer comes over a
  control, the closure is called for both ends and the results are blended.
- A disabled control keeps the disabled colours, the focus ring is painted by
  the control, and a radius larger than the control is clamped.
- On a tab control `.style` picks underline, card or pill, so its colours are
  `.strip_style`.
- A field with a wrong value keeps the line that says so.
- On a select or picker `.style` changes the closed field, not what it opens.
- A style changes paint only. Sizes that take room are tokens, below.
- Later releases may add fields: write a style from the given one, with `..`.

```rust,ignore
tab_control(page, pages)
    .style(TabStyle::Pill)
    .strip_style(|style, theme, _state| TabsStyle {
        selected_fill: theme.colors.accent,
        selected_text: theme.colors.on_accent,
        ..style
    });
text_box(query).style(|style, theme, _state| InputStyle {
    background: theme.colors.window,
    radius: 16.0,
    ..style
});
```

`card` and `border` need no style: they have `.background`, `.border_color`,
`.border_width` and `.corner_radius`. Edges and corners can differ:

```rust,ignore
// A line under a heading, and no other. A `border` needs a colour for it.
border(label("Title"))
    .border_color(line)
    .border_widths((0.0, 0.0, 0.0, 1.0)); // left, top, right, bottom

// Round at the top, square at the bottom.
card(label("Header")).corner_radii((9.0, 9.0, 0.0, 0.0)); // clockwise from top left
```

The corners shape the background and the line. They do not clip the content, so
give rounded corners padding when the content fills its box.

## A look of your own

Tokens change every control of a kind, `.style` changes one. Here smaller
corners and larger sliders and switches apply to all, and one switch and one
slider get colours of their own:

```rust,ignore
fn paper() -> Theme {
    Theme::sagui().radius(2.0).configure(|t| {
        t.slider.thumb = 20.0;
        t.slider.track = 6.0;
        t.toggle.width = 44.0;
        t.toggle.height = 24.0;
        t.progress.height = 10.0;
        t.badge.radius = Some(2.0);
    })
}

fn network(volume: Signal<f64>, wifi: Signal<bool>) -> impl View {
    let form = col![
        toggle_switch("Wi-Fi", wifi).style(|style, theme, _state, on| ToggleStyle {
            track: if on { theme.colors.success } else { style.track },
            ..style
        }),
        slider(volume, 0.0, 100.0).style(|style, theme, _state| SliderStyle {
            fill: theme.colors.text,
            border: theme.colors.text,
            ..style
        }),
        progress_bar(volume),
        badge("Connected").success(),
    ]
    .gap(12.0);
    theme_scope(paper(), form)
}
```

`theme_scope` keeps the look to one part of the window; for the whole
application, pass `paper()` to `App::theme`.

## Part of the window

There are two scopes:

- `theme_scope(theme, view)` shows `view` in `theme`, whatever is around it: a
  dark side bar in a light window.
- `theme_scope_with(|theme| …, view)` starts from the theme around it. Use it to
  change sizes or single colours, and the part still follows light and dark, the
  accent, the density and the user's text size.

```rust,ignore
fn toolbar(actions: impl View) -> impl View {
    theme_scope_with(
        |theme: Theme| theme.configure(|t| t.button.padding_x = 8.0),
        actions,
    )
}
```

The closure runs again when the theme around it changes, or a signal that it
reads. `theme.dark` tells the mode, and `.dark()` and `.light()` change it for
the part. The theme it is given has the user's text size already. `.density(…)`
sets heights anew and so drops the room that larger text had, so change single
heights with `configure` where that matters. Scopes nest: an inner
`theme_scope_with` starts from the outer one, and an inner `theme_scope` is
itself.

What a widget inside a scope opens for itself takes the scope's theme and
follows it: the list of a select or picker, menus and submenus, tooltips,
`popup()`, suggestions and drag previews. Dialogs, sheets and toasts belong to
the window and keep its theme. A scope in the content of a popup wins.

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
- `theme.motion`: how long a hover or press look takes to fade (`fade`), how
  long a switch thumb, tab underline, segment or disclosure arrow takes to move
  (`slide`), and how long the pointer rests before a tooltip appears
  (`tooltip_delay`, 500 ms).

The other groups hold the sizes of one kind of widget, in DIPs. Where two
values are given, the second is that of `Theme::windows()`.

| Group | Tokens and their defaults |
| --- | --- |
| `theme.button` | `height` 32, `radius` 7 / 4, `padding_x` 16, `padding_y` 6, `focus_width` 2, `focus_gap` 2 |
| `theme.input` | `height` 32, `radius` 7 / 4, `padding_x` 10, `padding_y` 6, `ring_width` 2 |
| `theme.check` | check box and radio button: `size` 16, `radius` 4 / 3, `gap` 8 |
| `theme.toggle` | switch: `width` 32, `height` 18 |
| `theme.slider` | `thumb` 16, `track` 4 |
| `theme.progress` | `height` 6 |
| `theme.badge` | `radius` `None` (round ends), `padding_x` 8, `padding_y` 2 |
| `theme.toast` | `width` 364 |
| `theme.container` | `radius` 9 / 6, `padding` 16 |
| `theme.row` | `height` 32, `radius` 4 / 3, `padding_x` 8, `accent_bar` 0 / 3 |
| `theme.floating` | menus and popups: `radius` 9 / 6, `padding` 4, `row_height` 28, `row_radius` 4 / 3; a dialog on a phone: `sheet_radius` 9 / 6 |
| `theme.tabs` | tab strips: `height` 36, `padding_x` 12, `radius` 7 / 4, `indicator` 2 |
| `theme.scrollbar` | `width` 4, `hover_width` 8 |
| `theme.table` | `header_height` 32 |
| `theme.bars` | on a phone: `page_height` 40 (the bar of a `page_stack`), `bottom_height` 50 (the bar of a `navigation_view`) |

`metrics` and these groups are filled together by the presets, `.radius` and
`.density`. Editing one by hand does not change the other: a larger
`check.size` leaves the switch and the slider as they were.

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

### Tabular digits and letter spacing

`.tabular_digits()` gives every digit the same width, so that a total which
changes does not move and figures in a column line up. `.letter_spacing(n)` adds
space after every character, in thousandths of the font size; a negative value
moves them together. `label`, `text_block` and a table `Column` take both, and in
a `FontSpec` they are `.tabular()` and `.spacing(n)`.

```rust,ignore
label("1,204.50").tabular_digits();
label("OVERVIEW").letter_spacing(80);
Column::number("Total", |order: &Order| order.total);
```

`Column::number` columns, their totals and the value of a `metric_card` have
tabular digits without asking. A face whose digits are already equally wide, as
Segoe UI's are, is drawn as it would be without. Letter spacing counts wherever a
text is measured: its size, where it wraps, where it is cut and the marks of a
table search. In a table it applies to the cells and totals, not the headings or
views of your own.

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
