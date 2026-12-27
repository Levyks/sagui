# System services

Links, sharing, files and folders, permissions and notifications, with the same calls on every platform. They are in `sagui::system`. Remembering the window and running one copy of a desktop application are in [Desktop applications](desktop.md).

```rust
use sagui::prelude::*;

fn view() -> impl View {
    let said = signal(String::new());
    col![
        button("Open the website").on_click(move || {
            if let Err(error) = system::open_url("https://example.com") {
                said.set(error.to_string());
            }
        }),
        button("Choose a picture").on_click(move || {
            let picker = system::FilePicker::new().images();
            let asked = system::pick_files(picker, move |files| {
                said.set(match files.first() {
                    Some(file) => file.name().to_owned(),
                    None => "Nothing chosen".to_owned(),
                });
            });
            if let Err(error) = asked {
                said.set(error.to_string());
            }
        }),
        text(move || said.get()),
    ]
}
```

## The user's clock

`sagui::utc_offset(at)` says how many seconds the user's clock is ahead of UTC at a moment, with the daylight saving time of that moment. The moment is in seconds since the start of 1970, as `SystemTime` and most servers count:

```rust
let local = at + i64::from(sagui::utc_offset(at));
let (hour, minute) = (local.rem_euclid(86_400) / 3600, local.rem_euclid(3600) / 60);
```

It works everywhere, needs no window and no time zone data in the program. A test fixes it with `TestApp::builder().utc_offset(-3 * 3600)`.

## How the calls answer

- Call them on the UI thread, such as in `on_click`.
- A platform that cannot do something says so: `Err(SystemError::Unsupported)`, or `PermissionState::Unsupported`.
- A function that takes a callback returns a `Result`. After `Err` the callback is dropped and never runs. After `Ok` it runs once, on the UI thread, later, and may write signals.
- A callback may run after its view went away. Write to signals that live as long as the request, such as ones of the application.

