use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let mail = signal(vec![
        ("Ana Duarte", "The keys are under the blue pot"),
        ("Water company", "No water on Tuesday morning"),
        ("Téo Ribeiro", "Photos from Sunday"),
        ("Library", "Your book is due in three days"),
    ]);
    let drop = move |from: &'static str| mail.update(|mail| mail.retain(|m| m.0 != from));
    virtual_list(mail, move |message| {
        let (from, about) = message.with(|m| *m);
        swipe_actions(col![text(from).heading(), text(about).muted()].gap(2).padding(16))
            .leading([swipe_action("Archive", move || drop(from)).icon(icons::ARCHIVE)])
            .trailing([swipe_action("Delete", move || drop(from))
                .icon(icons::TRASH_2)
                .danger()])
    })
    .key(|message| message.0)
    .accessible_label("Mail")
}
