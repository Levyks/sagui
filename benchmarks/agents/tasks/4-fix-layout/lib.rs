use sagui::prelude::*;

/// The page. Keep this name and signature: it is how the page is opened and tested.
pub fn view() -> impl View {
    let steps: Vec<(u32, String, &'static str)> = (1..=15)
        .map(|n| {
            let name = match n % 3 {
                0 => format!("Step {n}: copy the measurement database to the new storage server"),
                1 => format!("Step {n}: check"),
                _ => format!("Step {n}: restart the collector service"),
            };
            (n, name, if n < 5 { "Finished" } else { "Waiting" })
        })
        .collect();
    let steps = signal(steps);
    let message = signal(String::from("Not started"));

    col![
        row![
            text("Migration of the metering platform").title(),
            text(move || message.get()).muted(),
        ]
        .gap(24),
        text("This moves all meters, readings and users to the new platform. Nobody can sign in while it runs. It takes about forty minutes and can be stopped at any time, in which case everything goes back to how it was."),
        row![
            button("Start the migration").primary().on_click(move || message.set("Running".into())),
            button("Check requirements first").on_click(move || message.set("Checked".into())),
            button("Download the report").on_click(move || message.set("Downloaded".into())),
        ]
        .gap(8),
        text("Steps").heading(),
        for_each_keyed(
            steps,
            |step| step.0,
            |_, step| {
                row![
                    text(move || step.get().1),
                    text(move || step.get().2.to_owned()).muted(),
                ]
                .gap(300)
            },
        ),
    ]
    .gap(12)
    .padding(16)
}
