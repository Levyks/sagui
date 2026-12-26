# Render benchmark

Times one frame of a few pages in the software, GDI and Direct2D renderers, at
1920 × 1080 (100%) and 4K (200%): the whole window, after a scroll, after the
pointer moves to another row, and a redraw of a button-sized area. Windows only,
and nothing is shown on screen.

```sh
cargo run --release --manifest-path benchmarks/render/Cargo.toml -- [scene] [frames]
```

The scenes are `tree` (240 expanded rows with icons and connector lines),
`table` (200 rows with a drawn icon each) and `chart` (12 full-width curves,
stroked and filled; slow in software). The default is all of them, 24 frames
each, and every figure is a median in milliseconds.

The GDI and software figures are whole frames. The Direct2D figure is the processor
time of the whole program, since the end of its frame waits for the display.

Run it a few times: other work on the machine easily moves a figure by a third.
