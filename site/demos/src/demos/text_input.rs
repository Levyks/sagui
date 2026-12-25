use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let name = signal("Ana Duarte".to_owned());
    let email = signal("ana@".to_owned());
    let phone = signal(String::new());

    col![
        text_input(name).label("Name").icon(icons::USER).clearable(true),
        text_input(email)
            .label("Email")
            .hint("We only write about your account.")
            .validate(|v| if v.contains('.') {
                Ok(())
            } else {
                Err("Enter a full address")
            }),
        text_input(phone)
            .label("Phone")
            .mask("(00) 00000-0000")
            .placeholder("(81) 90000-0000"),
    ]
    .gap(16)
    .padding(24)
}
