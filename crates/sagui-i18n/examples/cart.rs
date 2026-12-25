//! Two languages, a plural and a live switch.
//!
//! Run with: cargo run -p sagui-i18n --example cart
use sagui::localization::{Localization, packs};
use sagui::prelude::*;

sagui_i18n::load! {
    en: "examples/locales/en.toml",
    pt_br: "examples/locales/pt-BR.toml",
}

fn main() {
    // The one of the user, or the closest to it.
    let locale = locale_for_user([packs::english(), packs::brazilian_portuguese()]);
    let locale = signal(locale);
    App::new()
        .title(translations().cart.title)
        .size(440, 460)
        .localization_signal(locale)
        .run(move || page(locale));
}

fn page(locale: RwSignal<Localization>) -> impl View {
    let t = translations();
    let name = signal("Ana".to_owned());
    let count = signal(1);
    col![
        text(t.language).muted(),
        row![
            button("English").on_click(move || locale.set(packs::english())),
            button("Português").on_click(move || locale.set(packs::brazilian_portuguese())),
        ]
        .gap(8),
        text(t.greetings.hello).title(),
        text(t.greetings.welcome(name)),
        text_input(name).label(t.profile.name),
        text(t.cart.title).heading(),
        text(t.cart.items(count)),
        text(t.cart.weight(move || f64::from(count.get()) * 0.5)),
        row![
            button(t.cart.add)
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
            button(t.cart.remove).on_click(move || count.update(|n| *n = (*n - 1).max(0))),
        ]
        .gap(8),
    ]
    .gap(12)
    .padding(24)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sagui::headless::TestApp;

    #[test]
    fn the_page_is_used_in_two_languages() {
        let locale = signal(packs::english());
        let mut app = TestApp::with_localization_signal(page(locale), locale).with_size(440., 460.);
        app.expect_text("Welcome back, Ana!");
        app.expect_text("1 item");
        app.button("Add one").click();
        app.expect_text("2 items");
        app.expect_text("Weight: 1 kg");
        app.button("Add one").click();
        app.expect_text("Weight: 1.5 kg");
        app.button("Português").click();
        app.expect_text("Que bom ver você de novo, Ana!");
        app.expect_text("3 itens");
        app.expect_text("Peso: 1,5 kg");
        app.input("Seu nome").fill("Bia");
        app.expect_text("Que bom ver você de novo, Bia!");
        app.button("Remover um").click();
        app.button("Remover um").click();
        app.expect_text("1 item");
        app.expect_no_overflow();
    }
}
