# AI agents

Coding agents know little about sagui, and guess from other libraries. A few lines in the instructions of your project (`AGENTS.md`, `CLAUDE.md` or the like) spare them most of it. Copy these and remove what does not apply:

```text
The user interface is built with sagui, a Rust GUI library. Do not guess its API.

- The guides are Markdown files in the package. Find it with
  `cargo metadata --format-version 1` (manifest_path of sagui), then read
  docs/getting-started.md and the guide of what you build: forms.md,
  data-controls.md, layout-contract.md, popups.md, theming.md.
- Import `sagui::prelude::*`. Views are functions, state is in signals, and
  signals are Copy: move them into closures without clone().
- Text does not wrap unless you call `.wrap()`.
- A row does not wrap: use `wrap_panel` for controls that should.
- Put a page that can be higher than the window in `scroll(..)`, and center a
  form with `.centered(560.)` in a column.
- Give every field a `.label(..)` and every icon button a name.
- Colours and sizes come from the theme. Do not write them down.
- Test behaviour without a window: headless-testing.md. A test finds a control
  by what the user reads: `ui.button("Save").click()`.

After a change of the user interface, look at the real application:
1. sagui-inspect run -- cargo run --features sagui/inspect
2. sagui-inspect tree, then use what you changed: click, fill, press
3. sagui-inspect problems, again after `sagui-inspect resize 480x600`
4. sagui-inspect sheet sheet.png, and look at it once
"This widget" is the one that `sagui-inspect selected` prints.
```

The last part needs the [inspector](inspector.md). It finds what agents tend to miss: in our trials, agents looked at pictures of pages with cut-off text and called them fine. `sagui-inspect problems` says it in words, with the line of code.

An agent without a terminal can use the same through the Model Context Protocol: `sagui-inspect mcp`, or `sagui-inspect mcp --read-only` if it should look and not act.
