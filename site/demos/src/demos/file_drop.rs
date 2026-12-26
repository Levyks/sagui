use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let read = signal(Vec::<(String, String)>::new());
    // Dropped or chosen, the files are of one type. `read` works everywhere; on a
    // desktop `path` says where the file is.
    let add = move |files: Vec<system::PickedFile>| {
        let line = |file: &system::PickedFile| {
            let bytes = file.read().unwrap_or_default();
            let lines = String::from_utf8_lossy(&bytes).lines().count();
            (file.name().to_owned(), format!("{} bytes, {lines} lines", bytes.len()))
        };
        read.set(files.iter().map(line).collect());
    };
    let choose = move || {
        let picker = system::FilePicker::new().kinds([".txt", ".md", ".csv", ".json"]).multiple();
        let _ = system::pick_files(picker, add);
    };
    col![
        drop_zone(card(
            col![
                icon(icons::FILE_UP).size(24.0),
                text("Drop text files here. They stay in your browser.").wrap(),
                button("Choose files").on_click(choose),
            ]
            .gap(8)
            .align(Alignment::Center),
        ))
        .accept_extensions(["txt", "md", "csv", "json"])
        .on_files(move |files, _| add(files)),
        list(read, |file| file.0.clone())
            .label(|file| &file.0)
            .accessible_label("Files read")
            .item(|file| {
                row![
                    text(move || file.with(|f| f.0.clone())).flex(1),
                    text(move || file.with(|f| f.1.clone())).muted(),
                ]
            })
            .empty(|| text("Nothing here yet").muted())
            .flex(1),
    ]
    .gap(14)
    .stretch()
    .padding(24)
}
