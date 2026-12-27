# sagui Layout, Overflow & Diagnostics Contract

This document is the authoritative statement of how sagui handles layout overflow,
clipping, scrolling, and diagnostics. It follows MewUI's philosophy — explicit,
predictable layout contracts instead of magical automatic behavior — with sagui's
own additions where MewUI is silent (notably overflow diagnostics).

## The five rules

1. **Use an explicit scrolling container.** A plain `vstack`/`hstack` that outgrows its
   parent overflows — by design. If content is document-style or unbounded, wrap it
   in `scroll_viewer(...)` explicitly. Rationale: nested scroll-region ambiguity,
   wheel-routing unpredictability, and the fact that application chrome should be
   fixed/flexible rather than scrollable. This matches MewUI and WPF exactly.

2. **Nothing clips implicitly — but hit-testing agrees with painting.** Children may
   paint outside their parent's bounds when not clipped (badges, shadows, decorative
   overflow are legitimate). Because painting does not clip, hit-testing does not
   either: visible overflow content remains clickable. What you see is what you can
   click. The *only* clipping — for both paint and hit-test — is explicit:

   | container | clips children? | mechanism |
   |---|---|---|
   | plain panels (h/vstack, grid, dock, wrap, uniform) | no by default | opt-in `.clip_to_bounds(..)` (reactive) |
   | border/card | no by default | same opt-in |
   | scroll viewer | yes — viewport bounds | semantic, always |
   | splitter panes | yes — per-pane rect | semantic, always: content never crosses the divider |
   | canvas / viewbox / dynamic containers | yes — bounds | semantic, always |
   | tab/nav content hosts, toolbars, grid cells, dock regions | no | overflow there is a design error — see rule 5 |

   Widget semantic clips take precedence over `clip_to_bounds` when both apply.
   The window root is effectively clipped by the presentation surface itself.

3. **Leaf controls respect their constraints.** `measure` never reports a desired
   size larger than the offered constraints, and painting never inks outside the
   arranged bounds. Implemented for: button, label, checkbox, radio, toggle switch,
   segmented control, menu, select, tab headers, text inputs (via the shared
   editor), image. Text that doesn't fit is hard-clipped by default; labels can opt
   into `CharacterEllipsis`/`WordEllipsis` via `.trimming(...)`, which ellipsizes
   using the measured average char width of the actual string.

4. **Sizing is honest, constraints are first-class.** Every node supports reactive
   `width/height/min_width/min_height/max_width/max_height` (`.size`, `.frame_size`,
   `.min_size`, `.max_size`). Stacks measure children with the panel's cross-axis
   constraint but an unbounded main axis — so stacks overflow in the scroll direction
   by design, while children know their real cross-axis width (this is what engages
   trimming/clipping correctly). Stacks report their true desired size even beyond
   `constraints.max` — a deliberate deviation from strict MewUI clamping, because
   scrolling and overflow diagnostics both depend on honest desired sizes.

   Measuring and arranging use the same resolved size. A fixed or maximum size
   wins over a minimum the parent asks for (a window, a flex share, a popup as wide
   as its anchor), a `min_size` wins over both, and nothing is larger than the room
   it is offered: a 412 DIP card in a 300 DIP column is laid out, and wraps its
   text, at 300. Content that cannot shrink to that room is reported as overflow.

5. **Overflow is visible in development, not silent.** The DevTools HUD shows an
   `overflow: N` line (red when nonzero): a count of visible arranged children whose
   bounds escape their parent's bounds in containers that don't clip them. Clipped
   overflow (scroll viewers, splitter panes) is containerized by contract and never
   counts. Popups/overlays are excluded. Use it as a lint: nonzero means either a
   missing `scroll_viewer`/`wrap_panel`, or a missing min-size constraint.
   A control that draws its own parts counts the same way when they do not fit in
   it, and so does text that is cut without an ellipsis or a tooltip to say so: a
   `label`, `text_block`, `button` or `badge` in less width than it needs. Give it
   room, `.wrap()` or a `.trimming(..)`. The label of a checkbox, radio button or
   switch wraps by itself. `segmented`, `radio_group`, `breadcrumbs` and the
   buttons of a `button_group` first give up space around
   their texts, then end the texts in an ellipsis, and are reported (and draw
   nothing outside themselves) only when not even the ellipses fit. A cut option
   of a `segmented`, `radio_group` or `button_group` shows its whole text when the pointer rests
   on it, and its accessible name is always the whole text.

