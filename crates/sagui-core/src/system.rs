//! What the system does for an application: links, sharing, files and folders, permissions
//! and notifications, the same calls on every platform.
//!
//! Call these on the UI thread. A function that takes a callback returns `Err`
//! and drops the callback when the request cannot even start. After `Ok` the
//! callback runs once, on the UI thread, from the event loop and never from
//! inside the call, so it can write signals.
//!
//! ```
//! use sagui_core::system::{self, Share, SystemError};
//! // No host is running here, and the call says so.
//! let asked = system::share(Share::text("Hello"));
//! assert_eq!(asked, Err(SystemError::Unsupported));
//! ```

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Why the system did not do something.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SystemError {
    /// This platform, or this host, cannot do it.
    Unsupported,
    /// The user or the system does not allow it.
    Denied,
    /// The user closed the dialog without choosing.
    Cancelled,
    /// It was tried and did not work. The text says what went wrong.
    Failed(String),
}

impl std::fmt::Display for SystemError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("not supported on this platform"),
            Self::Denied => f.write_str("not allowed"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for SystemError {}

/// Something an application may have to ask the user for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Permission {
    Notifications,
    Camera,
    Microphone,
    Location,
}

/// Whether the application may do what a [`Permission`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PermissionState {
    Granted,
    /// Refused. Asking again shows nothing; only the system's settings change it.
    Denied,
    /// Not decided yet: [`request_permission`] asks the user.
    Prompt,
    /// There is nothing to ask here, or the application did not declare it.
    Unsupported,
}

/// A file to send along with a [`Share`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShareFile {
    pub name: String,
    /// Such as `image/png`.
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl ShareFile {
    pub fn new(
        name: impl Into<String>,
        mime: impl Into<String>,
        bytes: impl Into<Vec<u8>>,
    ) -> Self {
        Self {
            name: name.into(),
            mime: mime.into(),
            bytes: bytes.into(),
        }
    }
}

/// What [`share`] hands to another application.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Share {
    pub title: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
    pub files: Vec<ShareFile>,
}

impl Share {
    pub fn new() -> Self {
        Self::default()
    }

    /// A share that starts with `text`.
    pub fn text(text: impl Into<String>) -> Self {
        Self::new().with_text(text)
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }

    pub fn file(
        mut self,
        name: impl Into<String>,
        mime: impl Into<String>,
        bytes: impl Into<Vec<u8>>,
    ) -> Self {
        self.files.push(ShareFile::new(name, mime, bytes));
        self
    }

    fn is_empty(&self) -> bool {
        self.text.is_none() && self.url.is_none() && self.files.is_empty()
    }
}

/// What [`pick_files`] lets the user choose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FilePicker {
    /// MIME types such as `application/pdf` or `image/*`, and extensions such as
    /// `.csv`. Empty means any file.
    pub kinds: Vec<String>,
    pub multiple: bool,
}

impl FilePicker {
    /// One file of any kind.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds pictures. On Android this opens the photo picker.
    pub fn images(self) -> Self {
        self.kinds(["image/*"])
    }

    /// Adds MIME types, or extensions with their dot.
    pub fn kinds<I>(mut self, kinds: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        self.kinds.extend(kinds.into_iter().map(Into::into));
        self
    }

    pub fn multiple(mut self) -> Self {
        self.multiple = true;
        self
    }

    pub fn images_only(&self) -> bool {
        !self.kinds.is_empty() && self.kinds.iter().all(|kind| kind.starts_with("image/"))
    }

    /// The extensions that the kinds stand for, for a dialog that only filters by
    /// name. `None` when any file must be allowed: no kinds, or one that is not
    /// known here, which a filter would hide.
    pub fn extensions(&self) -> Option<Vec<&str>> {
        let mut all = Vec::new();
        for kind in &self.kinds {
            if let Some(extension) = kind.strip_prefix('.') {
                all.push(extension);
                continue;
            }
            let before = all.len();
            let family = kind.strip_suffix('*');
            all.extend(
                MIME.iter()
                    .filter(|(_, mime)| {
                        family.map_or_else(|| mime == kind, |family| mime.starts_with(family))
                    })
                    .map(|(extension, _)| *extension),
            );
            if all.len() == before {
                return None;
            }
        }
        (!all.is_empty()).then_some(all)
    }
}

