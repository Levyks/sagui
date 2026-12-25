# Running sagui on Android

An application is one Rust library shown in an Android `View`. Android's own Canvas draws it on the GPU, with the system's fonts, emoji and scripts. There is no other Java or Kotlin library in it.

The Android host is new. It was tried on an emulator with Android 17 (API 37) and on one phone. See [Limits](#limits) before you ship with it.

## Start a project

You need the [Rust targets](https://doc.rust-lang.org/rustc/platform-support/android.html), JDK 17 or later, and the Android SDK with an NDK from version 28 on. Android Studio installs the last two.

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
```

Copy [`templates/android`](https://github.com/Levyks/sagui/tree/main/templates/android) and change three names:

- `name` in `Cargo.toml`, leaving `[lib] name` as it is
- `namespace` and `applicationId` in `android/app/build.gradle`
- `app_name` in `android/app/src/main/res/values/strings.xml`

Outside this repository, also give sagui a version instead of a path in `Cargo.toml`. `ndkVersion` in `android/app/build.gradle` must be one you have installed, and `ANDROID_HOME` or `android/local.properties` must say where the SDK is.

| To | Run |
| --- | --- |
| see it on the desktop | `cargo run` |
| install it on a phone or emulator | `cd android`, then `./gradlew installDebug` |
| build for the store | `./gradlew bundleRelease`, after adding a [signing configuration](https://developer.android.com/build/building-cmdline#sign_cmdline) |

The signing key and its passwords are not for the repository: the template's `.gitignore` leaves out `*.jks`, `*.keystore` and `keystore.properties`. Keep a copy somewhere safe, as an update must be signed with the same key.

`-Pabi=x86_64` or `-Pabi=arm64-v8a` builds for one kind of device only, which is faster. Android Studio does it by itself. Open the `android` folder there.

## The code

```rust
use sagui::prelude::*;

sagui::android_main!(run);

pub fn run() {
    App::new().title("Hello").run(|| text("Hello"));
}
```

`android_main!` names the function that Android calls, once per process. `App::run` returns at once there, so do nothing after it that must wait for the window. On the desktop the macro does nothing, and `main` calls `run`.

The default features of sagui draw with the system's Canvas on Android and with the best renderer elsewhere. With `default-features = false`, name `android` next to `winit` and a desktop renderer: each is ignored on the other's systems. Use `Density::Touch` in the theme for finger-sized controls. [Views for phones](phone.md) has pages, sheets, a bottom bar and gestures.

## What the host does

- The application gets the part of the window that no bar, notch or keyboard covers. Its background, and what a dialog dims it with, continue behind the bars.
- Tapping a text field opens the keyboard. Suggestions, corrections and deletion work on the field's text. The field scrolls into view. Passwords and code are not suggested from.
- Holding a word selects it, with handles, the system's magnifier and a bar with Cut, Copy and Paste. Holding anything else opens its context menu.
- Back closes the topmost popup or dialog, then the top page of a `page_stack`, then whatever `.on_back(..)` asks for. With nothing to close it leaves the application, after asking `App::on_closing`. `Cx::close_window` asks it too, as on the desktop.
- Light and dark, the text size, rotation and split screen are followed live. "Remove animations" is read when the view is made.
- Content pulled past its end stretches, and the phone vibrates when something is held, armed or moved step by step.
- The application keeps its state while its process lives, also when Android makes a new activity. Save what must outlive the process yourself.
- With the `a11y` feature, screen readers get the same information as on the desktop, through [AccessKit](https://accesskit.dev).
- `ui_dispatcher()` works from any thread, and the clipboard holds text. A mouse and a hardware keyboard work as on the desktop, dead keys for accents included.
- Links, sharing, pickers, saving, permissions and notifications go through [`sagui::system`](system.md).
- The id that `system::on_notification` hears is no proof of anything. Do not let a tap alone delete, pay or send: show what it is about and let the user act there.
- One activity shows the application: the template's manifest has `launchMode="singleTask"`, so that no second one is made over it. Keep that line, also for an activity of your own.
- A panic, also one in the function given to `android_main!`, becomes a Java exception with the same message. It is in `adb logcat` under `sagui`.

`SaguiView` can also be placed in a layout of your own. Load the library with `System.loadLibrary` first. There is one application per process, shown by the newest view; an older one takes it back when its window is seen or gets the focus again.

## Look into the running application

The [inspector](inspector.md#android) shows the widgets of the application on the device, why they have their size, and what is wrong with them. It also uses the application for tests and AI agents.

## Backups and secrets

The template's manifest says `allowBackup="true"`. Android then copies the application's files, databases and preferences to the user's Google account and to a new phone. That is good for documents and settings, but passwords and login tokens go along if the application writes them to those files.

An application that stores secrets has these choices:

- Keep them in the folder that `Context.getNoBackupFilesDir()` names, which no backup takes. The cache folder is left out too, but the system may empty it.
- Name the files to leave out in [backup rules](https://developer.android.com/identity/data/autobackup): `dataExtractionRules` for Android 12 and later, `fullBackupContent` for older ones.
- Set `allowBackup` to `false`. From Android 12 on, some manufacturers still copy the files directly to a new phone, so use the rules as well.

Encrypt secrets with a key from the Android Keystore, wherever they are. The key never leaves the phone, so a restored copy cannot be read: treat it as missing and ask the user to sign in again. sagui has no secure storage of its own.

## Limits

- One window: `Cx::open_window` does nothing. Tray icons, `FileDialog` (use [`system::pick_files`](system.md)), file drops and window options such as `size` do not apply. A web view fails at once and says that web pages cannot be shown here.
- The user's text size changes the sizes of the theme. A size you give to one view, or a theme you give to `theme_scope`, stays as it is; [`theme_scope_with`](theming.md#part-of-the-window) starts from the scaled theme.
- The keyboard is given the whole text of a field on every change, so very long documents will type slowly.
- AccessKit's Android adapter has [open issues](https://github.com/AccessKit/accesskit/issues), such as changes of check boxes that TalkBack does not say.
- When Android ends the process while a file picker or another screen of the system is in front, the answer is lost: the application starts anew and the callback never runs.
- Android does not say that a permission is refused for good, so sagui notes a refusal in the folder that backups leave out. After a refusal, if the user allows the permission and takes it back in the system's settings without the application looking in between, `system::permission` may say `Denied` while a request would still ask. One refused only in the settings or by a device's administrator says `Prompt`.
- `App::font_bytes` is ignored. `App::font` and `App::ui_font` work; see [fonts](rendering.md#fonts).
