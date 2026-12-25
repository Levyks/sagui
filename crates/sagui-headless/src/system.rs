//! A system that records what it was asked, and answers what the test decided.

use sagui_core::platform::UiDispatcher;
use sagui_core::system::{
    self, FilePicker, Notification, Permission, PermissionState, PickedFile, Reply, Share,
    ShareFile, SystemError, SystemHost,
};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Default)]
struct State {
    fails: Option<SystemError>,
    opened: Vec<String>,
    shared: Vec<Share>,
    pickers: Vec<FilePicker>,
    picks: VecDeque<Vec<PickedFile>>,
    saved: Vec<ShareFile>,
    save_result: Option<SystemError>,
    folders: VecDeque<Option<PathBuf>>,
    opened_paths: Vec<PathBuf>,
    revealed: Vec<PathBuf>,
    permissions: HashMap<Permission, PermissionState>,
    /// What the user will say when asked.
    answers: HashMap<Permission, PermissionState>,
    showing: Vec<Notification>,
    languages: Option<Vec<String>>,
}

/// The system of a [`TestHarness`](crate::TestHarness), from
/// [`TestHarness::system`](crate::TestHarness::system). It can do everything, so
/// that a test decides what goes wrong. Callbacks run with the harness's other
/// tasks, in `run_tasks` or `run_until_idle`.
#[derive(Clone)]
pub struct FakeSystem {
    state: Rc<RefCell<State>>,
    dispatcher: UiDispatcher,
}

impl FakeSystem {
    pub(crate) fn new(dispatcher: UiDispatcher) -> Self {
        Self {
            state: Rc::default(),
            dispatcher,
        }
    }

    /// Makes this the system that `sagui::system` talks to on this thread.
    pub(crate) fn install(&self) {
        system::install(Rc::new(self.clone()));
    }

    /// From now on every request answers `error`; `None` to work again.
    pub fn fail_with(&self, error: impl Into<Option<SystemError>>) {
        self.state.borrow_mut().fails = error.into();
    }

    /// The languages of the user, preferred first. US English until this is called.
    pub fn set_languages<L: Into<String>>(&self, tags: impl IntoIterator<Item = L>) {
        let tags = tags.into_iter().map(Into::into).collect();
        self.state.borrow_mut().languages = Some(tags);
    }

    /// The addresses opened, in order.
    pub fn opened(&self) -> Vec<String> {
        self.state.borrow().opened.clone()
    }

    /// What was shared, in order.
    pub fn shared(&self) -> Vec<Share> {
        self.state.borrow().shared.clone()
    }

    /// Adds what the next file picker returns. A picker with nothing added is
    /// cancelled.
    pub fn pick(&self, files: Vec<PickedFile>) {
        self.state.borrow_mut().picks.push_back(files);
    }

    /// What the pickers asked for.
    pub fn pickers(&self) -> Vec<FilePicker> {
        self.state.borrow().pickers.clone()
    }

    /// The files the application saved.
    pub fn saved(&self) -> Vec<ShareFile> {
        self.state.borrow().saved.clone()
    }

    /// Makes saving end in `error`, such as [`SystemError::Cancelled`].
    pub fn save_ends_in(&self, error: impl Into<Option<SystemError>>) {
        self.state.borrow_mut().save_result = error.into();
    }

    /// Sets the folder the next folder picker returns. A picker with nothing set
    /// is cancelled.
    pub fn pick_next_folder(&self, folder: impl Into<PathBuf>) {
        let folders = &mut self.state.borrow_mut().folders;
        folders.push_back(Some(folder.into()));
    }

    /// The files and folders opened, in order.
    pub fn opened_paths(&self) -> Vec<PathBuf> {
        self.state.borrow().opened_paths.clone()
    }

    /// The files and folders shown in the file manager, in order.
    pub fn revealed_paths(&self) -> Vec<PathBuf> {
        self.state.borrow().revealed.clone()
    }

    /// How a permission stands now. It starts as [`PermissionState::Prompt`].
    pub fn set_permission(&self, permission: Permission, state: PermissionState) {
        let permissions = &mut self.state.borrow_mut().permissions;
        permissions.insert(permission, state);
    }

    /// What the user says when asked for a permission that is still `Prompt`.
    /// Without this they say yes.
    pub fn answer_permission(&self, permission: Permission, state: PermissionState) {
        self.state.borrow_mut().answers.insert(permission, state);
    }

