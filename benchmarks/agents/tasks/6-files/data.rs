#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: u32,
    pub name: &'static str,
    /// Size in KB. `None` for a folder.
    pub size: Option<u32>,
    pub children: Vec<Entry>,
}

fn file(id: u32, name: &'static str, size: u32) -> Entry {
    Entry { id, name, size: Some(size), children: Vec::new() }
}

fn folder(id: u32, name: &'static str, children: Vec<Entry>) -> Entry {
    Entry { id, name, size: None, children }
}

pub fn root() -> Entry {
    folder(1, "project", vec![
        folder(2, "src", vec![
            file(3, "main.rs", 4),
            file(4, "lib.rs", 18),
            folder(5, "widgets", vec![file(6, "button.rs", 9), file(7, "slider.rs", 12)]),
        ]),
        folder(8, "docs", vec![file(9, "guide.md", 31), file(10, "release-notes-and-migration-guide.md", 7)]),
        file(11, "Cargo.toml", 1),
        file(12, "README.md", 3),
    ])
}
