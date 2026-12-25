//! Toasts and the share window, through `WinRT`.

use super::Window;
use super::paths::refused;
use sagui_core::platform::UiDispatcher;
use sagui_core::system::{Notification, PermissionState, Share, ShareFile, SystemError};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::{TypedEventHandler, Uri};
use windows::Storage::{IStorageItem, StorageFolder};
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::core::{AgileReference, HSTRING, IInspectable, Interface, Ref, factory};
use windows_collections::{IIterable, IVectorView};

/// The id of `App::app_id`, which the process was told at its start.
fn app_id() -> Result<String, SystemError> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;
    let mut id = std::ptr::null_mut();
    // SAFETY: the string it returns ends in a zero and is ours to free.
    unsafe {
        if GetCurrentProcessExplicitAppUserModelID(&mut id) < 0 || id.is_null() {
            return Err(refused(
                "set App::app_id to show notifications, Windows files them under it",
            ));
        }
        let mut length = 0;
        while *id.add(length) != 0 {
            length += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(id, length));
        CoTaskMemFree(id.cast());
        Ok(text)
    }
}

enum Command {
    Notify(Notification),
    Cancel(u32),
}

/// The thread that talks to the notification platform, once one was needed.
static WORKER: OnceLock<Sender<Command>> = OnceLock::new();
/// What the platform said the last time, so that the UI thread need not ask it.
static DISABLED: AtomicBool = AtomicBool::new(false);

struct Toasts {
    id: String,
    name: String,
    icon: Option<(Vec<u8>, u32, u32)>,
    dispatcher: UiDispatcher,
}

fn worker(
    window: &Window,
    dispatcher: &UiDispatcher,
) -> Result<&'static Sender<Command>, SystemError> {
    if let Some(sender) = WORKER.get() {
        return Ok(sender);
    }
    let id = app_id()?;
    let toasts = Toasts {
        name: if window.title.is_empty() {
            id.clone()
        } else {
            window.title.clone()
        },
        id,
        icon: crate::identity::icon(),
        dispatcher: dispatcher.clone(),
    };
    let (sender, commands) = channel();
    std::thread::Builder::new()
        .name("sagui-notify".into())
        .spawn(move || {
            // SAFETY: the platform for this thread, which lives as long as the
            // process.
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            if let Err(error) = toasts.serve(&commands) {
                eprintln!("sagui: no notifications: {error}");
            }
        })
        .map_err(refused)?;
    Ok(WORKER.get_or_init(|| sender))
}

impl Toasts {
    /// Tells Windows the name and the icon that go with the id.
    fn register(&self) -> Result<(), String> {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let key = wide(&format!(r"Software\Classes\AppUserModelId\{}", self.id));
        let set = |name: &str, value: &str| {
            let (name, value) = (wide(name), wide(value));
            // SAFETY: strings that end in a zero, with the length in bytes.
            let failed = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            };
            if failed == 0 {
                Ok(())
            } else {
                Err(format!("the registry refused ({failed})"))
            }
        };
        set("DisplayName", &self.name)?;
        if let Some((rgba, width, height)) = &self.icon
            && let Some(ico) = ico(rgba, *width, *height)
            && let Some(local) = std::env::var_os("LOCALAPPDATA")
        {
            let folder = PathBuf::from(local).join(&self.id);
            let file = folder.join("notification.ico");
            let written =
                std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, ico));
            if written.is_ok() {
                set("IconUri", &file.to_string_lossy())?;
            }
        }
        Ok(())
    }

    fn serve(&self, commands: &Receiver<Command>) -> Result<(), Box<dyn std::error::Error>> {
        self.register()?;
        let app = HSTRING::from(&self.id);
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app)?;
        let history = ToastNotificationManager::History()?;
        let mut shown = HashMap::new();
        let group = HSTRING::from("sagui");
        for command in commands {
            // Unknown to the platform until the first toast of a new id.
            let setting = notifier.Setting();
            DISABLED.store(
                setting.is_ok_and(|setting| setting != NotificationSetting::Enabled),
                Ordering::Relaxed,
            );
            let done = match command {
                Command::Notify(notification) => {
                    self.show(&notifier, &group, &notification).map(|toast| {
                        shown.insert(notification.id, toast);
                    })
                }
                Command::Cancel(id) => {
                    if let Some(toast) = shown.remove(&id) {
                        let _ = notifier.Hide(&toast);
                    }
                    // Also one of an earlier run, in the notification center.
                    let tag = HSTRING::from(id.to_string());
                    history.RemoveGroupedTagWithId(&tag, &group, &app)
                }
            };
            if let Err(error) = done {
                eprintln!("sagui: a notification: {}", error.message());
            }
        }
        Ok(())
    }

    fn show(
        &self,
        notifier: &ToastNotifier,
        group: &HSTRING,
        notification: &Notification,
    ) -> windows::core::Result<ToastNotification> {
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(xml(&notification.title, &notification.body)))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        // The same tag and group replace what is there.
        toast.SetTag(&HSTRING::from(notification.id.to_string()))?;
        toast.SetGroup(group)?;
        let (id, dispatcher) = (notification.id, self.dispatcher.clone());
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            move |_, _| {
                dispatcher.post(move || super::tapped(id));
                Ok(())
            },
        ))?;
        notifier.Show(&toast)?;
        Ok(toast)
    }
}

