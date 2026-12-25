use sagui::{icons, prelude::*};

#[derive(Clone)]
struct Track {
    name: &'static str,
    by: &'static str,
    length: &'static str,
}

pub fn view() -> impl View {
    let tracks = signal(
        [
            ("Low tide", "Casa Azul", "3:42"),
            ("Paper boats", "Nara Vento", "4:10"),
            ("Second floor", "The Lamplighters", "2:58"),
            ("Slow train to Olinda", "Casa Azul", "5:21"),
            ("Tin roof", "Nara Vento", "3:07"),
        ]
        .map(|(name, by, length)| Track { name, by, length })
        .to_vec(),
    );
    let playing = signal(Some("Paper boats"));
    list(tracks, |t| t.name)
        .label(|t| t.name)
        .item(|row| {
            row![
                icon(icons::PLAY).size(14.0).muted(),
                col![
                    text(move || row.with(|t| t.name.to_owned())),
                    text(move || row.with(|t| t.by.to_owned())).caption().muted(),
                ]
                .gap(1)
                .flex(1),
                text(move || row.with(|t| t.length.to_owned())).muted(),
            ]
            .gap(12)
            .align(Alignment::Center)
        })
        .row_height(|_| 48.0)
        .selected(playing)
        .on_reorder(move |moved| {
            tracks.update(|t| {
                moved.apply(t, |t| t.name);
            })
        })
        .accessible_label("Queue")
        .margin(Insets::uniform(24.0))
}
