//! The system services on the desktop: links open in the user's applications and
//! files go through the native dialogs. There is no share sheet, permission
//! prompt or notification here, and the calls say so.

use sagui_core::platform::UiDispatcher;
use sagui_core::system::{self, SystemError, SystemHost};
use std::rc::Rc;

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
thread_local! {
    static FILES: std::cell::Cell<Option<&'static Files>> = const { std::cell::Cell::new(None) };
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
        open(url)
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
fn open(url: &str) -> Result<(), SystemError> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, url) = (wide("open"), wide(url));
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

#[cfg(not(windows))]
fn open(url: &str) -> Result<(), SystemError> {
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

#[cfg(all(test, windows, has_sw, feature = "dialogs"))]
pub(crate) use dialogs::parent;
#[cfg(feature = "dialogs")]
pub(crate) use dialogs::set_parent;

#[cfg(feature = "dialogs")]
mod dialogs {
    use sagui_core::platform::UiDispatcher;
    use sagui_core::system::{FilePicker, PickedFile, Reply, SystemError};
    use std::cell::RefCell;
    use std::future::Future;
    use std::sync::{Arc, Weak};
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::Thread;
    use winit::window::Window;

    thread_local! {
        /// The window that dialogs belong to. Weak, so that it can still close.
        static PARENT: RefCell<Weak<Window>> = const { RefCell::new(Weak::new()) };
    }

    pub(crate) fn set_parent(window: &Arc<Window>) {
        PARENT.set(Arc::downgrade(window));
    }

    #[cfg(all(test, windows, has_sw))]
    pub(crate) fn parent() -> Option<Arc<Window>> {
        PARENT.with_borrow(Weak::upgrade)
    }

    fn dialog() -> rfd::AsyncFileDialog {
        let dialog = rfd::AsyncFileDialog::new();
        match PARENT.with_borrow(Weak::upgrade) {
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