## Aligning controls

`align` lines views up by their edges or their middles. A row or a wrapping panel with `.align_controls()` lines them up by the middle of their control boxes instead: the part of a field between its label and its message. Each widget says where that box is with `Widget::control_box`, which answers with the whole widget unless it says otherwise. A widget of your own that draws a caption or a note around its control overrides it, and a wrapper answers for what it wraps: ask the child with `TreeLayoutCx::control_box` while measuring and add the child's place.

A row without an `align` or `.align_controls()` of its own keeps its views at the top, with one exception: beside a control with a label above it, a button, a text or a field without a label stands in the middle of the control's box and not beside the label. Views much taller than the box stay at the top. `.align(Alignment::Start)` puts everything at the top.

In a wrapping panel a message is wrapped to the width of its own field, not of the line. A view with a `.width(..)` of its own gives that width to what is in it.

## What can be hit

A container that only arranges its children and paints nothing of its own is not
a hit target. Input on its empty space reaches whatever is under it: an earlier
layer of a `stack!`, or the parent.

| view | hit target on its empty space |
|---|---|
| `show`, `either`, `when`, `switch`, `dyn_view`, `transition_content`, `for_each` | never |
| `stack!` (layers), `uniform_grid` | never |
| `responsive`, `breakpoints` | never |
| `col!`, `row!`, `grid!`, `dock!`, `wrap_panel` | only with a `.background(..)` that is not fully transparent |
| `border` | only when its fill or outline is visible. `card` always is |
| `busy_indicator` | only while busy |

Children are tested first in all cases, so a child is hit wherever it is, and a
child that fills its container (a `text` stretched by `show`, for example) covers
what is under it.

The rule does not remove anything from these:

- **A cursor or tooltip on the container** (`.cursor(..)`, `.with_tooltip(..)`)
  keeps its whole area as a target, so both apply over empty space.
- **Widgets that react to input** (`scroll`, `tooltip(..)`, `context_menu`,
  `window_drag_area`, custom widgets) stay targets. Wrapping a bare column in one
  of them covers the column's empty space, and wheel and finger panning over empty
  space inside a scroll view still scroll it.
- **Popups** are surfaces. A press on the empty space of a popup's content does
  not count as a press outside it, so the popup stays open.

To block input behind a layer, give the layer a background. A nearly transparent
one (alpha 1) is enough. Custom widgets opt out with
`Widget::hit_test_visible`.

## The splitter contract

`hsplitter`/`vsplitter(ratio, ...)` keep the ratio compatibility API. The primary
model is `hsplitter_lengths`/`vsplitter_lengths` with reactive `GridLength` panes:

- `Px(n)` — fixed DIPs
- `Auto` — sizes to the child's measured desired size
- `Star(w)` — proportional share of remaining space

Resolution: fixed panes take their sizes first, stars share the remainder. Then
DIP constraints clamp: `min_first/min_second/max_first/max_second` with priority
`min_first > min_second > max_first > max_second` when over-constrained — the first
pane's minimum wins and the second shrinks honestly, never below zero. With no star
panes the pair is fixed: leftover space stays empty, excess is clipped per pane.

Dragging or arrow-key resizing (16 DIPs/press when focused) writes back: ratio mode
updates the ratio clamped into the feasible range; lengths mode writes `Px` into the
first pane and converts an `Auto` second pane to `Star(1)` — configured star/pixel
second panes are *preserved*, a deliberate deviation from MewUI (which rewrites
both). Capture loss (`PointerCancel`) ends drags. Each pane is clip-painted to its
own rect, so content never bleeds across the divider.

`wrap_panel` puts the items of each line at its top; `.align(..)` places them
across the line as it does in a stack.

## The diagnostics contract (DevTools)

DevTools are pull-based and compile-time gated (`devtools` Cargo feature, on by
default; exclude with `--no-default-features` for minimal builds — zero cost):

- The tree times its own layout/paint; hosts commit tick/rasterize/present phases
  via `finish_frame`. Publishing happens once per completed frame, so paint-time
  readers always see one coherent snapshot.
- `FPS` is wall-clock presentation rate (correctly trends to 0 when idle — this is
  a retained GUI); `cost`/`p95` are per-produced-frame times.
