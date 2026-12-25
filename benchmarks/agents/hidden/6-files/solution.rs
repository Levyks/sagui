use sagui::prelude::*;
use sagui::icons;
use std::collections::HashSet;
mod data;
use data::{Entry, root};

fn find(entry: &Entry, id: u32, above: &str) -> Option<(String, Entry)> {
    let path = if above.is_empty() { entry.name.to_owned() } else { format!("{above}/{}", entry.name) };
    if entry.id == id { return Some((path, entry.clone())); }
    entry.children.iter().find_map(|c| find(c, id, &path))
}

pub fn view() -> impl View {
    let model = signal(vec![root()]);
    let selected = signal(None::<u32>);
    let query = signal(String::new());
    let entry = move || selected.get().and_then(|id| model.with(|m| find(&m[0], id, "")));
    hsplitter(signal(0.5),
        col![
            text_input(query).label("Find file").icon(icons::SEARCH),
            tree(model, |e| e.id).children(|e| &e.children).label(|e| e.name)
                .icon(|e| if e.size.is_some() { Some(icons::FILE) } else { Some(icons::FOLDER) })
                .expanded(signal(HashSet::from([1]))).filter_text(query).selected(selected).flex(1),
        ].gap(12).padding(16),
        switch(selected, move |_| match entry() {
            None => col![text("Select a file").muted()].padding(16).boxed(),
            Some((path, e)) => col![
                text(e.name).heading().wrap(),
                text(path).muted().wrap(),
                text(match e.size { Some(kb) => format!("{kb} KB"), None => format!("{} items", e.children.len()) }),
            ].gap(8).padding(16).boxed(),
        }),
    )
}
