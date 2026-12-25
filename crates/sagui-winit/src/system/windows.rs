//! Toasts and the share window, through `WinRT`.
//!
//! An application that calls them pays for this code, so it is plain on purpose:
//! the system's thread pool in place of threads and channels, a list in place of a
//! map, and messages that name no value.

use super::paths::refused;
use sagui_core::platform::UiDispatcher;
use sagui_core::system::{Notification, PermissionState, Share, ShareFile, SystemError};
use std::cell::RefCell;
use std::ffi::{OsStr, OsString, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::{AsyncStatus, TypedEventHandler, Uri};
use windows::Storage::{IStorageItem, StorageFolder};
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::core::{AgileReference, HSTRING, IInspectable, Interface, Ref, factory};
use windows_collections::{IIterable, IVectorView};
use windows_sys::Win32::Foundation::HWND as Handle;

type Job = Box<dyn FnOnce() + Send>;

/// Runs `job` on a thread of the system's pool, in the apartment that `WinRT`
/// wants.
fn background(job: Job) -> bool {
    use windows_sys::Win32::System::Com::{CO_MTA_USAGE_COOKIE, CoIncrementMTAUsage};
    use windows_sys::Win32::System::Threading::{
        PTP_CALLBACK_INSTANCE, TrySubmitThreadpoolCallback,
    };
    unsafe extern "system" fn run(_: PTP_CALLBACK_INSTANCE, job: *mut c_void) {
        // SAFETY: the box made below, taken once.
        let job = unsafe { Box::from_raw(job.cast::<Job>()) };
        job();
    }
    static APARTMENT: AtomicBool = AtomicBool::new(false);
    if !APARTMENT.swap(true, Ordering::Relaxed) {
        let mut cookie: CO_MTA_USAGE_COOKIE = std::ptr::null_mut();
        // SAFETY: keeps the apartment for the life of the process, so that what
        // was made in it outlives the threads of the pool.
        unsafe { CoIncrementMTAUsage(&mut cookie) };
    }
    let job = Box::into_raw(Box::new(job));
    // SAFETY: `run` takes the box back; if it is never called, it is taken here.
    unsafe {
        let queued = TrySubmitThreadpoolCallback(Some(run), job.cast(), std::ptr::null()) != 0;
        if !queued {
            drop(Box::from_raw(job));
        }
        queued
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.encode_wide().chain([0]).collect()
}

/// The id of `App::app_id`, which the process was told at its start.
fn app_id() -> Option<OsString> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;
    let mut id = std::ptr::null_mut();
    // SAFETY: the string it returns ends in a zero and is ours to free.
    unsafe {
        if GetCurrentProcessExplicitAppUserModelID(&mut id) < 0 || id.is_null() {
            return None;
        }
        let mut length = 0;
        while *id.add(length) != 0 {
            length += 1;
        }
        let text = OsString::from_wide(std::slice::from_raw_parts(id, length));
        CoTaskMemFree(id.cast());
        Some(text)
    }
}

fn thread_of(window: Handle) -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    // SAFETY: any handle, a dead one too, may be asked about.
    unsafe { GetWindowThreadProcessId(window, std::ptr::null_mut()) }
}

/// The window in front, if it is one of this thread.
fn in_front() -> Option<Handle> {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: no arguments.
    let (window, here) = unsafe { (GetForegroundWindow(), GetCurrentThreadId()) };
    (!window.is_null() && thread_of(window) == here).then_some(window)
}

/// The window of the application, wherever it stands: the active one of this
/// thread, else one that shows and has a title.
fn main_window() -> Option<Handle> {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GetWindowTextLengthW, IsWindowVisible,
    };
    use windows_sys::core::BOOL;
    unsafe extern "system" fn look(window: Handle, found: isize) -> BOOL {
        // SAFETY: a window being listed, and the place `main_window` gave.
        unsafe {
            if IsWindowVisible(window) != 0 && GetWindowTextLengthW(window) > 0 {
                *(found as *mut Handle) = window;
                return 0;
            }
        }
        1
    }
    // SAFETY: the callback only writes to `window`, which lives through the call.
    let window = unsafe {
        let mut window = GetActiveWindow();
        if window.is_null() {
            let found = std::ptr::from_mut(&mut window) as isize;
            EnumThreadWindows(GetCurrentThreadId(), Some(look), found);
        }
        window
    };
    (!window.is_null()).then_some(window)
}

