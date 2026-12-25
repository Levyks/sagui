use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let saving = signal(false);

    wrap_panel((
        button("Save changes").primary(),
        button("Export").icon(icons::DOWNLOAD),
        button("Cancel").quiet(),
        button("Delete").danger().icon(icons::TRASH_2),
        button("Archive").enabled(saving),
    ))
    .gap(8)
    .padding(24)
}
