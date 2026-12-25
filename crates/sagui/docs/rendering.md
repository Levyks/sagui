# Rendering in sagui 0.5

The default feature `native` takes the best renderers of the target: Direct2D with GDI behind it on Windows, Canvas 2D in the browser, Android's own Canvas there (see [the Android guide](android.md)), and software on Linux, macOS and elsewhere. A default Windows or browser build does not compile the software renderer. Each renderer also has a feature of its own (`sw`, `gdi`, `d2d`, `canvas`, `wgpu`); with `default-features = false`, name `winit` and `native` or the renderers you ship. Naming a renderer of another platform does nothing. When several are built in, automatic selection tries Canvas (in the browser), Direct2D, GDI, wgpu, then software, skipping unavailable targets. An explicit `run_with_backend` request tries only that backend.

## When a backend fails

A backend which cannot start is skipped. One which stops working while the app runs, after a driver reset or in a remote session, gets three retries of the frame and is then made anew for that window. If it gives up again within 30 seconds, every window moves on to the next backend of the order, with that backend's text measurer. The app is not rebuilt, so focus, scroll positions, open popups and a text composition stay. Layout can shift a little, since fonts measure differently. The host never goes back to an earlier backend. When all have failed, it tries one every two seconds, and whenever the window has to be drawn after a resize. An explicit `run_with_backend` backend is made anew and then retried in the same way.

Log this with `App::on_backend`. It is called at start with the backend in use, again on each change with the reason, once when every backend has failed, and when drawing works again. The host also writes to stderr, which nobody sees in a program built with `windows_subsystem = "windows"`.

```rust
use sagui::prelude::*;

let app = App::new().on_backend(|backend, reason| match reason {
    Some(reason) => eprintln!("drawing with {backend}: {reason}"),
    None => eprintln!("drawing with {backend}"),
});
```

A widget's event handler can read the same name with `Cx::backend_name`.

| Feature | Targets | Presentation and capture |
| --- | --- | --- |
| `sw` | Windows, Linux, macOS and browser canvas | Retained CPU pixmap. Copies changed pixels when the destination has the preceding frame. The portable reference for snapshots. |
| `canvas` | Browser (`wasm32`) | The browser's Canvas 2D context. Clips to the damaged area and skips commands outside it; a resize redraws everything. Text is measured and drawn by the browser. See [the browser guide](wasm.md). |
| `gdi` | Windows | Retained DIB, GDI+ shapes, native ClearType text. `pixels_bgra()` flushes pending drawing. Treat the spare byte of opaque window pixels as unspecified. |
| `d2d` | Windows | Direct2D and DirectWrite. Replays the complete list because the window target can discard its contents. To render without a window, enable `d2d-offscreen` and use `D2dRenderer::offscreen` and `pixels_bgra()`. |
| `wgpu` | Supported desktop adapters | Full-frame GPU rendering. For windowless tests, `WgpuRenderer::new_headless` and `readback()` return an offscreen target and tightly packed premultiplied RGBA8 pixels. Readback waits for GPU completion. |
| `headless` | Windowless | Command recording and semantic queries. Enable `pixels` for software PNG output. |

## The graphics API under wgpu

`wgpu` is asked for one API at a time, since asking about an API loads its drivers: on Windows DirectX 12, then Vulkan; on Linux Vulkan, then OpenGL; on macOS Metal. `WGPU_BACKEND` replaces the order. The instance is made once and kept until the process ends.

OpenGL is not built on Windows: AMD's OpenGL driver (seen with `atio6axx.dll`) can fault when the process exits or hang when a thread ends, in a program using only `wgpu`. Where `WGPU_BACKEND` asks for OpenGL alone there, `wgpu` says so and fails, and an application which chose `wgpu` goes on to the other renderers. Linux keeps OpenGL.

When `wgpu` fails on Windows and the software renderer takes over, it shows after DirectX 12. After Vulkan the window can go on showing the last `wgpu` frame.

## Submit a frame

The common interface is `sagui::core::render::FrameRenderer`. Supply the complete display list in paint order, including when the damage is small. The extent is physical pixels. Geometry, rectangular clips and damage are logical device-independent pixels. Only the renderer converts to device pixels. The clear color, brushes and source images are straight-alpha sRGBA. Raw software output is premultiplied.

```rust
use sagui::core::render::{Frame, FrameError, FrameRenderer, RenderList};
use sagui::prelude::*;

fn draw(renderer: &mut impl FrameRenderer, list: &RenderList) -> Result<(), FrameError> {
    renderer.render(Frame {
        width: 400,
        height: 200,
        scale: 1.25,
        clear: Theme::sagui().colors.window,
        damage: None,
        list,
    })
}
```