- The HUD never writes to the reactive graph — no feedback loops. While visible it
  drives continuous small-rect repaints through the animation tick; while hidden it
  costs nothing. It is hit-test-invisible: clicks pass through to content beneath.
- `overflow: N` is the sagui-only addition described in rule 5.

## What sagui deliberately does NOT do

- No automatic scrolling, shrinking, wrapping, or ellipsis — adaptivity is the
  app author's explicit choice (`scroll_viewer`, `wrap_panel`, `.trimming()`).
- No universal clipping — it would break legitimate overflow (shadows, badges) and
  cost rasterization performance.
- No toolbar overflow-button control (yet) — `wrap_panel` is the interim answer.
- `WrapPanel` lacks MewUI's `ItemWidth`/`ItemHeight` uniform-item sizing — niche,
  not yet justified.

## Equal columns that wrap

`uniform_grid(children).min_column_width(320.)` puts the children in as many equal columns as fit with at least 320 each and the `gap` between them. Use it for sections or cards that stand side by side in a wide window and below each other in a narrow one.

- There are never more columns than visible children, and `.columns(n)` lowers that limit. There is always one, narrower than the minimum when the place is.
- Each row is as tall as its tallest child. Without a minimum width all cells of a `uniform_grid` are the same size.
- Hidden children take no cell. `.rows(n)` is ignored.
- Where the width has no end, as in a horizontal scroll, every visible child gets a column, as wide as the widest of them and at least the minimum.

```rust
# use sagui::prelude::*;
# fn main() {
let page = uniform_grid((label("Left"), label("Right")))
    .min_column_width(320.)
    .gap(24.);
# let _ = page;
# }
```

## The scroll-viewer-in-a-stack anti-pattern

A `scroll_viewer` nested directly inside a `vstack` (without a size constraint) does
NOT scroll: stacks measure children with unbounded main-axis space, so the viewer
happily grows to fit all its content and overflows the window instead. This is the
classic WPF anti-pattern, faithfully inherited. Correct structures:

- put `scroll(content).flex(1)` in a bounded column, or
- make the scroll viewer the root content (it gets the tight viewport), or
- give it an explicit size (`.frame_size`/`.height`), or
- use a dock/grid layout where the viewer fills a bounded region.

The overflow diagnostic flags this mistake immediately — the viewer's own bounds
escape the stack, so `overflow: N` goes red.

### Columns, rows and scrolling

A column defaults to natural width for buttons and labels. Inputs, cards, data controls and tracks prefer to fill the offered width. So does a view that only wraps one of them, such as `stack!`, `show`, `border` or `drop_zone`. A column or row inside a column does not. Use `.fill_width()` or `.hug_width()` for one child, `.align(Alignment::Start)` to opt into intrinsic widths throughout, and `.stretch()` to fill every slot. An explicit frame width is applied inside the slot. `.align_self(horizontal, vertical)` positions a framed view in its slot.

A bounded stack first measures non-flex children, padding and gaps. It divides remaining space by positive `.flex(weight)`, freezing children at their minimums or maximums and redistributing leftover space. If the minima cannot fit, the overflow is visible to diagnostics. On an unbounded axis each child uses its natural size. A collapsed child has no gap. A visible zero-sized child still participates.

```rust
col![
    text("Settings").heading(),
    scroll(text("Long help text").wrap()).flex(1),
    row![spacer(), button("Save")].fill_width(),
].gap(12).padding(16)
```

Scrolling is vertical by default. Use `.horizontal()` for a single horizontal axis or `.both_axes()` for a canvas. Each enabled scroll axis offers unlimited space to its child.

While a scrollbar is shown, `scroll`, `virtual_list` and `virtual_grid` give their content the width (or height) beside it, and the full size while nothing overflows. `.overlay_scrollbars(true)` draws the bar over the content instead.

### Placing a child across a column or row

`.h_align(Alignment::Center)` (or `End`, `Start`) on a child of a column places it in the width of the column at its own size, whatever `.align(…)` the column has. A child that fills the width, with `.fill_width()` or because controls of its kind do, is given all of it and places itself inside, up to its maximum.

In a row and in a line of a `wrap_panel`, `.v_align(…)` does the same up and down. Everywhere else a view gets a slot, both do: a cell of a `grid` or `uniform_grid`, a side or the rest of a `dock!`, the inside of a `border`, a pane of a splitter, the window, and the part of a row or column that `.flex(…)` gives. A view with a `max_width` or `max_height` still takes its slot up to that.

