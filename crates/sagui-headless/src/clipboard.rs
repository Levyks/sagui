//! The clipboard of a test: in memory, and taking files.

use sagui_core::event::DataObject;
use sagui_core::platform::{Clipboard, MemoryClipboard};
use std::any::Any;
use std::path::PathBuf;

/// File paths, separated by NUL.
pub(crate) const FILES: &str = "application/x-file-list";

#[derive(Default)]
pub(crate) struct TestClipboard(MemoryClipboard);

/// Records `paths` if `clipboard` is that of a test; `None` if it is not.
pub fn set_files_on(clipboard: &mut dyn Any, paths: &[PathBuf]) -> Option<bool> {
    let test = clipboard.downcast_mut::<TestClipboard>()?;
    let names: Vec<_> = paths.iter().map(|p| p.to_string_lossy()).collect();
    let mut data = DataObject::new();
    data.set_bytes(FILES, names.join("\0").into_bytes());
    test.0.set_data(&data);
    Some(true)
}

impl Clipboard for TestClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.0.get_text()
    }

    fn set_text(&mut self, text: &str) {
        self.0.set_text(text);
    }

    fn as_any(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn get_data(&mut self) -> DataObject {
        self.0.get_data()
    }

    fn set_data(&mut self, data: &DataObject) {
        self.0.set_data(data);
    }
}
