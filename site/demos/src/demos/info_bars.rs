use sagui::prelude::*;

pub fn view() -> impl View {
    let (old, saved) = (signal(true), signal(true));
    col![
        show(
            move || old.get(),
            info_bar("The scale in the workshop has not reported since yesterday.")
                .title("Out of date")
                .warning()
                .action(button("Read it now").on_click(move || old.set(false))),
        ),
        show(
            move || saved.get(),
            info_bar("The new prices are in the shop.")
                .success()
                .on_close(move || saved.set(false)),
        ),
        info_bar("Prices are without tax."),
        row![button("Show them all again").on_click(move || {
            old.set(true);
            saved.set(true);
        })],
    ]
    .gap(10)
    .stretch()
    .padding(24)
}
