use sagui::prelude::*;

pub fn view() -> impl View {
    let secret = signal(String::new());
    let strength = Memo::new(move || secret.with(|s| s.chars().count()));
    col![
        text("New password"),
        password_box(secret).accessible_label("New password").width(300),
        progress_bar(move || (strength.get() as f64 / 14.0).min(1.0))
            .max(1.0)
            .width(300.0)
            .height(4.0),
        text(move || match strength.get() {
            0 => "Use a sentence you will remember.".to_owned(),
            n @ 1..14 => format!("{} more characters", 14 - n),
            _ => "Long enough".to_owned(),
        })
        .muted(),
    ]
    .gap(8)
    .padding(24)
}