fn xml(title: &str, body: &str) -> String {
    let escaped = |text: &str| {
        text.chars()
            // What XML cannot hold, not even escaped.
            .filter(|&c| matches!(c, '\t' | '\n' | '\r') || !c.is_control())
            .filter(|&c| !matches!(c, '\u{fffe}' | '\u{ffff}'))
            .collect::<String>()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut xml = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text>",
        escaped(title)
    );
    if !body.is_empty() {
        xml.push_str(&format!("<text>{}</text>", escaped(body)));
    }
    xml.push_str("</binding></visual></toast>");
    xml
}

/// The pixels as an icon file, which holds them bottom up, as blue, green, red.
fn ico(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let (w, h) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    if !(1..=256).contains(&w) || !(1..=256).contains(&h) || rgba.len() != w * h * 4 {
        return None;
    }
    // A mask of one bit a pixel follows, in rows of whole words. The alpha says
    // it all, so it is zero.
    let mask = w.div_ceil(32) * 4 * h;
    let image = 40 + rgba.len() + mask;
    let mut out = vec![0, 0, 1, 0, 1, 0];
    // 256 is written as zero.
    out.extend([width as u8, height as u8, 0, 0, 1, 0, 32, 0]);
    out.extend((image as u32).to_le_bytes());
    out.extend(22_u32.to_le_bytes());
    out.extend(40_u32.to_le_bytes());
    out.extend(width.to_le_bytes());
    // Twice the height: the picture and the mask.
    out.extend((height * 2).to_le_bytes());
    out.extend([1, 0, 32, 0]);
    out.resize(22 + 40, 0);
    for row in rgba.chunks_exact(w * 4).rev() {
        for &[r, g, b, a] in row.as_chunks().0 {
            out.extend([b, g, r, a]);
        }
    }
    out.resize(out.len() + mask, 0);
    Some(out)
}

pub(super) fn state() -> PermissionState {
    if app_id().is_err() {
        PermissionState::Unsupported
    } else if DISABLED.load(Ordering::Relaxed) {
        PermissionState::Denied
    } else {
        PermissionState::Granted
    }
}

pub(super) fn notify(
    window: &Window,
    dispatcher: &UiDispatcher,
    notification: Notification,
) -> Result<(), SystemError> {
    let sender = worker(window, dispatcher)?;
    if DISABLED.load(Ordering::Relaxed) {
        // Asked again with the next one, in case the user turned them on.
        let _ = sender.send(Command::Cancel(notification.id));
        return Err(SystemError::Denied);
    }
    sender
        .send(Command::Notify(notification))
        .map_err(|_| refused("the notification platform could not be reached"))
}

pub(super) fn cancel(id: u32) -> Result<(), SystemError> {
    app_id()?;
    // One of an earlier run is only reached through the worker, which the first
    // notification of this run starts.
    if let Some(sender) = WORKER.get() {
        let _ = sender.send(Command::Cancel(id));
    }
    Ok(())
}

/// What goes into the share window. The list of files is agile, so it may be made
/// on one thread and handed out on another.
struct Content {
    title: HSTRING,
    text: Option<HSTRING>,
    link: Option<Uri>,
    files: Option<AgileReference<IVectorView<IStorageItem>>>,
}

thread_local! {
    /// The handler of the last share, taken away before the next is added.
    static SHARED: RefCell<Option<(DataTransferManager, i64)>> = const { RefCell::new(None) };
}

fn show(hwnd: isize, content: Content) -> windows::core::Result<()> {
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let window = HWND(hwnd as *mut _);
    // SAFETY: a window of this thread.
    let manager: DataTransferManager = unsafe { interop.GetForWindow(window)? };
    if let Some((old, token)) = SHARED.take() {
        let _ = old.RemoveDataRequested(token);
    }
    let token = manager.DataRequested(&TypedEventHandler::new(
        move |_, args: Ref<DataRequestedEventArgs>| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let data = args.Request()?.Data()?;
            data.Properties()?.SetTitle(&content.title)?;
            if let Some(text) = &content.text {
                data.SetText(text)?;
            }
            if let Some(link) = &content.link {
                data.SetWebLink(link)?;
            }
            if let Some(files) = &content.files {
                let files: IIterable<IStorageItem> = files.resolve()?.cast()?;
                data.SetStorageItemsReadOnly(&files)?;
            }
            Ok(())
        },
    ))?;
    SHARED.set(Some((manager, token)));
    // SAFETY: as above.
    unsafe { interop.ShowShareUIForWindow(window) }
}