fn title(window: Option<Handle>) -> OsString {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    let mut text = [0; 256];
    // SAFETY: a buffer of the length given.
    let length = window.map_or(0, |window| unsafe {
        GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32)
    });
    OsString::from_wide(&text[..length.max(0) as usize])
}

pub(super) fn bring_forward() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    if let Some(window) = main_window() {
        // SAFETY: a window of this thread.
        unsafe {
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
    }
}

/// The window's icon as an icon file, whose pixels are bottom up, as blue, green,
/// red and alpha, which is how the bitmap gives them.
fn icon_file(window: Handle) -> Option<Vec<u8>> {
    use windows_sys::Win32::Graphics::Gdi::{
        BITMAP, BITMAPINFO, BITMAPINFOHEADER, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetIconInfo, ICON_BIG, ICON_SMALL, ICONINFO, SendMessageW, WM_GETICON,
    };
    // SAFETY: a window of this thread; the structs are plain data, and the two
    // bitmaps `GetIconInfo` makes are deleted.
    unsafe {
        let mut icon = SendMessageW(window, WM_GETICON, ICON_BIG as usize, 0);
        if icon == 0 {
            icon = SendMessageW(window, WM_GETICON, ICON_SMALL as usize, 0);
        }
        let mut info: ICONINFO = std::mem::zeroed();
        if icon == 0 || GetIconInfo(icon as _, &mut info) == 0 {
            return None;
        }
        let mut bitmap: BITMAP = std::mem::zeroed();
        let size = size_of::<BITMAP>() as i32;
        GetObjectW(info.hbmColor, size, std::ptr::from_mut(&mut bitmap).cast());
        let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
        let file = (1..=256).contains(&width) && (1..=256).contains(&height);
        let file = file.then(|| {
            let mut out = icon_header(width as u32, height as u32);
            let start = out.len();
            out.resize(start + (width * height * 4) as usize, 0);
            let mut format: BITMAPINFO = std::mem::zeroed();
            format.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            format.bmiHeader.biWidth = width;
            format.bmiHeader.biHeight = height;
            format.bmiHeader.biPlanes = 1;
            format.bmiHeader.biBitCount = 32;
            let screen = GetDC(std::ptr::null_mut());
            let pixels = out[start..].as_mut_ptr().cast();
            GetDIBits(
                screen,
                info.hbmColor,
                0,
                height as u32,
                pixels,
                &mut format,
                0,
            );
            ReleaseDC(std::ptr::null_mut(), screen);
            // The mask: the alpha says it all, so it is zero.
            out.resize(
                out.len() + (width as usize).div_ceil(32) * 4 * height as usize,
                0,
            );
            out
        });
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        file
    }
}

/// What goes before the pixels: one image of 32 bits.
fn icon_header(width: u32, height: u32) -> Vec<u8> {
    let image = 40 + width * height * 4 + width.div_ceil(32) * 4 * height;
    let mut out = vec![0, 0, 1, 0, 1, 0];
    // 256 is written as zero.
    out.extend([width as u8, height as u8, 0, 0, 1, 0, 32, 0]);
    out.extend(image.to_le_bytes());
    out.extend(22_u32.to_le_bytes());
    out.extend(40_u32.to_le_bytes());
    out.extend(width.to_le_bytes());
    // Twice the height: the picture and the mask.
    out.extend((height * 2).to_le_bytes());
    out.extend([1, 0, 32, 0]);
    out.resize(22 + 40, 0);
    out
}

