use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let dropped = signal(Vec::<(String, String)>::new());
    col![
        drop_zone(
            card(
                col![
                    icon(icons::FILE_UP).size(24.0),
                    text("Drop text files here"),
                    text("They stay in your browser.").muted(),
                ]
                .gap(6)
                .align(Alignment::Center),
            )
            .height(130.0),
        )
        .accept_extensions(["txt", "md", "csv", "json", "toml", "rs"])
        .on_files(move |files, _| {
            // A path on a desktop, contents in a browser: `read` works for both.
            dropped.set(
                files
                    .iter()
                    .map(|file| {
                        let bytes = file.read().unwrap_or_default();
                        let text = String::from_utf8_lossy(&bytes);
                        let lines = text.lines().count();
                        (file.name().to_owned(), format!("{} bytes, {lines} lines", bytes.len()))
                    })
                    .collect(),
            );
        }),
        list(dropped, |file| file.0.clone())
            .label(|file| &file.0)
            .accessible_label("Dropped files")
            .item(|file| {
                row![
                    text(move || file.with(|f| f.0.clone())).flex(1),
                    text(move || file.with(|f| f.1.clone())).muted(),
                ]
            })
            .empty(|| text("Nothing dropped yet").muted())
            .flex(1),
    ]
    .gap(14)
    .stretch()
    .padding(24)
}
