# Competitor benchmark applications

These are the exact sources of the comparison applications whose measurements
appear in `docs/benchmarks.md`. Each implements the same application shape as
`crates/sagui/examples/bench_app.rs`: a 780x560 window with a top bar, form
controls, and a 2,000-row virtualized list.

They are independent cargo projects (own `[workspace]` marker) and are NOT
part of the sagui workspace. Build any of them with:

```powershell
cd benchmarks/competitors/bench-egui   # or iced / slint / floem
cargo build --release
```

Version pins are in each `Cargo.lock`. Memory measurement methodology is in
`docs/benchmarks.md`; `scripts/measure_benchmarks.sh` automates the sagui rows.
