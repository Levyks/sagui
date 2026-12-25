//! Native OS file dialogs and message boxes (Win32 COM / macOS NSOpenPanel / Linux XDG Portal) via `rfd`.

use std::path::{Path, PathBuf};

/// Native OS open/save/folder picker dialog builder, for the desktop alone. Its calls
/// wait until the dialog closes, and the window does not draw meanwhile. To open or save
/// a file on every platform, without waiting, use `sagui::system::pick_files` and
/// `save_file`.
#[derive(Debug, Default, Clone)]
pub struct FileDialog {
    title: Option<String>,
    directory: Option<PathBuf>,
    file_name: Option<String>,
    filters: Vec<(String, Vec<String>)>,
}

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn directory(mut self, dir: impl AsRef<Path>) -> Self {
        self.directory = Some(dir.as_ref().to_path_buf());
        self
    }

    pub fn file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(name.into());
        self
    }

    /// Adds a file type filter, e.g. `.filter("Images", &["png", "jpg"])`.
    pub fn filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self {
        self.filters.push((
            name.into(),
            extensions.iter().map(|s| (*s).to_owned()).collect(),
        ));
        self
    }

    fn build_rfd(&self) -> rfd::FileDialog {
        let mut d = rfd::FileDialog::new();
        if let Some(title) = &self.title {
            d = d.set_title(title);
        }
        if let Some(dir) = &self.directory {
            d = d.set_directory(dir);
        }
        if let Some(name) = &self.file_name {
            d = d.set_file_name(name);
        }
        for (name, exts) in &self.filters {
            let ext_refs: Vec<&str> = exts.iter().map(String::as_str).collect();
            d = d.add_filter(name, &ext_refs);
        }
        d
    }

    /// Opens a native single-file picker dialog.
    pub fn open_file(&self) -> Option<PathBuf> {
        self.build_rfd().pick_file()
    }

    /// Opens a native multi-file picker dialog.
    pub fn open_files(&self) -> Option<Vec<PathBuf>> {
        self.build_rfd().pick_files()
    }

    /// Opens a native save-file dialog.
    pub fn save_file(&self) -> Option<PathBuf> {
        self.build_rfd().save_file()
    }

    /// Opens a native folder picker dialog.
    pub fn pick_folder(&self) -> Option<PathBuf> {
        self.build_rfd().pick_folder()
    }
}

/// Native OS alert / confirmation dialog helper.
pub struct MessageBox;

impl MessageBox {
    pub fn info(title: impl Into<String>, message: impl Into<String>) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Info)
            .set_title(title)
            .set_description(message)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }

    pub fn warning(title: impl Into<String>, message: impl Into<String>) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(title)
            .set_description(message)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }

    pub fn error(title: impl Into<String>, message: impl Into<String>) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(title)
            .set_description(message)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }

    /// Shows a native Yes/No confirmation dialog and returns `true` if the user clicked Yes.
    pub fn confirm_yes_no(title: impl Into<String>, message: impl Into<String>) -> bool {
        Self::confirm_with(title, message, |dialog| dialog.show())
    }

    fn confirm_with(
        title: impl Into<String>,
        message: impl Into<String>,
        show: impl FnOnce(rfd::MessageDialog) -> rfd::MessageDialogResult,
    ) -> bool {
        let dialog = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Info)
            .set_title(title)
            .set_description(message)
            .set_buttons(rfd::MessageButtons::YesNo);
        matches!(show(dialog), rfd::MessageDialogResult::Yes)
    }
}

#[test]
fn native_dialog_builders_and_confirmation_results_without_display() {
    let picker = FileDialog::new()
        .title("Open report")
        .directory(".")
        .file_name("report.csv")
        .filter("Spreadsheet", &["csv", "tsv"])
        .filter("Text", &["txt"]);
    assert_eq!(picker.filters.len(), 2);
    assert_eq!(picker.filters[0].1, ["csv", "tsv"]);
    let _native_builder = picker.build_rfd();
    // Stop before the synchronous platform call. Only Yes counts as consent.
    use rfd::MessageDialogResult::{Cancel, Custom, No, Ok, Yes};
    for (result, expected) in [
        (Yes, true),
        (No, false),
        (Ok, false),
        (Cancel, false),
        (Custom("No".into()), false),
    ] {
        assert_eq!(
            MessageBox::confirm_with("Changes", "Keep changes?", |_dialog| result),
            expected
        );
    }
}
