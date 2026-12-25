//! The system services on the desktop: links and files open in the user's
//! applications, files and folders are chosen in the native dialogs, and Windows
//! and Linux show notifications. What there is not, the calls say.

use sagui_core::platform::UiDispatcher;
use sagui_core::system::{self, SystemError, SystemHost};
#[cfg(any(windows, x11))]
use sagui_core::system::{Notification, Permission, PermissionState};
use std::cell::{Cell, RefCell};
use std::path::Path;
#[cfg(feature = "dialogs")]
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Weak};
use winit::window::Window as WinitWindow;

#[cfg(x11)]
mod linux;
mod open;
mod paths;
#[cfg(windows)]
mod windows;
#[cfg(x11)]
use linux as notices;
#[cfg(windows)]
use windows as notices;

#[cfg(feature = "dialogs")]
type Pick = fn(
    system::FilePicker,
    system::Reply<Vec<system::PickedFile>>,
    UiDispatcher,
) -> Result<(), SystemError>;
#[cfg(feature = "dialogs")]
type Save = fn(
    String,
    Vec<u8>,
    system::Reply<Result<(), SystemError>>,
    UiDispatcher,
) -> Result<(), SystemError>;

/// The dialogs, reached only through this, so that an application that picks and
/// saves nothing does not carry them.
#[cfg(feature = "dialogs")]
struct Files {
    pick: Pick,
    save: Save,
}

#[cfg(feature = "dialogs")]
type Folder = fn(system::Reply<Option<PathBuf>>, UiDispatcher) -> Result<(), SystemError>;
type ByPath = fn(&Path) -> Result<(), SystemError>;
#[cfg(windows)]
type Sharer = fn(&Window, &UiDispatcher, system::Share) -> Result<(), SystemError>;

#[cfg(any(windows, x11))]
struct Notices {
    state: fn() -> PermissionState,
    notify: fn(&Window, &UiDispatcher, Notification) -> Result<(), SystemError>,
    cancel: fn(u32) -> Result<(), SystemError>,
}

/// What a service needs of the focused window.
#[cfg(any(windows, x11))]
struct Window {
    #[cfg(windows)]
    title: String,
    #[cfg(windows)]
    hwnd: Option<isize>,
}

thread_local! {
    #[cfg(feature = "dialogs")]
    static FILES: Cell<Option<&'static Files>> = const { Cell::new(None) };
    #[cfg(feature = "dialogs")]
    static FOLDER: Cell<Option<Folder>> = const { Cell::new(None) };
    static OPEN: Cell<Option<ByPath>> = const { Cell::new(None) };
    static REVEAL: Cell<Option<ByPath>> = const { Cell::new(None) };
    #[cfg(windows)]
    static SHARE: Cell<Option<Sharer>> = const { Cell::new(None) };
    #[cfg(any(windows, x11))]
    static NOTICES: Cell<Option<&'static Notices>> = const { Cell::new(None) };
    /// The window that dialogs belong to and that a tap brings forward. Weak, so
    /// that it can still close.
    static PARENT: RefCell<Weak<WinitWindow>> = const { RefCell::new(Weak::new()) };
}

pub(crate) fn set_parent(window: &Arc<WinitWindow>) {
    PARENT.set(Arc::downgrade(window));
}

fn parent_window() -> Option<Arc<WinitWindow>> {
    PARENT.with_borrow(Weak::upgrade)
}

#[cfg(all(test, windows, has_sw, feature = "dialogs"))]
pub(crate) fn parent() -> Option<Arc<WinitWindow>> {
    parent_window()
}

#[cfg(any(windows, x11))]
fn window() -> Window {
    #[cfg(windows)]
    let window = parent_window();
    Window {
        #[cfg(windows)]
        title: window
            .as_ref()
            .map(|window| window.title())
            .unwrap_or_default(),
        #[cfg(windows)]
        hwnd: window.and_then(|window| {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            match window.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
                _ => None,
            }
        }),
    }
}

/// The user clicked a notification: the application comes forward and is told.
#[cfg(any(windows, x11))]
fn tapped(id: u32) {
    if let Some(window) = parent_window() {
        window.set_visible(true);
        window.set_minimized(false);
        window.focus_window();
    }
    system::notification_tapped(id);
}

pub(crate) fn link_open_path() {
    OPEN.set(Some(open::open));
}

