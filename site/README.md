# The sagui website

Astro, plain CSS, and live demos that are sagui compiled to WebAssembly.

```powershell
npm install
npm run dev      # http://localhost:4321, rebuilds the demos when their Rust changes
npm run build    # dist/, with a release build of the demos; SITE_BASE=/sagui for a sub-path
npm test         # runs the tests of the demos, which the home page shows
npm run check    # follows every link of dist/, opens every page in Chrome or Edge, and
                 # tries a tree and a theme change in a running demo
```

It needs the `wasm32-unknown-unknown` target and `wasm-bindgen` in the version of
`demos/Cargo.toml`, on the path or in `WASM_BINDGEN`.

- Guides are read from `../crates/sagui/docs`, a folder named once, in
  `scripts/guide-links.mjs`.
  `src/data/guides.ts` has their order.
- A demo is a file in `demos/src/demos`, its name in `demos/src/demos.rs`, and a line in
  `demos/sizes.txt`: name, width, height, then optionally the height on a phone.
  The page shows that same file as its source. `scripts/stills.mjs` photographs it for the
  component overview.
- `src/data/controls.ts` lists the component pages.
- `src/data/inspected` and `public/inspected` are what the inspector answered and showed for
  `demos/examples/settings.rs`. Record them again when its output changes.
- `src/data/measures.ts` repeats numbers of `docs/benchmarks.md` and the guides. `null` shows
  "Not measured yet".

`.github/workflows/site.yml` does the same for every change, and publishes only from the main branch.
