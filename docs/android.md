# Running sagui on Android

An application is one Rust library shown in an Android `View`. Android's own Canvas draws it on the GPU, with the system's fonts, emoji and scripts. There is no other Java or Kotlin library in it.

The Android host is new. It was tried on an emulator with Android 17 (API 37). See [Limits](#limits) before you ship with it.

## Start a project

You need the [Rust targets](https://doc.rust-lang.org/rustc/platform-support/android.html), JDK 17 or later, and the Android SDK with an NDK from version 28 on. Android Studio installs the last two.

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
```

Copy [`templates/android`](../templates/android) and change three names:

- `name` and `[lib] name` in `Cargo.toml`
- `rustLibrary`, `namespace` and `applicationId` in `android/app/build.gradle`
- `app_name` in `android/app/src/main/res/values/strings.xml`

Outside this repository, also give sagui a version instead of a path in `Cargo.toml`. `ndkVersion` in `android/app/build.gradle` must be one you have installed, and `ANDROID_HOME` or `android/local.properties` must say where the SDK is.

| To | Run |
| --- | --- |
| see it on the desktop | `cargo run` |
| install it on a phone or emulator | `cd android`, then `./gradlew installDebug` |
| build for the store | `./gradlew bundleRelease`, after adding a [signing configuration](https://developer.android.com/build/building-cmdline#sign_cmdline) |

`-Pabi=x86_64` or `-Pabi=arm64-v8a` builds for one kind of device only, which is faster. Android Studio does it by itself. Open the `android` folder there.

## The code

```rust
use sagui::prelude::*;

sagui::android_main!(run);

pub fn run() {
    # if false {
    App::new().title("Hello").run(|| text("Hello"));
    # }
}
```

`android_main!` names the function that Android calls, once per process. `App::run` returns at once there, so do nothing after it that must wait for the window. On the desktop the macro does nothing, and `main` calls `run`.

Enable the `android` feature of sagui next to `winit` and a desktop renderer. Each is ignored on the other's systems. Use `Density::Touch` in the theme for finger-sized controls, and [`responsive`](../crates/sagui/docs/theming.md) for narrow windows.

## What the host does

- The application gets the part of the window that no bar, notch or keyboard covers. Its background, and what a dialog dims it with, continue behind the bars.
- Tapping a text field opens the keyboard. Suggestions, corrections and deletion work on the field's text. The field scrolls into view. Passwords and code are not suggested from.
- Back closes the topmost popup or dialog. With none open it leaves the application, after asking `App::on_closing`.
- Light and dark, rotation, split screen and the "remove animations" setting are followed live.
- The application keeps its state while its process lives, also when Android makes a new activity. Save what must outlive the process yourself.
- With the `a11y` feature, screen readers get the same information as on the desktop, through [AccessKit](https://accesskit.dev).
- `ui_dispatcher()` works from any thread, and the clipboard holds text. A mouse and a hardware keyboard work as on the desktop.
- A panic becomes a Java exception with the same message. It is in `adb logcat` under `sagui`.

`SaguiView` can also be placed in a layout of your own. Load the library with `System.loadLibrary` first. There is one application per process, shown by the newest view.

## Look into the running application

The [inspector](../crates/sagui/docs/inspector.md#android) shows the widgets of the application on the device, why they have their size, and what is wrong with them. It also uses the application for tests and AI agents.

## Limits

- One window: `Cx::open_window` does nothing. Tray icons, native file dialogs, web views, file drops and window options such as `size` do not apply.
- Selecting text by touch has no handles and no floating Cut, Copy and Paste bar.
- The user's font size setting is not followed.
- The keyboard is given the whole text of a field on every change, so very long documents will type slowly.
- AccessKit's Android adapter has [open issues](https://github.com/AccessKit/accesskit/issues), such as changes of check boxes that TalkBack does not say.
- `App::font_bytes` is ignored. `App::font_family` takes a family installed on the device.