| Call | What it does |
| --- | --- |
| `languages()` | the languages the user chose, preferred first; also before the application starts, see [localization](localization.md#the-language-of-the-user) |
| `open_url(url)` | opens an `http`, `https`, `mailto`, `tel`, `sms` or `geo` address; no other scheme |
| `share(Share::text("..").title("..").url("..").file(name, mime, bytes))` | offers it to another application |
| `pick_files(FilePicker::new().images().multiple(), done)` | `done` gets the files, none if cancelled |
| `pick_folder(done)` | `done` gets the folder as a path, `None` if cancelled |
| `open_path(path)` | opens a file or a folder in the application the system has for it |
| `reveal_path(path)` | shows it in the file manager, selected |
| `save_file(name, mime, bytes, done)` | lets the user choose where; `done` gets the result, `Cancelled` included |
| `permission(Permission::Camera)` | how it stands: `Granted`, `Denied`, `Prompt` or `Unsupported` |
| `request_permission(permission, done)` | asks the user, and tells `done` how it stands then |
| `notify(Notification::new(id, "Title").body(".."))` | shows a notification; the same id replaces it |
| `cancel_notification(id)` | takes it away |
| `on_notification(\|id\| ..)` | hears taps, also the one that started the application; register once, at the start |

With the `dialogs` feature, desktop applications also have `FileDialog`. Which one to use:

- `system::pick_files` and `system::save_file` are the ones for most applications. They are the same everywhere, the window keeps drawing while the dialog is open, and the answer comes to a callback.
- `FileDialog` is for the desktop alone. It starts in a given folder, names its filters and returns paths, and the call waits until the dialog closes, which stops the window meanwhile. `MessageBox` is like it.

Both need the `dialogs` feature on a desktop, which is a default one. Without it `FileDialog` is not there, and `pick_files` and `save_file` answer `Unsupported`.

A browser opens its file picker only after a click, a tap or a key. Called at another time, `pick_files` answers an error there.

Files dropped on a [`drop_zone`](drag-and-drop.md#files-from-other-applications) are `PickedFile`s too, so one function can take both.

`name()` of a picked file is only a name: folders, invisible characters and ones that reverse the text are taken out, since another application chose it. Treat the content as you would any file from a stranger.

A `FilePicker` takes MIME types and extensions: `.kinds(["application/pdf", ".csv"])`. A `PickedFile` has `name()`, `mime()`, `size()` when known and `read()`, which returns the bytes. `path()` is only there on a desktop.

## Files and folders

A desktop application can work on a folder of the user's, and hand its files to other applications:

```rust
# use sagui::prelude::*;
fn view() -> impl View {
    let folder = signal(None::<std::path::PathBuf>);
    col![
        button("Choose a folder").on_click(move || {
            let _ = system::pick_folder(move |chosen| folder.set(chosen));
        }),
        button("Show the report").on_click(move || {
            if let Some(folder) = folder.get() {
                let _ = system::reveal_path(folder.join("report.pdf"));
            }
        }),
    ]
}
```

`open_path` shows files, it does not start programs, since a path often comes from elsewhere. It answers an error for what does not exist, and for:

- on Windows, what the system calls dangerous, programs, scripts, shortcuts, installers, and files without an extension;
- on Linux, executable files, `.desktop` files, and the packages and programs that other installed software runs, such as `.jar`, `.exe` and `.AppImage`;
- on macOS, executable files, applications, installer packages and saved links.

To run a program, use `std::process::Command`. A relative path is taken from the current folder. On a network share, Windows looks at the file after `open_path` has returned, so a refusal is only printed. Which application opens a document, and whether that one runs what is inside it, such as the macros of a spreadsheet, is between the system and the user.

## Notifications on a desktop

```rust
# use sagui::prelude::*;
# fn view() -> impl View {
# button("Notify").on_click(|| {
let shown = system::notify(system::Notification::new(1, "Export done").body("report.pdf"));
# drop(shown);
# })
# }
```

A click on one brings the window to the front and calls `on_notification` with its id.

- **Windows** files notifications under an application id, so set `App::app_id`; without it `notify` answers an error that says so. Showing the first one writes the title given to `App::title`, and the window's icon if it has one, under `HKEY_CURRENT_USER\Software\Classes\AppUserModelId\<id>`, and the icon to `%LOCALAPPDATA%\<id>`. An uninstaller may remove both. A click is only heard by the running application: once it has closed, a notification stays in the notification center and clicking it does nothing, as starting an application for one needs a COM server that an installer registers. `cancel_notification` also takes away one of an earlier run, once the running application has shown one itself.
- **Linux** and the BSDs ask the notification server of the session, over D-Bus. Set `App::app_id` to the name of the application's `.desktop` file, so that the desktop shows its icon. A click is only heard by the run that showed the notification. Under Wayland the compositor may mark the window as wanting attention instead of bringing it forward.
- **macOS** has none: they need an application bundle and the user's permission.

A notification is handed over on another thread, so `Ok` means it is on its way; if the system then refuses it, that is printed.

## What works where

| | Android | Windows | macOS | Linux | Browser |
| --- | --- | --- | --- | --- | --- |
| open a link | yes | yes | yes | yes, with `xdg-open` | yes |
| share | share sheet | share window | no | no | where the browser has `navigator.share` |
| pick files | photo picker or document picker | native dialog | native dialog | portal dialog | file field |
| save a file | document picker | native dialog | native dialog | portal dialog | a download |
| pick a folder | no | native dialog | native dialog | portal dialog | no |
| open or reveal a path | no | yes | yes | yes | no |
| permissions | yes, see below | notifications only | no | notifications only | notifications only |
| notifications | yes | yes, with `App::app_id` | no | with a notification server | while the page is open |

"No" means the call answers `Unsupported`.

- **Sharing on Windows:** call `share` while your window is in front, as it is from a click; otherwise Windows would show nothing and the call answers an error. Files are written to a folder of the application's in the temporary folder, and removed by a later share after a day.
- **Permissions on a desktop:** nothing is asked. `request_permission(Permission::Notifications, ..)` answers how things stand: `Granted`, `Denied` where Windows has them turned off (known after the first one), or `Unsupported`.
- **Desktop:** the file dialogs need the `dialogs` feature, which is on by default. A dialog belongs to the window that has the focus, and its filter is named after the patterns, such as `*.png, *.jpg`. The system does not say whether a dialog was cancelled or could not be shown, so both look cancelled. macOS and Linux are only compiled, never tried.
- **Browser:** most of these only work from a click or a key press. `open_url` says `Ok` also when a popup blocker stopped it. A download cannot be followed, so saving always ends in `Ok`. An old browser does not report a cancelled file field; its callback then gets no files when the next picker opens. Picked files are read into memory before the callback. Chrome on Android shows notifications only from a service worker, so `notify` fails there.
- **Android:** a picked file can be read while the application lives. If Android ends the process while a picker is open, the answer is lost.

## Android manifest

The [template](https://github.com/Levyks/sagui/blob/main/templates/android/android/app/src/main/AndroidManifest.xml) has the one entry every application needs, the `dev.sagui.android.SharedFiles` provider with the authority `${applicationId}.sagui`. It is read-only, not exported, and serves only the files that `share` wrote into its own folder of the cache.

Permissions are yours to declare, and the template lists them commented out:

| `Permission` | Line in the manifest |
| --- | --- |
| `Notifications` | `android.permission.POST_NOTIFICATIONS`, asked from Android 13 |
| `Camera` | `android.permission.CAMERA` |
| `Microphone` | `android.permission.RECORD_AUDIO` |
| `Location` | `android.permission.ACCESS_COARSE_LOCATION`, and `ACCESS_FINE_LOCATION` with it for exact places |

Without its line, `permission` answers `Unsupported`, and `request_permission` answers an error that names the line. sagui only asks for these: using the camera or the location is up to your own code.

The icon of a notification is the application's. Android draws only its outline, so name a white drawable in a `meta-data` element of the activity called `dev.sagui.notificationIcon` (with `android:resource`).

An activity of your own that shows a `SaguiView` must pass `onActivityResult`, `onRequestPermissionsResult` and new intents to `dev.sagui.android.Services`, as `SaguiActivity` does.

## Size

`sagui::system` links the code of a service only into an application that calls it. The same functions in `sagui_core::system`, for a widget crate, work once the application or `sagui_winit::link_files` and its sisters have said which code is needed.

## Testing

The [headless harness](headless-testing.md) has a system of its own that records the calls and answers as the test says:

```rust
# use sagui::headless::TestHarness;
# use sagui::prelude::*;
let mut app = TestHarness::new(button("Docs").on_click(|| {
    let _ = system::open_url("https://example.com");
}));
let system = app.system();
app.button("Docs").click();
assert_eq!(system.opened(), ["https://example.com"]);
```

`system.pick(files)` sets what the next picker returns, `pick_next_folder` the next folder, `opened_paths` and `revealed_paths` what was opened and shown, `set_permission` and `answer_permission` play the user, `tap_notification` taps, and `fail_with` makes every call fail. Callbacks run with `run_tasks` or `run_until_idle`.