/// A day is long enough for the other application to have read them.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// The folder of the files this application shares.
fn shared_folder() -> PathBuf {
    let name = app_id().ok().or_else(|| {
        let exe = std::env::current_exe().ok()?;
        Some(exe.file_stem()?.to_string_lossy().into_owned())
    });
    std::env::temp_dir().join(format!("{}-share", name.unwrap_or_else(|| "sagui".into())))
}

/// Removes what an earlier share left a day ago or more. Only the folders that
/// `write` made, which are numbers.
fn sweep(folder: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let number = entry.file_name().to_string_lossy().parse::<u128>().is_ok();
        let old = entry
            .metadata()
            .and_then(|data| data.modified())
            .ok()
            .and_then(|made| now.duration_since(made).ok())
            .is_some_and(|age| age > KEPT);
        if number && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The files of one share, in a folder of their own.
fn write(folder: &Path, files: &[ShareFile]) -> std::io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let own = folder.join(format!("{now}{:04}", NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&own)?;
    for (index, file) in files.iter().enumerate() {
        let mut path = own.join(&file.name);
        if path.exists() {
            path = own.join(format!("{index} {}", file.name));
        }
        std::fs::write(&path, &file.bytes)?;
    }
    Ok(own)
}

/// The files as the share window takes them.
fn stored(files: &[ShareFile]) -> Result<AgileReference<IVectorView<IStorageItem>>, String> {
    let folder = shared_folder();
    sweep(&folder, SystemTime::now());
    let own = write(&folder, files).map_err(|error| error.to_string())?;
    let own = HSTRING::from(own.as_os_str());
    StorageFolder::GetFolderFromPathAsync(&own)
        .and_then(|asked| asked.join())
        .and_then(|folder| folder.GetItemsAsyncOverloadDefaultStartAndCount())
        .and_then(|asked| asked.join())
        .and_then(|items| AgileReference::new(&items))
        .map_err(|error| error.message())
}

pub(super) fn share(
    window: &Window,
    dispatcher: &UiDispatcher,
    share: Share,
) -> Result<(), SystemError> {
    let hwnd = window.hwnd.ok_or(SystemError::Unsupported)?;
    let link = match &share.url {
        Some(url) => Some(
            Uri::CreateUri(&HSTRING::from(url))
                .map_err(|_| refused(format_args!("not an address: {url}")))?,
        ),
        None => None,
    };
    // The window wants a title.
    let title = share.title.filter(|title| !title.is_empty());
    let title = title.unwrap_or_else(|| {
        if window.title.is_empty() {
            " ".into()
        } else {
            window.title.clone()
        }
    });
    let mut content = Content {
        title: HSTRING::from(title),
        text: share.text.map(HSTRING::from),
        link,
        files: None,
    };
    if share.files.is_empty() {
        return show(hwnd, content).map_err(|error| refused(error.message()));
    }
    // Written and looked up away from the UI thread.
    let (dispatcher, files) = (dispatcher.clone(), share.files);
    std::thread::Builder::new()
        .name("sagui-share".into())
        .spawn(move || match stored(&files) {
            Ok(files) => {
                content.files = Some(files);
                dispatcher.post(move || {
                    if let Err(error) = show(hwnd, content) {
                        eprintln!("sagui: sharing: {}", error.message());
                    }
                });
            }
            Err(why) => eprintln!("sagui: sharing: {why}"),
        })
        .map(drop)
        .map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toast_holds_the_text_as_text() {
        let xml = xml("a</text><x y=\"&\">", "one\ntwo\u{0}\u{1}");
        assert!(xml.contains("<text>a&lt;/text&gt;&lt;x y=\"&amp;\"&gt;</text>"));
        assert!(xml.contains("<text>one\ntwo</text>"));
        let document = XmlDocument::new().unwrap();
        document.LoadXml(&HSTRING::from(xml)).unwrap();
    }

    #[test]
    fn an_icon_file_holds_the_pixels_upside_down() {
        let ico = ico(&[1, 2, 3, 4, 5, 6, 7, 8], 1, 2).unwrap();
        assert_eq!(ico.len(), 22 + 40 + 8 + 8);
        assert_eq!(&ico[62..70], [7, 6, 5, 8, 3, 2, 1, 4]);
        assert_eq!(super::ico(&[0; 3], 1, 1), None);
    }

    #[test]
    fn only_old_folders_of_shares_are_removed() {
        let folder = std::env::temp_dir().join(format!("sagui-sweep-{}", std::process::id()));
        let same = ShareFile::new("a.txt", "text/plain", *b"a");
        let own = write(&folder, &[same.clone(), same]).unwrap();
        assert_eq!(
            std::fs::read_dir(&own).unwrap().count(),
            2,
            "none overwritten"
        );
        let path = own.join("a.txt");
        std::fs::create_dir_all(folder.join("mine")).unwrap();
        sweep(&folder, SystemTime::now());
        assert!(path.exists(), "new ones stay");
        sweep(&folder, SystemTime::now() + KEPT + Duration::from_secs(60));
        assert!(!path.exists());
        assert!(folder.join("mine").exists(), "only its own");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