/// The common extensions and their MIME types.
const MIME: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("svg", "image/svg+xml"),
    ("heic", "image/heic"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("m4a", "audio/mp4"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("mov", "video/quicktime"),
    ("txt", "text/plain"),
    ("csv", "text/csv"),
    ("html", "text/html"),
    ("md", "text/markdown"),
    ("pdf", "application/pdf"),
    ("json", "application/json"),
    ("xml", "application/xml"),
    ("zip", "application/zip"),
];

/// The MIME type that a file's name suggests, `application/octet-stream` when it
/// suggests none.
pub fn mime_of(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    MIME.iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(extension))
        .map_or("application/octet-stream", |(_, mime)| mime)
}

type Read = dyn Fn() -> Result<Vec<u8>, SystemError> + Send + Sync;

#[derive(Clone)]
enum Source {
    Bytes(Arc<[u8]>),
    Path(PathBuf),
    Read(Arc<Read>),
}

/// A file the user chose or dropped. It may be sent to another thread and read there.
#[derive(Clone)]
pub struct PickedFile {
    name: String,
    mime: String,
    size: Option<u64>,
    source: Source,
}

impl std::fmt::Debug for PickedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PickedFile")
            .field("name", &self.name)
            .field("mime", &self.mime)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl PickedFile {
    /// A file held in memory, as in a browser and in tests.
    pub fn from_bytes(
        name: impl Into<String>,
        mime: impl Into<String>,
        bytes: impl Into<Vec<u8>>,
    ) -> Self {
        let bytes: Arc<[u8]> = bytes.into().into();
        Self {
            name: file_name(&name.into()),
            mime: mime.into(),
            size: Some(bytes.len() as u64),
            source: Source::Bytes(bytes),
        }
    }

    /// A file on disk, which [`read`](Self::read) reads when asked.
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        Self {
            mime: mime_of(&name).to_owned(),
            size: std::fs::metadata(&path).ok().map(|file| file.len()),
            name,
            source: Source::Path(path),
        }
    }

    /// A file that only the host knows how to read.
    pub fn from_reader(
        name: impl Into<String>,
        mime: impl Into<String>,
        size: Option<u64>,
        read: impl Fn() -> Result<Vec<u8>, SystemError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: file_name(&name.into()),
            mime: mime.into(),
            size,
            source: Source::Read(Arc::new(read)),
        }
    }

    /// Without any folder, and never empty.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn mime(&self) -> &str {
        &self.mime
    }

    /// In bytes, when the system says.
    pub fn size(&self) -> Option<u64> {
        self.size
    }

    /// Where the file is, on a desktop. Phones and browsers give no path.
    pub fn path(&self) -> Option<&Path> {
        match &self.source {
            Source::Path(path) => Some(path),
            _ => None,
        }
    }

    /// The whole content. A large file takes a while, so read it on a thread of
    /// your own and come back with a [`UiDispatcher`](crate::platform::UiDispatcher).
    pub fn read(&self) -> Result<Vec<u8>, SystemError> {
        match &self.source {
            Source::Bytes(bytes) => Ok(bytes.to_vec()),
            Source::Path(path) => {
                std::fs::read(path).map_err(|error| SystemError::Failed(error.to_string()))
            }
            Source::Read(read) => read(),
        }
    }
}

/// Of the same name and kind, with the same path, bytes or reader.
impl PartialEq for PickedFile {
    fn eq(&self, other: &Self) -> bool {
        let same = match (&self.source, &other.source) {
            (Source::Bytes(a), Source::Bytes(b)) => a == b,
            (Source::Path(a), Source::Path(b)) => a == b,
            (Source::Read(a), Source::Read(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        same && self.name == other.name && self.mime == other.mime
    }
}

/// The file at this path, see [`PickedFile::from_path`].
impl From<PathBuf> for PickedFile {
    fn from(path: PathBuf) -> Self {
        Self::from_path(path)
    }
}

/// The file at this path, see [`PickedFile::from_path`].
impl From<&str> for PickedFile {
    fn from(path: &str) -> Self {
        Self::from_path(path)
    }
}

/// A message the system shows outside the window.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Notification {
    /// One with the same id replaces it.
    pub id: u32,
    pub title: String,
    pub body: String,
}

impl Notification {
    pub fn new(id: u32, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            body: String::new(),
        }
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }
}

/// The callback of one request, for the host to answer. It is only a number, so
/// it can go to another thread and come back.
#[doc(hidden)]
pub struct Reply<T> {
    ticket: u64,
    of: PhantomData<fn(T)>,
}

impl<T> std::fmt::Debug for Reply<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reply({})", self.ticket)
    }
}

