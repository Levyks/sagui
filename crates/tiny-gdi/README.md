# `tiny-gdi`

Lightweight, standalone Win32 **GDI + GDI+** 2D drawing canvas in pure Rust with **zero heavy dependencies** (only `windows-sys` on Windows).

Designed for ultra-small native Windows apps and tray utilities that want crisp antialiased shapes, native **ClearType** text, and dirty-region `BitBlt` presentation without pulling in Skia, Direct2D, or GPU drivers.

## Features
- Offscreen 32bpp top-down BGRA `DIBSection` with direct pixel slice access (`pixels_bgra()`)
- GDI+ antialiased rectangles, rounded rectangles, fills, and strokes
- Native Win32 ClearType text rendering (`DrawTextW`) and measurement (`GetTextExtentPoint32W`) with cached `HFONT` handles
- Synchronized GDI + GDI+ integer-snapped clip stack (`push_clip` / `pop_clip`)
- Zero-allocation dirty-region `BitBlt` presentation directly to any Win32 `HWND` (`present_to_hwnd`)
- Compiles cleanly on non-Windows targets (no-op stub) for cross-platform workspaces

## Quick Example

```rust
use tiny_gdi::{GdiCanvas, RectF, Rgba};

fn draw(hwnd: isize) -> Result<(), tiny_gdi::GdiError> {
    let mut canvas = GdiCanvas::new(640, 480, 1.0)?;
    canvas.clear(Rgba::rgb(246, 247, 249));
    canvas.fill_rounded_rect(RectF::new(24.0, 24.0, 180.0, 44.0), 8.0, Rgba::rgb(37, 99, 235));
    canvas.draw_text("Hello ClearType!", 44.0, 38.0, 14.0, Rgba::WHITE);
    canvas.present_to_hwnd(hwnd, None);
    Ok(())
}
```

## License

MIT
