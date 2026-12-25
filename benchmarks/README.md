# Benchmarks

- `growth.py`: what one more page costs in binary size, by kind of page. Run it
  before a release; the numbers in `crates/sagui/docs/binary-size.md` come from it.
- `size-limits.json`: the size limits `scripts/check-size.ps1` enforces.
- `size-limits-wasm.json`: the limit of the small counter in a browser, checked with `-Limits`.

## Size per item type: the split not yet made

The data widgets are generic over the item and key types `(T, K)`. Applications
use few key types and many item types, so most of what a new item type copies
does not need `T`. After reading rows through one function per type
(`Engine::with`) and building the table and its selection outside the generic
code, one more table of a new type costs about 85 KiB in stock release, a list
50, a select 70 and a tree 39.

For one table type in stock release (about 60 KiB of library code when it was
split up): the builder's closure 13 KiB, of which 7 is unwind cleanup; drop
glue 14; engine 13; table model 10. The rest is the page's own function.

The next step would be `Core<K>` and `Engine` over `K` only, with the items
behind a few small accessors (key of a row, text of a column, sort value, row
view) created once by the constructor. Estimate: 8 to 12 KiB less for each new
item type in lists, tables and selects. It changes no public API. It was not
done for 0.5: it touches the engine, list, table and select for too little.
Per-row costs must be measured with it: accessors should be called once per row
and pass, not several times.

Two things already tried: moving the table's settings into a struct without
type parameters made stock release larger, and sharing the signal write path
across closures cost 3 ns for every write.