/// What Windows is told of the application before its first notification.
struct Application {
    name: OsString,
    icon: Option<Vec<u8>>,
}

enum Command {
    Notify(Notification),
    Cancel(u32),
}

struct Toasts {
    id: OsString,
    dispatcher: UiDispatcher,
    register: Option<Application>,
}

struct Queue {
    /// Once a notification was asked for.
    toasts: Option<Toasts>,
    waiting: Vec<Command>,
    /// A thread of the pool is working through them, in their order.
    busy: bool,
    shown: Vec<(u32, ToastNotification)>,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    toasts: None,
    waiting: Vec::new(),
    busy: false,
    shown: Vec::new(),
});
/// What the platform said the last time, so that the UI thread need not ask it.
static DISABLED: AtomicBool = AtomicBool::new(false);

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn push(mut queue: MutexGuard<'static, Queue>, command: Command) {
    queue.waiting.push(command);
    if !queue.busy {
        queue.busy = background(Box::new(drain));
    }
}

fn drain() {
    loop {
        let mut held = queue();
        if held.waiting.is_empty() {
            held.busy = false;
            return;
        }
        let command = held.waiting.remove(0);
        let Some(toasts) = &mut held.toasts else {
            continue;
        };
        let id = HSTRING::from(toasts.id.as_os_str());
        let dispatcher = toasts.dispatcher.clone();
        let register = toasts.register.take();
        let name = register.as_ref().map(|_| toasts.id.clone());
        drop(held);
        if let (Some(application), Some(id)) = (register, name)
            && !register_application(&id, &application)
        {
            eprintln!("sagui: the registry refused the application of the notifications");
        }
        if handle(&id, dispatcher, command).is_err() {
            eprintln!("sagui: Windows did not take a notification");
        }
    }
}

/// Tells Windows the name and the icon that go with the id.
fn register_application(id: &OsStr, application: &Application) -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    let mut key = OsString::from(r"Software\Classes\AppUserModelId\");
    key.push(id);
    let key = wide(&key);
    let set = |name: &str, value: &OsStr| {
        let (name, value) = (wide(name.as_ref()), wide(value));
        // SAFETY: strings that end in a zero, with the length in bytes.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            ) == 0
        }
    };
    let name = if application.name.is_empty() {
        id
    } else {
        &application.name
    };
    if let Some(icon) = &application.icon
        && let Some(mut file) = std::env::var_os("LOCALAPPDATA")
    {
        file.push("\\");
        file.push(id);
        let _ = std::fs::create_dir(&file);
        file.push("\\notification.ico");
        if std::fs::write(&file, icon).is_ok() {
            set("IconUri", &file);
        }
    }
    set("DisplayName", name)
}

fn handle(app: &HSTRING, dispatcher: UiDispatcher, command: Command) -> windows::core::Result<()> {
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(app)?;
    // Unknown to the platform until the first toast of a new id.
    let setting = notifier.Setting();
    DISABLED.store(
        setting.is_ok_and(|setting| setting != NotificationSetting::Enabled),
        Ordering::Relaxed,
    );
    let group = HSTRING::from("sagui");
    let id = match &command {
        Command::Notify(notification) => notification.id,
        Command::Cancel(id) => *id,
    };
    let old = {
        let mut held = queue();
        let at = held.shown.iter().position(|(shown, _)| *shown == id);
        at.map(|at| held.shown.swap_remove(at).1)
    };
    let tag = HSTRING::from(id.to_string());
    match command {
        Command::Notify(notification) => {
            let document = XmlDocument::new()?;
            let text = xml(&notification.title, &notification.body);
            document.LoadXml(&HSTRING::from(text))?;
            let toast = ToastNotification::CreateToastNotification(&document)?;
            // The same tag and group replace what is there.
            toast.SetTag(&tag)?;
            toast.SetGroup(&group)?;
            toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
                move |_, _| {
                    dispatcher.post(move || super::tapped(id));
                    Ok(())
                },
            ))?;
            notifier.Show(&toast)?;
            queue().shown.push((id, toast));
            Ok(())
        }
        Command::Cancel(_) => {
            if let Some(toast) = old {
                let _ = notifier.Hide(&toast);
            }
            // Also one of an earlier run, in the notification center.
            ToastNotificationManager::History()?.RemoveGroupedTagWithId(&tag, &group, app)
        }
    }
}

