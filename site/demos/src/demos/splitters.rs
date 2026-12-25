use sagui::prelude::*;

pub fn view() -> impl View {
    let side = |title: &'static str, about: &'static str| {
        col![text(title).heading(), text(about).wrap().muted()]
            .gap(6)
            .padding(20)
            .stretch()
    };
    hsplitter(
        signal(0.4),
        side("Original", "O barco sai às seis, com ou sem vento."),
        side("Translation", "The boat leaves at six, wind or no wind."),
    )
    .min_first(140.0)
    .min_second(160.0)
}
