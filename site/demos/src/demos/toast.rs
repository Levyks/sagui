use sagui::prelude::*;

pub fn view() -> impl View {
    let messages = toasts();
    let archived = signal(0);
    toast_host(
        messages,
        col![
            wrap_panel((
                button("Archive a message").on_click(move || {
                    archived.update(|n| *n += 1);
                    messages
                        .show("Message archived")
                        .action("Undo", move || archived.update(|n| *n -= 1));
                }),
                button("Save").on_click(move || {
                    messages.success("Changes saved");
                }),
                button("Go offline").on_click(move || {
                    messages.warning("You are offline. Changes will be sent later.");
                }),
            ))
            .gap(8),
            text(move || format!("{} archived", archived.get())).muted(),
        ]
        .gap(14)
        .padding(24),
    )
}