`.centered(560.)` is short for `.fill_width().max_width(560.).h_align(Alignment::Center)`: a centred page of at most 560, which takes the whole window when that is narrower.

```rust
scroll(
    col![
        col![text("Settings").heading(), text_input(name).label("Name")]
            .gap(12)
            .centered(560.)
    ]
    .padding(16),
)
```

## Reading and moving a scroll position

`scroll_handle()` returns a `Copy` handle. Give it to a view with
`.scroll_handle(handle)`, before or after you start using it.

```rust
let log = scroll_handle();
col![
    text(move || format!("{} of {}", log.offset().y, log.max_offset().y)),
    button("Latest").on_click(move || log.scroll_to_bottom()),
    scroll(entries).scroll_handle(log).flex(1),
]
```

- `offset()` and `max_offset()` are tracked. `offset().y == max_offset().y` means the
  view is at the end.
- `set(point)`, `scroll_to_top()`, `scroll_to_bottom()` and `scroll_to(&node_ref)` take
  effect at the next layout, or at the first one if the view is not mounted yet. The
  latest request wins, each one is carried out once, and scrolling by hand cancels one
  that is still waiting.
- `scroll_to` moves as little as needed to show the view, and waits if it does not exist
  yet. It moves only the view that holds the handle, not the scroll views around it.
- Positions are clamped to the content and rounded to whole device pixels. When content
  shrinks the position is clamped, and it does not jump back when the content grows.
- The handle remembers the position. Create it outside a part of the UI that gets
  removed (`when`, `switch`, a page) and the rebuilt view opens where it was.
- Use one handle per view. Two views with one handle both follow requests, but not each
  other; `offset()` reports whichever moved last.

`scroll_to_key(key)` is for data widgets with keyed rows; a plain scroll view ignores it.
The key must have the widget's key type exactly; debug builds warn when it does not.

Both scrollbars of a `scroll` view can be dragged with the pointer or a finger, and a
press on the track jumps there. With both, each track stops short of the corner.

## Layout by available width

A view picks its layout from the size its parent **offers**, never from the size its
content ends up with, so content cannot drive the choice in a loop.

Use `breakpoints` first. It switches between whole views:

```rust
breakpoints(|| col![list(), detail()])
    .at(700., || row![list().flex(1), detail().flex(2)])
```

To keep both layouts and their state across a change, use `responsive` with `either`:

```rust
responsive(|size| either(move || size.get().width >= 600., wide(), narrow()))
```

`responsive` hands the content a `Memo<Size>`. Its builder runs once, so read the size
inside closures; debug builds warn when it is read directly.

What happens to state when the layout changes:

| tool | on a change | state inside the views |
|---|---|---|
| `breakpoints` | old view removed, new one built | **lost** |
| `responsive` + `switch` or `when` | rebuilt | **lost** |
| `responsive` + `show` or `either` | both stay mounted | kept |

Signals and scroll handles created outside survive in every case.

An axis with no limit is `f64::INFINITY`, so check `is_finite()` before doing arithmetic.
`breakpoints` then shows its widest view.

| where the view is | offered width | offered height |
|---|---|---|
| column | the column's width | unlimited, unless the view has `.flex(..)` |
| row | unlimited, unless the view has `.flex(..)` | the row's height |
| vertical scroll view | the viewport's width | unlimited |
| horizontal scroll view | unlimited | the viewport's height |
| `Auto` grid track or splitter pane | unlimited on that axis | |

In a row, give the view `.flex(1)` to make it follow the remaining width.

A new size or band is on screen in the same frame, including the first one.

## The second layout pass

Some widgets learn during layout something their content depends on. Such a widget calls
`TreeLayoutCx::request_second_pass()`. `UiTree::layout` then:

1. finishes the pass it is in;
2. applies the pending reactive changes;
3. lays out once more, in the same frame, if any of them needs layout.

There is at most one extra pass per frame. A request made during the second pass is served
by the next frame, so a widget that keeps asking cannot hang the window. Nothing is extra
when nobody asks, and the overflow report and frame statistics describe only the pass that
is painted. Signal writes made during layout without a request are applied on the next
frame, as before.

`responsive` asks when the size it publishes changes, and `breakpoints` when it has to
change the view it mounted during layout.
