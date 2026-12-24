# How well do AI agents build with sagui?

Eight small UI tasks, given to an agent that has the library, its documentation and
nothing else. Hidden tests and pictures say how well it did. The point is to find out what
to improve in sagui, its documentation and its tools, and whether a change helped.

## Running it

```text
python run.py prepare <work> [--sagui REV]   freeze sagui, one project for each task
(start one agent for each folder in <work>/runs, with PROMPT.md as its brief)
python run.py score <work>                   hidden tests, cut-off text, build log
python effort.py <task>=<transcript> ...     what each agent read and looked at
python run.py again <work> <name>            keep this round, start the next one
python run.py check <work>                   the same tests on the reference solutions
```

- Move finished rounds and `check` out of `<work>` before the next round. Agents could find
  the solutions there.
- `cut_off` lists text that is cut off at the side. It counts in no score. It is a first
  try at a check for the inspector.
- Look at the pictures in `score/<task>/shots`. A page can pass every test and look wrong.

## Baselines, 2026-12-24

sagui at `124d0c2` (before 0.5.0), today's documentation, one run for each task.

| All 8 tasks | Sonnet | Haiku |
| --- | --- | --- |
| Hidden tests passed | 51 of 51 | 48 of 51 |
| Pages with text cut off | 0 | 2 |
| Pages that are plainly broken | 0 | 1 |
| Builds, failed builds | 56, 15 | 63, 6 |
| Compile errors | 20 | 12 |
| Pictures looked at | 108 | 54 |
| Tool calls | 194 | 190 |
| Tokens | 976,000 | 918,000 |
| Time for one task | 46 to 203 s | 95 to 171 s |

One of Haiku's three failures is the fault of the task: "scrolls by itself" was taken to
mean that the list moves on its own. The wording is fixed for later rounds. The other two
come from the broken page described below.

### What went wrong, by cause

**Looks wrong and nobody noticed.** Haiku's settings page is squeezed into a third of the
window at 480x520: labels are cut off and the choices spill out of their card. The agent
opened that picture and still reported no overflow. `expect_no_overflow` passes too, because
the content is inside a scroll view. The page was centred with `row![spacer(), content.flex(1),
spacer()]`, where all three share the width.

The cut-off check finds this page (four texts), one more by Haiku and two in the reference
solutions. It raised no false alarm on the other pages.

**Names that do not exist.** A guess made twice, independently, points at the API rather
than the author:

| Guess | Made by | What exists |
| --- | --- | --- |
| `submit_button(..).primary()` | reference, Haiku | it is the main button already |
| `Insets::symmetric(x, y)` | reference, Haiku | `Insets::new(l, t, r, b)` |
| `memo(..)` | reference, Sonnet | `Memo::new(..)` |
| `for_each_keyed(..).gap(n)` | Sonnet | nothing on the list itself |
| `.padding_trbl(..)`, `Align` for `Alignment`, `.stretch()` on an input, `expect_no_text` | once each | |

**Work around the library.**

- A scroll bar covers the ends of rows. Both agents left room by hand in the layout task.
  The reference did not and has the flaw.
- Both limited how many notifications show, because they covered the dialog's buttons.

### Bugs in sagui found on the way

Reproduced and sent to the 0.5.0 work: a click lost when an error appears during the press,
error text cut off under a checkbox, an empty line under a word that had to be split,
notifications over a dialog's buttons.

### How far to trust this

- One run for each task. A difference in a single task may be luck.
- Both models are close to the top of these tests. They show regressions and big mistakes,
  not small gains. Harder tasks are needed for that.
- The app that ran the agents showed them the last messages of the user in the session that
  started them, among them that this is a test. None of the 16
  transcripts contains the solutions or hidden tests. Later rounds should start agents with nothing but the brief.
- The writer of the tasks also wrote the tests and judged the pictures.
