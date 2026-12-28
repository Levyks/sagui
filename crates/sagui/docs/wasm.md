# Running sagui in a browser

The browser host mounts one canvas in `#sagui-root` and draws it with one of two renderers: the software renderer (`sw`) or the browser's Canvas 2D context (`canvas`). Applications use the same controls and retained layout as on the desktop: the [documentation site](https://github.com/Levyks/sagui/tree/main/site) shows every control that way. Generated JavaScript bindings and the WASM module are build products.

## Choose a renderer

| | `canvas` | `sw` |
| --- | --- | --- |
| Draws | The browser's Canvas 2D context | tiny-skia and swash in WebAssembly, shown with `putImageData` |
| Text | Browser shaping, per-character fallback, emoji, CJK | One font, one glyph per character; anything it lacks is a box |
| Font | The system UI font; `App::font_bytes` is optional | `App::font_bytes` is required |
| Pixels | Differ between browsers and machines | The same everywhere, for pixel tests |

Choose `canvas` unless the page must look the same on every machine or you compare pixels. With both features enabled, `canvas` is used.

Release builds of the documentation site's module, with its 74 demos, and of the small [counter](https://github.com/Levyks/sagui/blob/main/crates/sagui-wasm-demo/examples/web_counter.rs), in bytes, before and after gzip. JavaScript glue (about 70 KB, 12 KB gzipped) is not included.

| | `canvas` | `sw` |
| --- | --- | --- |
| Documentation site | 2,997,720 / 1,122,467 | not built |
| Counter and text field | 798,383 / 304,557 | 1,932,379 / 686,336 |
| Font the page must also load | none | 310,252 / 146,635 (Inter Regular) |

### Frame times

