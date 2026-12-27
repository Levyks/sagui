# Benchmarks

- `growth.py`: what one more page costs in binary size, by kind of page. Run it
  before a release; the numbers in `crates/sagui/docs/binary-size.md` come from it.
- `size-limits.json`: the size limits `scripts/check-size.ps1` enforces.
- `size-limits-wasm.json`: the limit of the small counter in a browser, checked with `-Limits`.

## What makes a program large

Found while making 0.6 smaller, with the linker's map of a real application:

- A third of a program was what cleans up while a panic unwinds. It is made for each
  place where something that needs cleaning is held while a call may unwind. So a small
  function that takes a value, such as `RenderList::push`, is `#[inline(never)]` when
  many places call it, and closures are held in `RcFn` and `BoxFn`, whose drop does not
  unwind.
- What knows an item or key type is compiled for each. The engine, tables, lists,
  selects and trees hold items as `dyn Any` and keys as numbers.
- Judge a change by a real application with common crates such as `serde_json`. An own
  parser of numbers saved 6 KB in the form and cost 8 in such an application.
