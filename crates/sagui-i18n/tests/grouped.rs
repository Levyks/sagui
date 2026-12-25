use sagui::headless::TestApp;
use sagui::localization::packs;
use sagui::prelude::*;
use sagui_i18n::grouped;

sagui_i18n::load! {
    en: "examples/locales/en.toml",
    pt_br: "examples/locales/pt-BR.toml",
}

#[test]
fn a_grouped_number_follows_the_signal_and_the_language() {
    let t = translations();
    let count = signal(1234567);
    let mut ui = TestApp::builder()
        .locale(packs::brazilian_portuguese())
        .mount(move || text(t.cart.items(grouped(count))));
    assert!(
        ui.drawn_texts()[0].starts_with("1.234.567 "),
        "{:?}",
        ui.drawn_texts()
    );
    count.set(-1000);
    ui.pump_frame();
    assert!(ui.drawn_texts()[0].starts_with("-1.000 "));
    // Outside a view, the language of the last one.
    assert_eq!(t.cart.items(grouped(|| 2500)).get(), "2.500 itens");
    assert_eq!(t.cart.weight(grouped(12345.5)).get(), "Peso: 12.345,5 kg");
    // Without it, a number is written as it is.
    assert_eq!(t.cart.items(12000).get(), "12000 itens");
    assert_eq!(t.cart.items(grouped(1)).get(), "1 item");
}