A frame with these settings has a 320 × 160 logical viewport. A native presenter may perform a separate blit after rasterization. Acknowledge damage only when both succeed. A resize or DPI change requires a full redraw. Handlers can inspect `FrameError` to distinguish these cases.

- `Invalid` identifies malformed input such as an unpaired clip or truncated RGBA buffer. Correct the command stream.
- `Unsupported` identifies a capability or size limit. For instance, an individual GPU texture must fit the adapter's maximum 2D dimension.
- `Retry` requests a full repaint after a transient failure.
- `TargetLost` requires a new target. The window host discards the old wgpu device and surface and rebuilds them on the next submission. An outdated swap chain only needs reconfiguration. A target which stays lost counts as [a failed backend](#when-a-backend-fails).
- `Occluded` means the host should wait for visibility before trying again.
- `Failed` indicates a failure that retrying the same frame alone cannot resolve. The window host makes the renderer anew at once.

Custom renderers may implement `FrameRenderer` directly. Low-level recorders and drawing contexts implementing `Renderer` receive a blanket implementation which validates a frame before `begin_frame_dirty`, `replay`, `end_frame` and `frame_status`. Calling the phases manually bypasses validation.

## Drawing contracts and limits

- Filled and stroked rectangles use their supplied outer bounds. A rounded rectangle has one shared corner radius. Validated frames reject asymmetric radii. Circle and line strokes are centered on the requested geometry. Antialiasing and native line ends can vary by backend.
- Rectangular clips nest by intersection. A rounded background does not mask its children to a curved outline. A renderer may repaint extra pixels if the target cannot preserve undamaged content.
- Linear and radial gradients, curves, fill rules and dashed paths are drawn by tiny-skia in software, by path geometry and gradient brushes in Direct2D, by GDI+ paths in GDI, and by the context in Canvas 2D. wgpu has neither: it rasterizes such commands on the CPU into cropped RGBA images, with a small built-in flattener, stroker and scanline coverage, on every frame, so large decorations cost it CPU work and temporary memory. Builds without wgpu do not link that code.
- Antialiasing differs on edge pixels. On a 24 DIP test shape at 100% to 200%, no pixel is off by more than 100 of 255 from tiny-skia, and the mean error relative to the ink is at most 10% in Direct2D and 17% in GDI, whose coverage of thin lines is coarser. GDI+ has no square dash caps, so dashes of a square-capped stroke end flat there.
- Images use tightly packed RGBA8. wgpu uses textured quads with premultiplied interpolation, including images larger than 32 × 32. Each submitted batch retains its own texture binding, so a later atlas page cannot overwrite earlier text.
- The unused transform stack, `PaintCx::with_transform`, `transform_decorator` and `rotation_decorator` were removed. In 0.3 none of the four backends applied the recorded affine commands. Position controls through layout. For transformed custom vector art, transform path points before drawing and handle input in the same coordinate system. General interactive subtree transforms are unsupported.

## Fonts

```rust
use sagui::prelude::*;
# fn main() {
# let (regular, bold, code) = (Vec::new(), Vec::new(), Vec::new());

// Usually `include_bytes!("../fonts/Inter-Regular.ttf").to_vec()`.
let app = App::new()
    .font("Inter", regular)
    .font("Inter", bold)
    .font("Plex Mono", code)
    .ui_font("Inter")
    .mono_font("Plex Mono");

let title = label("Orders").font_family("Inter").font_weight(FontWeight::Number(500));
# }
```

- `App::font(name, bytes)` brings a TTF or OTF file with the application, as often as you like. Files given one name make one family. The name is yours and need not be the one inside the file. A font stays until the process ends, and an application which never calls it links none of the code that loads one.
- `App::ui_font` is what `FontFamily::System` stands for and `App::mono_font` what `FontFamily::Monospace` does. Both take a bundled or an installed family, and hold for the whole process.
- `FontWeight::Number(100..=900)` asks for a weight by number. A family without it gives its nearest face, chosen as CSS does: 600 takes Bold, 500 the regular face, 300 a lighter face if there is one.
- `FontSpec::tabular()` gives every digit the same width, so changing numbers do not move. Some fonts, Segoe UI among them, have such digits already.
- `FontSpec::spacing(n)` adds `n` thousandths of the font size after every character. It may be negative.

`font_bytes` still works: one file which replaces the default face of software, wgpu and canvas. A `ui_font` which names a bundled family wins over it.

| | Direct2D | GDI | Software, wgpu | Canvas | Android |
| --- | --- | --- | --- | --- | --- |
| Bundled family by name | Yes, Windows 10 1703 and later | Yes | Yes | Yes, WOFF too | Yes |
| Installed family by name | Yes | Yes | No, the default face | Yes | Yes |
| Weight the family lacks | Nearest face, thickened for heavy weights | The system's nearest, thickened for heavy weights | Nearest face, thickened from 600 up | The browser's nearest, thickened for heavy weights | Nearest face, thickened from 600 up |
| Bundled variable font | Real weights | Default weight only, thickened for heavy weights | Real weights | Real weights | Real weights |
| Tabular digits | The font's `tnum` | The widest digit's room for each | The widest digit's room for each | The widest digit's room for each | The font's `tnum` |
| Letter spacing | Yes | Yes, in whole pixels | Yes | Where the browser has canvas `letterSpacing` | Yes |

Where a font's own `tnum` is used, a font without it keeps its digits as they are. Only the weight axis of a variable font is set; italic comes from a file of its own or from slanting. In Direct2D a weight between the named ones of a variable font takes Windows 10 1809.

In the browser a bundled font loads in the background. The window shows only its background until the browser has read it, then lays the text out again.

GDI and Direct2D find a font by the family name inside the file, so they are given a copy which carries your name. A font collection (`.ttc`) is for software and wgpu only.

## Text and snapshots

Install the chosen renderer’s text measurer before the first layout. Software and wgpu share the optional `swash-text` service for resolving regular, bold and monospace faces, measuring and positioning glyphs. If there is no usable font they use a small bitmap fallback. Of named families these backends know only the [bundled ones](#fonts); any other gets the default face. Characters that face lacks come from system files, described [below](#characters-the-font-lacks). Native Windows backends use bundled and installed families. The software renderer in the browser needs TTF or OTF bytes through `App::font_bytes`. The Canvas renderer uses the browser's fonts; see [the browser guide](wasm.md#fonts).

Portable rendering maps Unicode scalars to glyphs and accumulates advances. Full script shaping and bidirectional layout remain unsupported. Combining marks and some emoji sequences can therefore render differently from native text even when editing respects a grapheme boundary. Native text hinting may also change line breaks at fractional scales.

Italic (`FontSpec::italic`) uses the family's italic face. GDI, Direct2D and the browser slant the upright face themselves when a family has none. Software and wgpu read the italic file that lies beside each system face they load, the first time italic text is drawn or measured. With no such file, which includes `App::font_bytes`, they slant the glyph outlines by 12 degrees and keep the upright advances. A supplied face that is itself italic is not slanted again.

On these two backends monospace Semibold and Bold use the bold file of the monospace family, read the first time it is asked for. On macOS the regular face is thickened instead, because Menlo keeps its bold inside a font collection.

### Characters the font lacks

Software and wgpu take a character that the chosen face lacks from a short list of system files. A file is read the first time a character needs it and is kept once for the whole process, however many windows there are. Chinese, Japanese and Korean files are large: 9 to 20 MB each on Windows.

| Characters | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Han, full-width forms | Microsoft YaHei, Microsoft JhengHei, Yu Gothic, Malgun Gothic | PingFang, Hiragino, Apple SD Gothic Neo | Noto Sans CJK |
| Hangul | Malgun Gothic | Apple SD Gothic Neo | Noto Sans CJK |
| Symbols, emoji in one colour | Segoe UI Symbol, then Segoe UI Emoji | Apple Symbols | Noto Sans Symbols 2 or Symbols, Noto Emoji |
| Colour emoji | Segoe UI Emoji | Apple Color Emoji | Noto Color Emoji |
| Thai | Leelawadee UI | Thonburi | Noto Sans Thai |
| Other letters | Segoe UI | San Francisco | DejaVu Sans, Noto Sans |

The macOS list has never been run. A file that is missing or cannot be read is skipped.

## Linux

The interface font is DejaVu Sans, else Noto Sans, else Liberation Sans, else what `fc-match` names; monospace and bold likewise. The desktop's chosen font is not asked for first.

What was tried: Debian 13 in WSL2, **not a real Linux desktop**. On X11 (a virtual server without a window manager): drawing and fonts at scales 1 and 2, CJK and Thai, menus, popups, dialogs, tooltips, the wheel, dragging tabs, keyboard layouts, dead keys and compose, the clipboard between two programs, files dropped on a window (from a test program), cursor shapes, resizing, a second window, the file dialog through the desktop portal, light and dark through the portal as the setting changes, wgpu on a software Vulkan driver, and no processor use at rest. Web views (`sagui-webview`) on the same X server. On Wayland (WSLg): small windows open and draw; with the gallery's size WSLg's compositor crashed, cause unknown.

Not tried: a custom title bar's moving and maximizing, an input method, a screen reader, any real compositor or window manager. Known to be missing:

- A tray icon needs GTK 3 and libayatana-appindicator (or libappindicator). Without the latter the application runs without an icon and says so. The system reports no clicks and shows no tooltip there, so only the menu works, and a menu meant to be drawn by sagui is the system's own.
- Text copied from an application is gone once it quits, unless the desktop runs a clipboard manager.

The locale's language tag picks the Han forms: `ja` takes the Japanese face first, `zh-TW`, `zh-HK` and `zh-Hant` the Traditional Chinese one, `ko` the Korean one, and everything else the Simplified Chinese one. A language change at runtime measures and draws the text again. Kana use a Japanese face once one has been read.

The line keeps the height and baseline of the chosen face. Bold and Semibold thicken the borrowed outlines, so no second large file is read. Joiners, variation selectors and other default-ignorable characters take no room. A character that no file has is drawn as a box.

### Emoji

A character which Unicode shows as an emoji by default, such as 😀 or ✅, and a symbol followed by U+FE0F, such as ❤️, is drawn in colour. A text symbol such as ✔ ⚠ ❤ © or a digit keeps the colour of the text, and U+FE0E keeps an emoji plain. Emoji keep their colours in disabled controls, as in browsers; a translucent text colour fades them.

Software and wgpu draw colour from a font of the application's own if it has colour, else from the system's emoji font:

| Kind of colour font | Example | Software and wgpu |
| --- | --- | --- |
| Pictures (`CBDT`, `sbix`) | Noto Color Emoji on Debian and Ubuntu | Colour, except on Windows, where the decoder is left out |
| Flat layers (`COLR` version 0) | Segoe UI Emoji | Colour |
| Gradient paints (`COLR` version 1) | Noto Color Emoji on Fedora 39 and later | Colour on Linux and the BSDs. Elsewhere only the flat layers, where the font has them too |

A version 1 font is drawn at its default shape: variation settings are not applied. A glyph which needs a paint this reader does not know, or blending by hue, saturation, colour or luminosity, is drawn as if the font had no colour for it: in one colour from another font, or as a box.

Sequences such as flags, skin tones, keycaps and families become one picture where the font joins them with plain ligatures. Where it needs more than that, the parts are shown side by side: Segoe UI Emoji's families, for example. The browser draws emoji itself with `canvas`; the software renderer in the browser has none.

Direct2D draws emoji in colour, except digit keycaps and symbols which the text font has even with U+FE0F, such as ‼️. GDI draws one colour. In italic text emoji stay upright.

`SoftwareRenderer::pinned` never borrows, and neither does the browser. A desktop application with `App::font_bytes` does.

What software and wgpu draw, on Windows:

| Text | Software and wgpu | GDI and Direct2D |
| --- | --- | --- |
| Latin, Greek, Cyrillic | Drawn | Drawn |
| Chinese, Japanese, Korean | Drawn | Drawn |
| Emoji | Colour, most sequences joined | Direct2D: colour, joined. GDI: one colour, joined |
| Thai | Drawn without shaping: marks may sit wrong | Drawn |
| Arabic, Hebrew | Unsupported: letters unjoined and left to right in proportional text, boxes where the face lacks them | Drawn |

For reproducible visual assertions, use a fixed font with `SoftwareRenderer::pinned`. It forces every style to that face and does not probe OS font files. The [tree fixtures](tree.md) use a test-only font. Command snapshots alone cannot validate clipping, blending or glyph coverage. See [headless testing](headless-testing.md) and the [browser guide](wasm.md).

## Conformance checks

```powershell
cargo test -p sagui-sw -p sagui-gdi -p tiny-gdi -p sagui-wgpu --lib
cargo test -p sagui-d2d --features conformance --lib
```

The second command exercises all four backends on Windows with an available GPU or software adapter. It verifies logical bounds and semantic identity, then compares actual incremental and full redraw pixels for hover, movement, removal and DPI changes at 100% and 125%. Direct2D uses a WIC bitmap for readback and a separate hidden window for target recreation. Across renderers, the test compares interior samples with small per-channel tolerances. It avoids exact comparisons at antialiased edges or across different font engines. On an incremental/full mismatch the test reports a temporary directory containing the scene metadata and actual, expected and difference PNGs.