fn xml(title: &str, body: &str) -> String {
    let mut xml = String::from("<toast><visual><binding template=\"ToastGeneric\">");
    for text in [title, body] {
        if text.is_empty() {
            continue;
        }
        xml.push_str("<text>");
        for c in text.chars() {
            match c {
                '&' => xml.push_str("&amp;"),
                '<' => xml.push_str("&lt;"),
                '>' => xml.push_str("&gt;"),
                '\t' | '\n' | '\r' => xml.push(c),
                // What XML cannot hold, not even escaped.
                '\u{fffe}' | '\u{ffff}' => {}
                c if c.is_control() => {}
                c => xml.push(c),
            }
        }
        xml.push_str("</text>");
    }
    xml.push_str("</binding></visual></toast>");
    xml
}

pub(super) fn state() -> PermissionState {
    if app_id().is_none() {
        PermissionState::Unsupported
    } else if DISABLED.load(Ordering::Relaxed) {
        PermissionState::Denied
    } else {
        PermissionState::Granted
    }
}

/// How the application is filed: by its own title, whichever window is in front
/// when the first notification is shown, a menu from the tray perhaps.
fn application() -> Application {
    Application {
        name: crate::identity::title().into(),
        icon: main_window().and_then(icon_file),
    }
}

pub(super) fn notify(
    dispatcher: &UiDispatcher,
    notification: Notification,
) -> Result<(), SystemError> {
    let mut queue = queue();
    if queue.toasts.is_none() {
        let id = app_id().ok_or_else(|| {
            refused("set App::app_id to show notifications, Windows files them under it")
        })?;
        queue.toasts = Some(Toasts {
            id,
            dispatcher: dispatcher.clone(),
            register: Some(application()),
        });
    }
    if DISABLED.load(Ordering::Relaxed) {
        // Asked again with the next one, in case the user turned them on.
        push(queue, Command::Cancel(notification.id));
        return Err(SystemError::Denied);
    }
    push(queue, Command::Notify(notification));
    Ok(())
}

pub(super) fn cancel(id: u32) -> Result<(), SystemError> {
    if app_id().is_none() {
        return Err(refused("set App::app_id to use notifications"));
    }
    let queue = queue();
    // One of an earlier run is only reached once this run has shown one.
    if queue.toasts.is_some() {
        push(queue, Command::Cancel(id));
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

fn show(window: isize, content: Content) -> windows::core::Result<()> {
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let window = HWND(window as *mut _);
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
    let mut folder = std::env::temp_dir().into_os_string();
    // `temp_dir` ends in a separator.
    folder.push(app_id().unwrap_or_else(|| "sagui".into()));
    folder.push("-share");
    folder.into()
}

/// `folder` and one name below it.
fn below(folder: &Path, name: &str) -> PathBuf {
    let mut path = folder.as_os_str().to_owned();
    path.push("\\");
    path.push(name);
    path.into()
}

/// Removes what an earlier share left a day ago or more. Only the folders that
/// `write` made, which are numbers and hold files alone.
fn sweep(folder: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let number = name.bytes().all(|byte| byte.is_ascii_digit());
        let old = entry
            .metadata()
            .and_then(|data| data.modified())
            .ok()
            .and_then(|made| now.duration_since(made).ok())
            .is_some_and(|age| age > KEPT);
        if number && old {
            let own = below(folder, name);
            remove(&own);
            let _ = std::fs::remove_dir(own);
        }
    }
}

/// The files in `folder`.
fn remove(folder: &Path) {
    let Ok(files) = std::fs::read_dir(folder) else {
        return;
    };
    for file in files {
        let Ok(file) = file else { continue };
        if let Some(name) = file.file_name().to_str() {
            let _ = std::fs::remove_file(below(folder, name));
        }
    }
}

/// The files of one share, in a folder of their own.
fn write(folder: &Path, files: &[ShareFile]) -> std::io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let number = now * 10_000 + NEXT.fetch_add(1, Ordering::Relaxed) % 10_000;
    let own = below(folder, &number.to_string());
    let _ = std::fs::create_dir(folder);
    std::fs::create_dir(&own)?;
    for (index, file) in files.iter().enumerate() {
        let mut path = below(&own, &file.name);
        if path.exists() {
            let mut name = index.to_string();
            name.push(' ');
            name.push_str(&file.name);
            path = below(&own, &name);
        }
        std::fs::write(&path, &file.bytes)?;
    }
    Ok(own)
}

