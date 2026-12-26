use sagui::prelude::*;
use sagui_charts::{line_chart, sparkline};

pub fn view() -> impl View {
    // Seconds since 1970, one for each value.
    let times = signal((0..24).map(|h| 1_790_000_000.0 + f64::from(h) * 3600.0).collect::<Vec<_>>());
    let sent = signal((0..24).map(|h| 40.0 + 18.0 * (f64::from(h) / 3.5).sin()).collect::<Vec<_>>());
    // Nothing was measured for three hours: the line has a gap.
    let received = signal(
        (0..24)
            .map(|h| if (9..12).contains(&h) { f64::NAN } else { 22.0 + 9.0 * (f64::from(h) / 2.5).cos() })
            .collect::<Vec<_>>(),
    );
    col![
        line_chart(times)
            .series("Sent", sent)
            .series("Received", received)
            .area()
            .legend_values()
            .format_value(|v| format!("{v:.0} MB"))
            .accessible_label("Traffic of a day")
            .flex(1),
        row![
            sparkline(sent).accessible_label("Sent today").width(120.0),
            button("Another hour").on_click(move || {
                times.update(|t| t.push(t[t.len() - 1] + 3600.0));
                sent.update(|v| v.push(v[v.len() - 1] * 0.9 + 4.0));
                received.update(|v| v.push(v[v.len() - 1] * 0.8 + 6.0));
            }),
        ]
        .gap(12)
        .align(Alignment::Center),
    ]
    .gap(14)
    .stretch()
    .padding(24)
}