pub(crate) fn link_reveal_path() {
    REVEAL.set(Some(open::reveal));
}

pub(crate) fn link_share() {
    #[cfg(windows)]
    SHARE.set(Some(windows::share));
}

pub(crate) fn link_notifications() {
    #[cfg(any(windows, x11))]
    NOTICES.set(Some(&Notices {
        state: notices::state,
        notify: notices::notify,
        cancel: notices::cancel,
    }));
}

pub(crate) fn link_folder() {
    #[cfg(feature = "dialogs")]
    FOLDER.set(Some(dialogs::pick_folder));
}

#[cfg(any(windows, x11))]
fn notices_linked() -> Result<&'static Notices, SystemError> {
    NOTICES.get().ok_or(SystemError::Unsupported)
}

#[cfg(feature = "dialogs")]
fn files() -> Result<&'static Files, SystemError> {
    FILES.get().ok_or(SystemError::Unsupported)
}

pub(crate) fn link_files() {
    #[cfg(feature = "dialogs")]
    FILES.set(Some(&Files {
        pick: dialogs::pick,
        save: dialogs::save,
    }));
}

pub(crate) fn install(dispatcher: UiDispatcher) {
    system::install(Rc::new(Desktop { dispatcher }));
}

struct Desktop {
    dispatcher: UiDispatcher,
}

impl SystemHost for Desktop {
    fn post(&self, task: Box<dyn FnOnce() + Send>) {
        self.dispatcher.post(task);
    }

    fn open_url(&self, url: &str) -> Result<(), SystemError> {
        start(url.as_ref())
    }

    fn open_path(&self, path: &Path) -> Result<(), SystemError> {
        (OPEN.get().ok_or(SystemError::Unsupported)?)(path)
    }

    fn reveal_path(&self, path: &Path) -> Result<(), SystemError> {
        (REVEAL.get().ok_or(SystemError::Unsupported)?)(path)
    }

    #[cfg(feature = "dialogs")]
    fn pick_folder(&self, done: system::Reply<Option<PathBuf>>) -> Result<(), SystemError> {
        (FOLDER.get().ok_or(SystemError::Unsupported)?)(done, self.dispatcher.clone())
    }

    #[cfg(windows)]
    fn share(&self, share: system::Share) -> Result<(), SystemError> {
        let linked = SHARE.get().ok_or(SystemError::Unsupported)?;
        linked(&window(), &self.dispatcher, share)
    }

    #[cfg(any(windows, x11))]
    fn permission(&self, permission: Permission) -> PermissionState {
        match (permission, NOTICES.get()) {
            (Permission::Notifications, Some(notices)) => (notices.state)(),
            _ => PermissionState::Unsupported,
        }
    }

    #[cfg(any(windows, x11))]
    fn request_permission(
        &self,
        permission: Permission,
        done: system::Reply<PermissionState>,
    ) -> Result<(), SystemError> {
        // The desktop asks nothing: the answer is how things stand.
        let state = self.permission(permission);
        if state == PermissionState::Unsupported {
            return Err(SystemError::Unsupported);
        }
        self.dispatcher.post(move || done.send(state));
        Ok(())
    }

    #[cfg(any(windows, x11))]
    fn notify(&self, notification: Notification) -> Result<(), SystemError> {
        (notices_linked()?.notify)(&window(), &self.dispatcher, notification)
    }

    #[cfg(any(windows, x11))]
    fn cancel_notification(&self, id: u32) -> Result<(), SystemError> {
        (notices_linked()?.cancel)(id)
    }

    #[cfg(any(windows, x11))]
    fn reports_taps(&self) -> bool {
        NOTICES.get().is_some()
    }

    #[cfg(feature = "dialogs")]
    fn pick_files(
        &self,
        picker: system::FilePicker,
        done: system::Reply<Vec<system::PickedFile>>,
    ) -> Result<(), SystemError> {
        (files()?.pick)(picker, done, self.dispatcher.clone())
    }

    #[cfg(feature = "dialogs")]
    fn save_file(
        &self,
        name: String,
        _mime: String,
        bytes: Vec<u8>,
        done: system::Reply<Result<(), SystemError>>,
    ) -> Result<(), SystemError> {
        (files()?.save)(name, bytes, done, self.dispatcher.clone())
    }
}

