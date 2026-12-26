use sagui::localization::packs;
use sagui::prelude::*;

sagui_i18n::load! {
    en: "locales/en.toml",
    pt_br: "locales/pt-BR.toml",
}

pub fn view() -> impl View {
    // The signal that App::localization_signal was given.
    let language = crate::language();
    let t = translations();
    let portuguese = signal(false);
    Effect::new(move || {
        language.set(if portuguese.get() { packs::brazilian_portuguese() } else { packs::english() });
    });
    let count = signal(1u32);
    let day = signal(Some(SimpleDate::new(2026, 12, 26)));
    col![
        segmented([false, true], portuguese)
            .label(|pt| if *pt { "Português" } else { "English" })
            .accessible_label("Language"),
        text(t.title).heading(),
        text(t.apples(count)),
        text(t.weight(move || f64::from(count.get() * 15) / 100.0)),
        wrap_panel((
            button(t.add).on_click(move || count.update(|n| *n += 1)),
            // The controls of sagui change with it.
            date_picker(day).accessible_label("Date").width(180.0),
        ))
        .gap(12),
    ]
    .gap(12)
    .padding(24)
}
