use sagui::prelude::*;

pub fn view() -> impl View {
    let printing = signal(true);
    let say = move |busy: &str, idle: &str| if printing.get() { busy.to_owned() } else { idle.to_owned() };
    let line = |dot: StatusDot, name: &'static str| row![dot, text(name)].gap(10).align(Alignment::Center);
    col![
        line(status_dot("Online").success(), "Front desk"),
        line(status_dot("Low on paper").warning(), "Workshop"),
        line(status_dot("Offline").danger(), "Cellar"),
        row![
            status_dot(move || say("Printing", "Ready"))
                .success()
                .pulse(printing),
            text(move || say("Office, printing", "Office")),
            button(move || say("Stop", "Print"))
                .on_click(move || printing.update(|p| *p = !*p)),
        ]
        .gap(10)
        .align(Alignment::Center),
    ]
    .gap(12)
    .padding(24)
}