impl<T> Clone for Reply<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Reply<T> {}

type Callback<T> = Box<dyn FnOnce(T)>;

impl<T: 'static> Reply<T> {
    fn keep(done: impl FnOnce(T) + 'static) -> Self {
        let ticket = NEXT.get();
        NEXT.set(ticket + 1);
        let done: Callback<T> = Box::new(done);
        WAITING.with_borrow_mut(|waiting| waiting.insert(ticket, Box::new(done)));
        Self {
            ticket,
            of: PhantomData,
        }
    }

    fn forget(self) -> Option<Box<dyn Any>> {
        WAITING.with_borrow_mut(|waiting| waiting.remove(&self.ticket))
    }

    /// Runs the callback. A host calls this on the UI thread, from its event
    /// loop, while it holds nothing that the callback may need. Only the first
    /// answer counts.
    pub fn send(self, value: T) {
        let done = self.forget();
        if let Some(done) = done.and_then(|done| done.downcast::<Callback<T>>().ok()) {
            done(value);
        }
    }
}

/// What a platform does for the functions of this module. A host implements the
/// parts it has; the rest answer [`SystemError::Unsupported`].
///
/// A method that takes a [`Reply`] sends it later from the event loop, and only
/// if it returned `Ok`.
#[doc(hidden)]
pub trait SystemHost {
    /// Runs `task` on the UI thread, later.
    fn post(&self, task: Box<dyn FnOnce() + Send>);

    /// The user's languages, if this host decides them. Only the one of the tests does:
    /// an application asks before it has a host.
    fn languages(&self) -> Option<Vec<String>> {
        None
    }

    /// `url` has an allowed scheme.
    fn open_url(&self, url: &str) -> Result<(), SystemError> {
        let _ = url;
        Err(SystemError::Unsupported)
    }

    fn share(&self, share: Share) -> Result<(), SystemError> {
        let _ = share;
        Err(SystemError::Unsupported)
    }

    fn pick_files(
        &self,
        picker: FilePicker,
        done: Reply<Vec<PickedFile>>,
    ) -> Result<(), SystemError> {
        let _ = (picker, done);
        Err(SystemError::Unsupported)
    }

    /// `name` is a bare file name.
    fn save_file(
        &self,
        name: String,
        mime: String,
        bytes: Vec<u8>,
        done: Reply<Result<(), SystemError>>,
    ) -> Result<(), SystemError> {
        let _ = (name, mime, bytes, done);
        Err(SystemError::Unsupported)
    }

    /// `done` gets the folder, or `None` if the user cancels.
    fn pick_folder(&self, done: Reply<Option<PathBuf>>) -> Result<(), SystemError> {
        let _ = done;
        Err(SystemError::Unsupported)
    }

    /// `path` is not empty. The host refuses programs.
    fn open_path(&self, path: &Path) -> Result<(), SystemError> {
        let _ = path;
        Err(SystemError::Unsupported)
    }

    fn reveal_path(&self, path: &Path) -> Result<(), SystemError> {
        let _ = path;
        Err(SystemError::Unsupported)
    }

    fn permission(&self, permission: Permission) -> PermissionState {
        let _ = permission;
        PermissionState::Unsupported
    }

    fn request_permission(
        &self,
        permission: Permission,
        done: Reply<PermissionState>,
    ) -> Result<(), SystemError> {
        let _ = (permission, done);
        Err(SystemError::Unsupported)
    }

    fn notify(&self, notification: Notification) -> Result<(), SystemError> {
        let _ = notification;
        Err(SystemError::Unsupported)
    }

    fn cancel_notification(&self, id: u32) -> Result<(), SystemError> {
        let _ = id;
        Err(SystemError::Unsupported)
    }

    /// Whether taps on notifications reach [`notification_tapped`].
    fn reports_taps(&self) -> bool {
        false
    }
}

type OnTap = Box<dyn FnMut(u32)>;