/// The files as the share window takes them. It waits by looking, which is less
/// code than a handler for each kind of answer.
fn stored(files: &[ShareFile]) -> Option<AgileReference<IVectorView<IStorageItem>>> {
    let folder = shared_folder();
    sweep(&folder, SystemTime::now());
    let own = write(&folder, files).ok()?;
    let own = HSTRING::from(own.as_os_str());
    let nap = || std::thread::sleep(Duration::from_millis(2));
    let asked = StorageFolder::GetFolderFromPathAsync(&own).ok()?;
    while asked.Status().ok()? == AsyncStatus::Started {
        nap();
    }
    let folder = asked.GetResults().ok()?;
    let asked = folder.GetItemsAsyncOverloadDefaultStartAndCount().ok()?;
    while asked.Status().ok()? == AsyncStatus::Started {
        nap();
    }
    AgileReference::new(&asked.GetResults().ok()?).ok()
}

pub(super) fn share(dispatcher: &UiDispatcher, share: Share) -> Result<(), SystemError> {
    let not_in_front = || refused("the window is not in front, so Windows would show nothing");
    let window = in_front().ok_or_else(not_in_front)?;
    let link = match &share.url {
        Some(url) => Some(
            Uri::CreateUri(&HSTRING::from(url))
                .map_err(|_| refused("the address to share is not one"))?,
        ),
        None => None,
    };
    // The window wants a title.
    let title = match share.title.filter(|title| !title.is_empty()) {
        Some(title) => HSTRING::from(title),
        None => {
            let title = title(Some(window));
            if title.is_empty() {
                HSTRING::from(" ")
            } else {
                HSTRING::from(title.as_os_str())
            }
        }
    };
    let mut content = Content {
        title,
        text: share.text.map(HSTRING::from),
        link,
        files: None,
    };
    let window = window as isize;
    let failed = || refused("the share window could not be opened");
    if share.files.is_empty() {
        return show(window, content).map_err(|_| failed());
    }
    // Written and looked up away from the UI thread.
    let (dispatcher, files) = (dispatcher.clone(), share.files);
    let queued = background(Box::new(move || match stored(&files) {
        Some(files) => {
            content.files = Some(files);
            dispatcher.post(move || {
                // The user may have gone elsewhere meanwhile.
                if in_front() != Some(window as Handle) || show(window, content).is_err() {
                    eprintln!("sagui: the share window could not be opened");
                }
            });
        }
        None => eprintln!("sagui: the files to share could not be written"),
    }));
    if queued { Ok(()) } else { Err(failed()) }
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

    /// Without showing a notification, which would write to the registry.
    #[test]
    fn notifications_are_filed_under_the_title_of_the_application() {
        crate::identity::keep_title("The Application");
        assert_eq!(application().name, "The Application");
    }

    #[test]
    fn an_icon_file_says_its_size() {
        let header = icon_header(32, 256);
        assert_eq!(header.len(), 62);
        assert_eq!(header[6..8], [32, 0]);
        assert_eq!(
            header[14..18],
            (40 + 32 * 256 * 4 + 4 * 256_u32).to_le_bytes()
        );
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