    /// The notifications on screen.
    pub fn notifications(&self) -> Vec<Notification> {
        self.state.borrow().showing.clone()
    }

    /// The user taps a notification. The listener hears it with the next tasks.
    pub fn tap_notification(&self, id: u32) {
        let showing = &mut self.state.borrow_mut().showing;
        showing.retain(|notification| notification.id != id);
        self.dispatcher
            .post(move || system::notification_tapped(id));
    }

    fn check(&self) -> Result<(), SystemError> {
        self.state.borrow().fails.clone().map_or(Ok(()), Err)
    }

    fn answer<T: Send + 'static>(&self, reply: Reply<T>, value: T) {
        self.dispatcher.post(move || reply.send(value));
    }
}

impl SystemHost for FakeSystem {
    fn post(&self, task: Box<dyn FnOnce() + Send>) {
        self.dispatcher.post(task);
    }

    fn languages(&self) -> Option<Vec<String>> {
        let set = self.state.borrow().languages.clone();
        Some(set.unwrap_or_else(|| vec!["en-US".to_owned()]))
    }

    fn open_url(&self, url: &str) -> Result<(), SystemError> {
        self.check()?;
        self.state.borrow_mut().opened.push(url.to_owned());
        Ok(())
    }

    fn share(&self, share: Share) -> Result<(), SystemError> {
        self.check()?;
        self.state.borrow_mut().shared.push(share);
        Ok(())
    }

    fn pick_files(
        &self,
        picker: FilePicker,
        done: Reply<Vec<PickedFile>>,
    ) -> Result<(), SystemError> {
        self.check()?;
        let mut state = self.state.borrow_mut();
        state.pickers.push(picker);
        let files = state.picks.pop_front().unwrap_or_default();
        self.answer(done, files);
        Ok(())
    }

    fn save_file(
        &self,
        name: String,
        mime: String,
        bytes: Vec<u8>,
        done: Reply<Result<(), SystemError>>,
    ) -> Result<(), SystemError> {
        self.check()?;
        let mut state = self.state.borrow_mut();
        let result = state.save_result.clone().map_or(Ok(()), Err);
        if result.is_ok() {
            state.saved.push(ShareFile::new(name, mime, bytes));
        }
        self.answer(done, result);
        Ok(())
    }

    fn pick_folder(&self, done: Reply<Option<PathBuf>>) -> Result<(), SystemError> {
        self.check()?;
        let folder = self.state.borrow_mut().folders.pop_front().flatten();
        self.answer(done, folder);
        Ok(())
    }

    // The test's paths need not exist, and nothing is started.
    fn open_path(&self, path: &Path) -> Result<(), SystemError> {
        self.check()?;
        self.state.borrow_mut().opened_paths.push(path.to_owned());
        Ok(())
    }

    fn reveal_path(&self, path: &Path) -> Result<(), SystemError> {
        self.check()?;
        self.state.borrow_mut().revealed.push(path.to_owned());
        Ok(())
    }

    fn permission(&self, permission: Permission) -> PermissionState {
        if self.state.borrow().fails == Some(SystemError::Unsupported) {
            return PermissionState::Unsupported;
        }
        let state = self.state.borrow();
        let known = state.permissions.get(&permission);
        known.copied().unwrap_or(PermissionState::Prompt)
    }

    fn request_permission(
        &self,
        permission: Permission,
        done: Reply<PermissionState>,
    ) -> Result<(), SystemError> {
        self.check()?;
        let mut now = self.permission(permission);
        if now == PermissionState::Prompt {
            let answer = self.state.borrow().answers.get(&permission).copied();
            now = answer.unwrap_or(PermissionState::Granted);
            self.set_permission(permission, now);
        }
        self.answer(done, now);
        Ok(())
    }

    fn notify(&self, notification: Notification) -> Result<(), SystemError> {
        self.check()?;
        if self.permission(Permission::Notifications) == PermissionState::Denied {
            return Err(SystemError::Denied);
        }
        let showing = &mut self.state.borrow_mut().showing;
        showing.retain(|old| old.id != notification.id);
        showing.push(notification);
        Ok(())
    }

    fn cancel_notification(&self, id: u32) -> Result<(), SystemError> {
        self.check()?;
        let showing = &mut self.state.borrow_mut().showing;
        showing.retain(|notification| notification.id != id);
        Ok(())
    }

    fn reports_taps(&self) -> bool {
        self.check().is_ok()
    }
}
