# The application's icon

The icon in the title bar, the taskbar and the list of applications. The icons drawn inside a window are in [Icons](icons.md).

## Windows

Put an `.ico` file into the program. Explorer shows it, and so does every window of the application, with nothing to call. The crate `winresource` does it from a build script:

```toml
[build-dependencies]
winresource = "0.1"
```

```rust,ignore
// build.rs
fn main() -> std::io::Result<()> {
    println!("cargo::rerun-if-changed=app.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set_icon("app.ico")
            .compile()?;
    }
    Ok(())
}
```

Give the file at least the sizes 16, 24, 32, 48 and 256. Windows takes the nearest one for each place and the scaling of the monitor, and a small one drawn for its size is sharper than a large one made smaller.

Any other tool that adds icons works as well. If a program has several, its windows show the first, as Explorer does.

## Linux

The icon is that of the application's `.desktop` file, which the desktop finds by the name given to `App::app_id`:

```ini
# ~/.local/share/applications/dev.example.notes.desktop
[Desktop Entry]
Type=Application
Name=Notes
Exec=notes
Icon=dev.example.notes
```

The file is named after the `app_id`, and the picture goes to `~/.local/share/icons/hicolor/256x256/apps/dev.example.notes.png`. A package puts both under `/usr/share` instead.

## Pixels from the program

`App::icon_rgba` gives the windows an icon while the program runs, for one that is chosen or drawn then:

```rust,no_run
use sagui::prelude::*;

fn main() {
    // Red, green, blue and alpha for each pixel, from the top left.
    let pixels = [0x2b, 0x6c, 0xb0, 0xff].repeat(32 * 32);
    App::new()
        .title("Notes")
        .icon_rgba(pixels, 32, 32)
        .run(|| text("Notes"));
}
```

- **Windows:** it takes the place of the icon of the program in every window, but not in Explorer. It has one size, which Windows scales, so prefer the `.ico` file.
- **Linux:** X11 shows it. Wayland has only the `.desktop` file.
- **macOS and browsers:** it does nothing. The icon is that of the application bundle, or of the page.

The icon of the tray is its own: `TrayIconConfig::icon_rgba`.
