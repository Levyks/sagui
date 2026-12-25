use sagui::prelude::*;

pub fn view() -> impl View {
    let name = signal(String::new());
    let email = signal(String::new());
    let people = signal(2u32);
    let agreed = signal(false);
    let done = signal(String::new());
    form![
        text_input(name).label("Name").required(),
        text_input(email)
            .label("Email")
            .required()
            .validate(|e| if e.contains("@") {
                Ok(())
            } else {
                Err("Write it as name@example.com")
            })
            .hint("Only for the confirmation."),
        number_input(people).label("People").range(1, 8),
        checkbox("Remind me the day before", agreed),
        row![submit_button("Book the visit"), reset_button("Start over")].gap(8),
        text(move || done.get()).muted(),
    ]
    .gap(14)
    .on_submit(move || {
        done.set(format!("Booked for {}, {} people.", name.get(), people.get()))
    })
    .padding(24)
    .width(420.0)
}