/// The address is one argument of a system call; no shell reads it.
#[cfg(windows)]
fn start(url: &std::ffi::OsStr) -> Result<(), SystemError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |text: &std::ffi::OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, url) = (wide("open".as_ref()), wide(url));
    // SAFETY: both strings end in a zero and live through the call, and every
    // other argument may be null.
    let done = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Anything above 32 is success, a rule kept from 16-bit Windows.
    match done as usize {
        33.. => Ok(()),
        code => Err(SystemError::Failed(format!(
            "no application opened the address (ShellExecute {code})"
        ))),
    }
}

/// Also a file, by its path: no shell reads that either.
#[cfg(not(windows))]
fn start(url: &std::ffi::OsStr) -> Result<(), SystemError> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(opener)
        .arg(url)
        .spawn()
        .map_err(|error| SystemError::Failed(format!("{opener}: {error}")))?;
    // Waited for elsewhere, so that no finished process is left behind.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(feature = "dialogs")]
mod dialogs {
    use sagui_core::platform::UiDispatcher;
    use sagui_core::system::{FilePicker, PickedFile, Reply, SystemError};
    use std::future::Future;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::Thread;

    fn dialog() -> rfd::AsyncFileDialog {
        let dialog = rfd::AsyncFileDialog::new();
        match super::parent_window() {
            Some(window) => dialog.set_parent(&*window),
            None => dialog,
        }
    }

    struct Unpark(Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    pub(super) fn block_on<F: Future>(future: F) -> F::Output {
        let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
        let mut context = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
            std::thread::park();
        }
    }

    /// Waits for a dialog away from the UI thread, which keeps drawing.
    fn wait(work: impl FnOnce() + Send + 'static) -> Result<(), SystemError> {
        std::thread::Builder::new()
            .name("sagui-dialog".into())
            .spawn(work)
            .map(drop)
            .map_err(|error| SystemError::Failed(error.to_string()))
    }

    pub(super) fn pick(
        picker: FilePicker,
        done: Reply<Vec<PickedFile>>,
        dispatcher: UiDispatcher,
    ) -> Result<(), SystemError> {
        let mut dialog = dialog();
        if let Some(extensions) = picker.extensions() {
            // A filter must have a name, and the patterns read the same in every
            // language.
            let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
            dialog = dialog.add_filter(patterns.join(", "), &extensions);
        }
        // The dialog is made here, on the UI thread, as macOS wants it.
        let answer: std::pin::Pin<Box<dyn Future<Output = Vec<rfd::FileHandle>> + Send>> =
            if picker.multiple {
                let files = dialog.pick_files();
                Box::pin(async { files.await.unwrap_or_default() })
            } else {
                let file = dialog.pick_file();
                Box::pin(async { file.await.into_iter().collect() })
            };
        wait(move || {
            let files: Vec<PickedFile> = block_on(answer)
                .iter()
                .map(|file| PickedFile::from_path(file.path()))
                .collect();
            dispatcher.post(move || done.send(files));
        })
    }

    pub(super) fn pick_folder(
        done: Reply<Option<PathBuf>>,
        dispatcher: UiDispatcher,
    ) -> Result<(), SystemError> {
        let answer = dialog().pick_folder();
        wait(move || {
            let folder = block_on(answer).map(|folder| folder.path().to_owned());
            dispatcher.post(move || done.send(folder));
        })
    }

    pub(super) fn save(
        name: String,
        bytes: Vec<u8>,
        done: Reply<Result<(), SystemError>>,
        dispatcher: UiDispatcher,
    ) -> Result<(), SystemError> {
        let answer = dialog().set_file_name(name).save_file();
        wait(move || {
            let result = match block_on(answer) {
                Some(file) => std::fs::write(file.path(), bytes)
                    .map_err(|error| SystemError::Failed(error.to_string())),
                None => Err(SystemError::Cancelled),
            };
            dispatcher.post(move || done.send(result));
        })
    }

    #[test]
    fn a_future_woken_by_another_thread_finishes() {
        let mut polled = false;
        let value = block_on(std::future::poll_fn(|context| {
            if polled {
                return Poll::Ready(7);
            }
            polled = true;
            let waker = context.waker().clone();
            std::thread::spawn(move || waker.wake());
            Poll::Pending
        }));
        assert_eq!(value, 7);
    }
}
