use sagui::prelude::*;

#[derive(Clone, Copy, PartialEq)]
struct Job(&'static str);

pub fn view() -> impl View {
    let waiting = signal(vec![
        Job("Sharpen the plane"),
        Job("Glue the frame"),
        Job("Order varnish"),
    ]);
    let done = signal(vec![Job("Cut the boards")]);
    row![lane("Waiting", waiting, done, "Finish"), lane("Done", done, waiting, "Reopen")]
        .gap(16)
        .stretch()
        .padding(24)
}

/// Every drag has a button that does the same, for the keyboard.
fn lane(
    title: &'static str,
    here: Signal<Vec<Job>>,
    other: Signal<Vec<Job>>,
    act: &'static str,
) -> impl View {
    let take = |job: Job, from: Signal<Vec<Job>>, to: Signal<Vec<Job>>| {
        from.update(|jobs| jobs.retain(|j| *j != job));
        to.update(|jobs| jobs.push(job));
    };
    col![
        text(title).muted(),
        for_each_keyed(
            move || here.get(),
            |job| job.0,
            move |_, job| {
                let job = job.get_untracked();
                card(
                    row![
                        text(job.0).flex(1),
                        button(act)
                            .quiet()
                            .accessible_label(format!("{act}: {}", job.0))
                            .on_click(move || take(job, here, other)),
                    ]
                    .align(Alignment::Center),
                )
                .padding(Insets::uniform_xy(12.0, 6.0))
                .draggable(move || job)
            },
        )
        .spacing(8.0),
    ]
    .gap(8)
    .stretch()
    .padding(8)
    .accept_drop(move |job: &Job| !here.get_untracked().contains(job))
    .on_drop(move |job: Job, _| take(job, other, here))
    .flex(1)
}