A [text field over a list of ten thousand rows](https://github.com/Levyks/sagui/blob/main/crates/sagui-wasm-demo/examples/web_frames.rs), 720 × 460 at 100% scaling, in milliseconds. Medians of 60 frames with the 95th percentile after the slash; the first frame is the median of 7 loads. Measured on 24 December 2026 on an AMD Ryzen 7 8700F with 32 GB, Windows 11 (build 26300), headless Chrome 159.0.8154.113 and Firefox 162.0.2, while other builds were running on the machine.

| Browser | Renderer | First frame, from navigation | Of which drawing it | Scroll | Typing |
| --- | --- | --- | --- | --- | --- |
| Chrome | `canvas` | 479 | 162 | 2.2 / 2.8 | 2.6 / 3.1 |
| Chrome | `sw` | 1083 | 265 | 2.2 / 2.8 | 3.4 / 4.3 |
| Firefox | `canvas` | 96 | 4.0 | 0.6 / 0.7 | 0.8 / 1.1 |
| Firefox | `sw` | 132 | 3.0 | 1.1 / 1.7 | 1.5 / 2.1 |

Scrolling and typing frames were the same from run to run within a millisecond, apart from one p95 of 7 ms. The first frame in Chrome was not: over three runs it took 383 to 1083 ms, so do not compare the renderers by it. The page and the module come from the loopback interface, so no download is counted. A frame here is the animation frame the application draws in, ended by reading one pixel back so that the canvas is rasterized inside it; it does not include the handling of the event before it or the browser putting the page on screen. Headless Chrome rasterizes on the CPU, so these are not the times of a browser drawing with the GPU.

To measure again, with `playwright-core` installed as [below](#check-the-browser-integration):

```powershell
foreach ($renderer in 'canvas', 'sw') {
    $features = if ($renderer -eq 'sw') { '--no-default-features', '--features', 'sw' } else { @() }
    cargo build --release --target wasm32-unknown-unknown -p sagui-wasm-demo --example web_frames @features
    $out = "target/web-tools/frames/$renderer"
    wasm-bindgen --target web --no-typescript --out-dir $out target/wasm32-unknown-unknown/release/examples/web_frames.wasm
    Copy-Item crates/sagui-wasm-demo/examples/web_frames.html "$out/index.html"
    Copy-Item tests/consumer/fonts/Inter-Regular.ttf "$out/font.ttf"
}
node scripts/frame-times.mjs
```

## Build your own application

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
# The default features draw with Canvas 2D in the browser.
sagui = "0.6"
wasm-bindgen = "0.2"
```

Export a startup function with `#[wasm_bindgen]`. With `sw`, supply font bytes to `App::font_bytes` before starting the application; see [fonts](#fonts) for `canvas`. The documentation site does this in [Rust](https://github.com/Levyks/sagui/blob/main/site/demos/src/lib.rs) and [TypeScript](https://github.com/Levyks/sagui/blob/main/site/src/lib/live.ts). Set the CSS dimensions of the canvas explicitly. The backing bitmap follows the CSS size and device scale. A 680 × 320 canvas needs 850 × 400 physical pixels at 125% scaling.

## What a browser does not have

Some of the standard library compiles for the browser and fails when it is called. The clock and threads panic, which stops the application:

| Instead of | Use |
| --- | --- |
| `std::time::Instant` and `SystemTime` | the [`web-time`](https://crates.io/crates/web-time) crate, the same types on every target (`std::time::Duration` works) |
| `std::thread::spawn` for a request | `load` or `task` with a future around `fetch`, see [async](async-work.md) |
| `std::thread::spawn` or `sleep` for something regular | `interval` |
| `std::fs`, `FileDialog` and paths | `system::pick_files` and `save_file`, and [`drop_zone`](drag-and-drop.md#files-from-other-applications) for files dropped on the page |

Other crates may call them too. The examples in these guides that start a thread are for the desktop and Android.

When an application panics, sagui writes the message and the line to the browser's console, from `App::run` on. A hook set with `std::panic::set_hook` before that is left in place. The application does not go on after a panic; reload the page.

## Put it on a page

The canvas is appended to the element with id `sagui-root`, or to the element named by `App::mount_id`, or else to the page body. Clicking it gives it the keyboard without scrolling the page.

The keyboard is with the canvas or, while a text field has the focus, with a hidden field next to it (see [typing](#typing)). To ask whether the application has the focus, do not compare with the canvas. Ask the element it is mounted in:

```js
mount.contains(document.activeElement)
```

A WebAssembly instance runs one application. A second `App::run` panics. To show two applications on one page, load two instances, each with its own `mount_id`: two bundles, or one bundle imported twice under different URLs (`./pkg/app.js?first` and `./pkg/app.js?second`), each initialized with `init()`.

A strict Content Security Policy works without `'unsafe-inline'`. This one is enough for an application whose files come from the same server:

```text
default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self'; connect-src 'self'
```

`'wasm-unsafe-eval'` lets the browser compile the module, and `connect-src` lets the page fetch it. Add the servers your application talks to, and `font-src` for `@font-face`. The startup script has to be a file of its own, since the policy also blocks a `<script>` with its code in the page. A `web_view` needs `frame-src` for the address it shows. One made from markup gets the policy of the page, so its scripts and styles, and with them its messages, need `'unsafe-inline'`.

The page around the canvas keeps what the application has no use for, without an option:

- The wheel scrolls the application while something under the pointer can still scroll that way, and otherwise the page, with the browser's own scrolling. A gesture stays where it began until it pauses, so reaching the end of a list does not throw the page away. Ctrl and wheel, which is also a pinch on a touchpad, zooms the page unless a widget takes it. The built-in scrolling widgets leave it alone here; a widget of your own that zooms returns `Propagation::Stop` for it.
- A finger works the same way: it scrolls, drags or slides in the application, and pans the page where there is nothing for it to do there. Taps are unchanged. Double-tap zoom stays off over the canvas.
- Two fingers on something that takes a pinch, such as `zoomable`, are the application's. Elsewhere they zoom the page, unless the first one is already dragging or scrolling something in the application. What the first finger is on decides. A first finger that has already begun to scroll the page keeps the gesture with the browser. While zoomed in, one finger that the application has no use for pans the page. Zoom magnifies the pixels already drawn, so text gets soft. A widget of your own gets the pinch as `Event::Pinch` (see [phone](phone.md)). A page whose own script needs both fingers turns zoom off over the canvas with `#app canvas { touch-action: pan-x pan-y !important }`, where `#app` is the element the application is mounted in.
- Browser shortcuts the application does not use (F5, Ctrl+L, Ctrl+R and the like) reach the browser. The browser never gives a page some of them, such as Ctrl+T and Ctrl+W.
- A canvas with nothing to scroll around it (no larger page, scrolling element or frame) keeps every gesture, so pulling down does not reload the page.

A middle press on the canvas does not start the page's autoscroll.

## Fonts

With `canvas`, text uses the system UI font and `FontFamily::Monospace` the system's monospace font. To bring your own:

- `App::font_bytes` takes one file (TTF, OTF or WOFF) and uses it for every weight. A variable font gives its real weights. A single static face is drawn as it is, so semibold and bold look like regular text. The window shows only its background until the browser has read the bytes.
- `App::font` takes any number of files by name; see [fonts](rendering.md#fonts). Faces can also be declared in the page and named with `App::ui_font`:

```css
@font-face { font-family: Mine; src: url(regular.woff2); font-weight: 400; }
@font-face { font-family: Mine; src: url(bold.woff2); font-weight: 600 700; }
```

  A face that loads after the first frame replaces the fallback text when it arrives. To avoid that change, wait for `document.fonts.load("14px Mine")` and `document.fonts.load("700 14px Mine")` before calling your startup function.
- `App::mono_font` replaces the monospace font for the whole application.

Caret and selection positions come from measuring the text before them, so accents, emoji and CJK line up. sagui has no bidirectional layout: the browser draws Arabic and Hebrew correctly, but the caret and the selection inside a right-to-left run are in the wrong place.

## Typing

Input methods and on-screen keyboards work. A canvas gets neither, so the host keeps a hidden `<textarea>`, and an `<input type="password">` for password fields, next to the canvas. While a text field of the application has the focus, one of them has the keyboard. Keys go on to the application as before.

The hidden field holds the text around your field's caret (all of it up to 2,000 bytes) and the same selection, so the keyboard can suggest, correct, swipe, dictate and delete words. What it does there reaches the focused widget as one `Event::ReplaceText`, to which `max_length`, `accept`, masks, undo and `on_change` apply as to typing. A widget of your own takes part with `Widget::text_input_state` and that event; without them the keyboard only types and deletes.

- A tap on a text field opens the keyboard. A read-only or disabled field opens none.
- A password is typed into a password field, also while the application shows it, and the keyboard is not given its text. Browsers ignore `autocomplete="off"` when deciding what a password manager may do.
- Autocorrect is on for text and multiline fields and off for code, numbers and passwords. Sentences are capitalized in multiline fields only, since a single line may hold a name or an address.
- Text being composed is part of the field's value, underlined, as in a browser. A field with `accept`, a mask or a full `max_length` that refuses it ends the composition.
- `numeric_up_down` asks for the decimal keyboard when its range has no negative values. Multiline and code fields get an Enter key, the others a Done key. A widget of your own says what it takes with `Widget::text_input_kind`.
- When the keyboard opens or the caret leaves the part of the page that shows, the application's scroll containers, and then the page, bring the caret into view.

Tried with Gboard in Chrome on Android, and in Chrome and Firefox on Windows with touch and input methods simulated. **iPhone, iPad and Safari have never been tried**, nor has a desktop input method.

Copy and cut, from the keyboard, a menu or the bar over selected text, write to the system's clipboard. Paste into a text field reads it. With the keyboard the browser brings the text itself. From a menu or the bar it is read with `navigator.clipboard`, which the browser may ask the reader to allow, and the text arrives a moment later.

Browsers have no `navigator.clipboard` on a page that is not served over HTTPS or from localhost. There copy and cut still reach the system during a press or a key, as `Cx::clipboard_set` does in `on_click_with`, but not from a timer or after a request. Paste with the keyboard works too. Where the browser refuses to be read, or has nothing to read with, paste from a menu or the bar gives what the application itself copied last. `Cx::clipboard_get` in your own code returns that too, never what another application copied.

Browser input behavior may differ from desktop. Native OS dialogs, tray integration, desktop backends and a screen-reader DOM mirror are unavailable in this host. An application has one window here: `Cx::open_window` does nothing but write one warning to the console, so use a dialog instead. See [rendering](rendering.md) for text support and limitations.

## Check the browser integration

The checks run in an installed Chrome, on a [page with one field of each kind](https://github.com/Levyks/sagui/blob/main/crates/sagui-wasm-demo/examples/web_fields.html). Use the wasm-bindgen CLI in the version Cargo resolves.

```powershell
npm install --prefix target/web-tools --ignore-scripts --no-audit --no-fund playwright-core
cargo build --release --target wasm32-unknown-unknown -p sagui-wasm-demo --example web_fields
wasm-bindgen --target web --no-typescript --out-dir target/web-tools/fields target/wasm32-unknown-unknown/release/examples/web_fields.wasm
Copy-Item crates/sagui-wasm-demo/examples/web_fields.html target/web-tools/fields/index.html
node scripts/browser-smoke.mjs
node scripts/ime-smoke.mjs
node scripts/touch-smoke.mjs
node scripts/policy-smoke.mjs
node scripts/copy-smoke.mjs
```

`browser-smoke.mjs` tests focus, typing, hover, idle behavior and partial presentation at 100% and 125%, and compares partial redraws with full ones. Pass `--renderer=sw` when the build has `--no-default-features --features sw`, and `--browser=firefox` to run in an installed Firefox, which gets a temporary profile under `target/`. Set `FIREFOX` if it is not in the default Windows location.

`ime-smoke.mjs` replays what Gboard sends on Android, and checks that the page keeps the wheel, the finger (Chrome only) and the shortcuts the application does not use. `touch-smoke.mjs`, for Chrome only, holds a word with a finger and drags a handle of the selection, pinches a `zoomable` and the page around it, asks for a share, a file and a permission, and cuts, copies and pastes through the system's clipboard. `policy-smoke.mjs` serves the page with the [policy above](#put-it-on-a-page) and fails if the browser refuses anything. It takes `--browser=firefox` too, and also checks a web view if the example for `webview-smoke.mjs` is staged. `copy-smoke.mjs`, for both browsers, copies on a page without HTTPS and in a browser that refuses.

The [routes](navigation.md) are checked on a second page, at the root and under a folder:

```powershell
cargo build --release --target wasm32-unknown-unknown -p sagui-wasm-demo --example web_routes
wasm-bindgen --target web --no-typescript --out-dir target/web-tools/routes target/wasm32-unknown-unknown/release/examples/web_routes.wasm
Copy-Item crates/sagui-wasm-demo/examples/web_routes.html target/web-tools/routes/index.html
node scripts/routes-smoke.mjs
node scripts/routes-smoke.mjs --browser=firefox
```

`routes-smoke.mjs` tests the address, Back, Forward, reload, pasted and unknown paths, a guard, the back button of a mouse, Ctrl+click on a link, files dropped on a `drop_zone` and what a panic writes to the console. A server for such an application answers every path of a page with `index.html`, and the page has a `<base href>` for the folder it is in.

Both renderers pass both checks in Chrome 159 and Firefox 162 on Windows. Safari has not been tried.