thread_local! {
    static HOST: RefCell<Option<Rc<dyn SystemHost>>> = const { RefCell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static WAITING: RefCell<HashMap<u64, Box<dyn Any>>> = RefCell::default();
    static ON_TAP: RefCell<Option<OnTap>> = const { RefCell::new(None) };
    /// Taps that came before anyone listened, such as the one that started the app.
    static TAPS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

/// Makes `host` answer the calls of this thread, and forgets what an earlier
/// host left. Hosts call this when they start.
#[doc(hidden)]
pub fn install(host: Rc<dyn SystemHost>) {
    let old = HOST.replace(Some(host));
    // Dropped outside the borrows: a callback may own anything.
    let waiting = WAITING.take();
    let on_tap = ON_TAP.take();
    TAPS.take();
    drop((old, waiting, on_tap));
}

fn host() -> Result<Rc<dyn SystemHost>, SystemError> {
    HOST.with_borrow(Clone::clone)
        .ok_or(SystemError::Unsupported)
}

/// What a test set for `sagui::system::languages`.
#[doc(hidden)]
pub fn host_languages() -> Option<Vec<String>> {
    host().ok()?.languages()
}

/// Keeps `done` if `ask` accepted the request.
fn request<T: 'static>(
    done: impl FnOnce(T) + 'static,
    ask: impl FnOnce(&dyn SystemHost, Reply<T>) -> Result<(), SystemError>,
) -> Result<(), SystemError> {
    let host = host()?;
    let reply = Reply::keep(done);
    let asked = ask(&*host, reply);
    if asked.is_err() {
        drop(reply.forget());
    }
    asked
}

/// The schemes [`open_url`] launches. Others, such as `file` or one that another
/// application registered, could run things the application did not mean to.
const SCHEMES: [&str; 6] = ["http", "https", "mailto", "tel", "sms", "geo"];

fn check_url(url: &str) -> Result<(), SystemError> {
    let failed = |why: &str| Err(SystemError::Failed(why.to_owned()));
    // A quote ends the argument in the command line of some Windows handlers.
    if url.chars().any(|c| c.is_control() || c == '"') {
        return failed("the address has a quote or a control character; encode it");
    }
    match url.split_once(':') {
        Some((scheme, rest))
            if !rest.is_empty() && SCHEMES.iter().any(|s| scheme.eq_ignore_ascii_case(s)) =>
        {
            Ok(())
        }
        _ => failed("only http, https, mailto, tel, sms and geo addresses are opened"),
    }
}

/// A name with no folders in it, safe to create a file with. Also for the names that
/// come from other applications, which may hold a path, or characters that are not seen
/// or turn the text around, to be written elsewhere or look like another kind of file.
fn file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let unwanted = |c: char| {
        c.is_control()
            || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}')
            || matches!(c, '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let clean: String = last.chars().filter(|&c| !unwanted(c)).collect();
    let mut clean = clean.trim().trim_start_matches('.');
    // Longer ones fit no file system. The end is kept, for the extension.
    while clean.len() > 200 {
        let mut rest = clean.chars();
        rest.next();
        clean = rest.as_str();
    }
    if clean.is_empty() {
        "file".to_owned()
    } else {
        clean.to_owned()
    }
}

/// Opens a `http`, `https`, `mailto`, `tel`, `sms` or `geo` address in the
/// application that handles it. `Ok` means the system was asked to.
pub fn open_url(url: &str) -> Result<(), SystemError> {
    check_url(url)?;
    host()?.open_url(url)
}

/// Offers text, an address or files to another application. `Ok` means the
/// system's sheet was asked for; no platform says what the user did with it.
pub fn share(mut share: Share) -> Result<(), SystemError> {
    if share.is_empty() {
        return Err(SystemError::Failed("there is nothing to share".to_owned()));
    }
    for file in &mut share.files {
        file.name = file_name(&file.name);
    }
    host()?.share(share)
}

/// Lets the user choose files. `done` gets none of them if the user cancels.
pub fn pick_files(
    picker: FilePicker,
    done: impl FnOnce(Vec<PickedFile>) + 'static,
) -> Result<(), SystemError> {
    request(done, |host, reply| host.pick_files(picker, reply))
}

/// Lets the user save `bytes` as a file, proposing `name`. `done` says whether
/// it was written, or [`SystemError::Cancelled`].
pub fn save_file(
    name: &str,
    mime: &str,
    bytes: impl Into<Vec<u8>>,
    done: impl FnOnce(Result<(), SystemError>) + 'static,
) -> Result<(), SystemError> {
    let (name, mime, bytes) = (file_name(name), mime.to_owned(), bytes.into());
    request(done, |host, reply| host.save_file(name, mime, bytes, reply))
}

/// Lets the user choose a folder, for applications that work on the files in one.
/// `done` gets `None` if the user cancels. Only desktops have folders to choose.
pub fn pick_folder(done: impl FnOnce(Option<PathBuf>) + 'static) -> Result<(), SystemError> {
    request(done, |host, reply| host.pick_folder(reply))
}

fn check_path(path: &Path) -> Result<(), SystemError> {
    if path.as_os_str().is_empty() {
        return Err(SystemError::Failed("the path is empty".to_owned()));
    }
    Ok(())
}

/// Opens a file, or a folder, in the application the system has for it. It does
/// not start programs: what the system would run instead of show, such as an
/// executable, a script or a shortcut, is refused, as is what does not exist.
/// `Ok` means the system was asked to. Only on desktops.
pub fn open_path(path: impl AsRef<Path>) -> Result<(), SystemError> {
    check_path(path.as_ref())?;
    host()?.open_path(path.as_ref())
}

/// Shows a file, or a folder, in the file manager, selected in the folder that
/// holds it. `Ok` means the system was asked to. Only on desktops.
pub fn reveal_path(path: impl AsRef<Path>) -> Result<(), SystemError> {
    check_path(path.as_ref())?;
    host()?.reveal_path(path.as_ref())
}

/// How things stand now, without asking the user.
pub fn permission(permission: Permission) -> PermissionState {
    host().map_or(PermissionState::Unsupported, |host| {
        host.permission(permission)
    })
}

/// Asks the user, if the system still lets an application ask, and tells `done`
/// how things stand afterwards.
pub fn request_permission(
    permission: Permission,
    done: impl FnOnce(PermissionState) + 'static,
) -> Result<(), SystemError> {
    request(done, |host, reply| {
        host.request_permission(permission, reply)
    })
}

/// Shows a notification. It needs [`Permission::Notifications`] and answers
/// [`SystemError::Denied`] without it.
pub fn notify(notification: Notification) -> Result<(), SystemError> {
    host()?.notify(notification)
}

/// Takes a notification away, if it is still there.
pub fn cancel_notification(id: u32) -> Result<(), SystemError> {
    host()?.cancel_notification(id)
}

/// Calls `tapped` with the id of each notification the user taps, also the one
/// that started the application. It replaces an earlier listener, so register
/// once, when the application starts.
pub fn on_notification(tapped: impl FnMut(u32) + 'static) -> Result<(), SystemError> {
    let host = host()?;
    if !host.reports_taps() {
        return Err(SystemError::Unsupported);
    }
    let old = ON_TAP.replace(Some(Box::new(tapped)));
    drop(old);
    if TAPS.with_borrow(|taps| !taps.is_empty()) {
        host.post(Box::new(deliver_taps));
    }
    Ok(())
}

/// A host reports that the user tapped a notification. Call it as
/// [`Reply::send`] is called: on the UI thread, from the event loop.
#[doc(hidden)]
pub fn notification_tapped(id: u32) {
    TAPS.with_borrow_mut(|taps| taps.push(id));
    deliver_taps();
}

fn deliver_taps() {
    // Taken out while it runs: it may register another, or cause another tap.
    while let Some(mut tapped) = ON_TAP.take() {
        let next = TAPS.with_borrow_mut(|taps| (!taps.is_empty()).then(|| taps.remove(0)));
        if let Some(id) = next {
            tapped(id);
        }
        ON_TAP.with_borrow_mut(|current| {
            current.get_or_insert(tapped);
        });
        if next.is_none() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Queue = RefCell<Vec<Box<dyn FnOnce() + Send>>>;

    #[derive(Default)]
    struct Fake {
        tasks: Queue,
        opened: RefCell<Vec<String>>,
        shared: RefCell<Vec<Share>>,
        pick: Cell<Option<Reply<Vec<PickedFile>>>>,
    }

    impl SystemHost for Fake {
        fn post(&self, task: Box<dyn FnOnce() + Send>) {
            self.tasks.borrow_mut().push(task);
        }
        fn open_url(&self, url: &str) -> Result<(), SystemError> {
            self.opened.borrow_mut().push(url.to_owned());
            Ok(())
        }
        fn share(&self, share: Share) -> Result<(), SystemError> {
            self.shared.borrow_mut().push(share);
            Ok(())
        }
        fn pick_files(
            &self,
            _: FilePicker,
            done: Reply<Vec<PickedFile>>,
        ) -> Result<(), SystemError> {
            self.pick.set(Some(done));
            Ok(())
        }
        fn reports_taps(&self) -> bool {
            true
        }
    }

    fn fake() -> Rc<Fake> {
        let fake = Rc::new(Fake::default());
        install(fake.clone());
        fake
    }

    fn run(fake: &Fake) {
        let tasks = std::mem::take(&mut *fake.tasks.borrow_mut());
        tasks.into_iter().for_each(|task| task());
    }

    #[test]
    fn a_picked_file_cannot_name_a_place_or_pretend() {
        for (given, name) in [
            ("photo.png", "photo.png"),
            ("../../databases/app.db", "app.db"),
            ("C:\\Windows\\x.txt", "x.txt"),
            ("a/..", "file"),
            ("", "file"),
            (" \u{0}\n ", "file"),
            ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
            (".profile", "profile"),
        ] {
            let file = PickedFile::from_bytes(given, "", *b"");
            assert_eq!(file.name(), name, "{given:?}");
        }
        let long = PickedFile::from_bytes("ä".repeat(500) + ".png", "", *b"");
        assert!(long.name().len() <= 200 && long.name().ends_with(".png"));
    }

    #[test]
    fn only_addresses_of_the_listed_schemes_are_opened() {
        let fake = fake();
        for url in [
            "https://example.com/a?b=c",
            "HTTP://example.com",
            "mailto:a@example.com?subject=Hi there",
            "tel:+5511999999999",
            "sms:123",
            "geo:0,0?q=x",
        ] {
            assert_eq!(open_url(url), Ok(()), "{url}");
        }
        assert_eq!(fake.opened.borrow().len(), 6);
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "intent://x",
            "content://x/y",
            "ms-settings:network",
            "C:\\Windows\\System32\\calc.exe",
            "calc.exe",
            "https:",
            " https://example.com",
            "https://example.com/\" --flag",
            "https://example.com/\nx",
            "",
        ] {
            assert!(
                matches!(open_url(url), Err(SystemError::Failed(_))),
                "{url}"
            );
        }
        assert_eq!(fake.opened.borrow().len(), 6);
    }

    #[test]
    fn a_callback_runs_once_when_the_host_answers() {
        let fake = fake();
        let got = Rc::new(RefCell::new(Vec::new()));
        let seen = got.clone();
        pick_files(FilePicker::new(), move |files| {
            seen.borrow_mut().push(files.len());
        })
        .unwrap();
        assert!(got.borrow().is_empty(), "not from inside the call");
        let reply = fake.pick.get().unwrap();
        reply.send(vec![PickedFile::from_bytes("a", "text/plain", *b"a")]);
        reply.send(Vec::new());
        assert_eq!(*got.borrow(), [1]);
    }

    #[test]
    fn a_refused_request_drops_its_callback() {
        fake();
        let held = Rc::new(());
        let kept = held.clone();
        let asked = save_file("a.txt", "text/plain", *b"a", move |_| drop(kept));
        assert_eq!(asked, Err(SystemError::Unsupported));
        assert_eq!(Rc::strong_count(&held), 1);
        assert_eq!(permission(Permission::Camera), PermissionState::Unsupported);
    }

    #[test]
    fn a_tap_before_anyone_listens_is_delivered_later() {
        let fake = fake();
        notification_tapped(7);
        let got = Rc::new(RefCell::new(Vec::new()));
        let seen = got.clone();
        on_notification(move |id| seen.borrow_mut().push(id)).unwrap();
        assert!(got.borrow().is_empty(), "not from inside the call");
        run(&fake);
        notification_tapped(8);
        assert_eq!(*got.borrow(), [7, 8]);
    }

    #[test]
    fn shared_files_get_bare_names() {
        let fake = fake();
        share(Share::new().file("../../a/b?.txt", "text/plain", *b"x")).unwrap();
        share(Share::new().file("..", "text/plain", *b"x")).unwrap();
        let shared = fake.shared.borrow();
        assert_eq!(shared[0].files[0].name, "b.txt");
        assert_eq!(shared[1].files[0].name, "file");
        assert!(matches!(share(Share::new()), Err(SystemError::Failed(_))));
    }

    #[test]
    fn kinds_become_extensions_only_when_all_are_known() {
        let images = FilePicker::new().images();
        assert!(images.images_only());
        assert!(images.extensions().unwrap().contains(&"png"));
        let some = FilePicker::new().kinds([".log", "application/pdf"]);
        assert!(!some.images_only());
        assert_eq!(some.extensions().unwrap(), ["log", "pdf"]);
        assert_eq!(FilePicker::new().extensions(), None);
        let unknown = FilePicker::new().kinds(["application/x-thing"]);
        assert_eq!(unknown.extensions(), None);
        assert_eq!(mime_of("Photo.JPG"), "image/jpeg");
        assert_eq!(mime_of("noext"), "application/octet-stream");
    }
}
