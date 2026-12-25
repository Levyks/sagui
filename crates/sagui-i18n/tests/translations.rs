//! How messages meet the application's language and the ways to use a text.
use sagui::core::tree::UiTree;
use sagui::headless::TestApp;
use sagui::localization::{DateOrder, LocaleFormats, Localization, Message, packs};
use sagui::prelude::*;

sagui_i18n::load! {
    en: "examples/locales/en.toml",
    pt_br: "examples/locales/pt-BR.toml",
}

#[test]
fn a_fixed_locale_and_the_default() {
    let t = translations();
    let view = move || text(t.greetings.hello);
    let mut app = TestApp::builder().mount(view);
    app.expect_text("Hello!");
    let mut app = TestApp::builder()
        .locale(packs::brazilian_portuguese())
        .mount(view);
    app.expect_text("Olá!");
}

#[test]
fn a_locale_set_later_reaches_texts_on_screen() {
    let t = translations();
    let mut tree = UiTree::with_localization(packs::english());
    let root = tree.mount(|tree| text(t.greetings.hello).build(tree));
    tree.set_root(root);
    let shown = |tree: &mut UiTree| {
        tree.process_reactive_updates();
        tree.layout(Size::new(300., 100.));
        tree.paint(&mut Default::default());
        tree.text_runs().remove(0).text
    };
    assert_eq!(shown(&mut tree), "Hello!");
    tree.set_localization(packs::brazilian_portuguese());
    assert_eq!(shown(&mut tree), "Olá!");
}

#[test]
fn each_window_keeps_its_own_language() {
    let t = translations();
    let count = signal(2);
    let view = move || text(t.cart.items(count));
    let mut english = TestApp::builder().mount(view);
    let mut brazilian = TestApp::builder()
        .locale(packs::brazilian_portuguese())
        .mount(view);
    count.set(5);
    english.pump_frame();
    brazilian.pump_frame();
    english.expect_text("5 items");
    brazilian.expect_text("5 itens");
}

#[test]
fn an_event_handler_and_a_closure_read_the_language_of_now() {
    let t = translations();
    let locale = signal(packs::english());
    let seen = signal(String::new());
    let mut app = TestApp::with_localization_signal(
        col![
            button("Now").on_click(move || seen.set(t.greetings.welcome("Ana").into())),
            text(move || format!("<{}>", t.greetings.hello.get())),
        ],
        locale,
    );
    app.button("Now").click();
    assert_eq!(seen.get(), "Welcome back, Ana!");
    locale.set(packs::brazilian_portuguese());
    app.pump_frame();
    app.expect_text("<Olá!>");
    app.button("Now").click();
    assert_eq!(seen.get(), "Que bom ver você de novo, Ana!");
}

#[test]
fn parameters_take_values_signals_memos_and_closures() {
    let t = translations();
    let n = signal(1);
    let name = "Bia".to_owned();
    let texts = [
        t.cart.items(1).get(),
        t.cart.items(2usize).get(),
        t.cart.items(n).get(),
        t.cart.items(n.read_only()).get(),
        t.cart.items(Memo::new(move || n.get() + 1)).get(),
        t.cart.items(move || n.get() * 3).get(),
        t.greetings.welcome(7).get(),
        t.greetings.welcome(&name).get(),
    ];
    assert_eq!(
        texts,
        [
            "1 item",
            "2 items",
            "1 item",
            "1 item",
            "2 items",
            "3 items",
            "Welcome back, 7!",
            "Welcome back, Bia!",
        ]
    );
}

mod unfinished {
    #![allow(deprecated)] // the warning that lists what is missing
    sagui_i18n::load! {
        en: "examples/locales/en.toml",
        fr: partial("tests/locales/fr.toml"),
    }
}

#[test]
fn a_partial_language_borrows_from_the_default() {
    let t = unfinished::translations();
    let mut app = TestApp::builder().locale(french()).mount(move || {
        col![
            text(t.greetings.hello),
            text(t.greetings.welcome("Ana")),
            // In the plural form of English, which in French would be `one`.
            text(t.cart.items(0)),
            text(t.cart.weight(1.5)),
        ]
    });
    app.expect_text("Bonjour !");
    app.expect_text("Welcome back, Ana!");
    app.expect_text("0 items");
    app.expect_text("Weight: 1,5 kg");
}

/// A language sagui has no pack for in this build: only its formats are given.
fn french() -> Localization {
    let mut formats = LocaleFormats::default();
    formats.language_tag = "fr-CA".into();
    formats.decimal_separator = ',';
    Localization::new(
        formats,
        [(Message::Close, "Fermer")],
        Some(&packs::english()),
    )
    .unwrap()
}

// From here on, the code of the guide.

fn italian() -> Localization {
    let mut formats = LocaleFormats::default();
    formats.language_tag = "it-IT".into();
    formats.decimal_separator = ',';
    formats.date_order = DateOrder::DayMonthYear;
    formats.hour12 = false;
    Localization::new(
        formats,
        [
            (Message::Required, "Campo obbligatorio"),
            (Message::Close, "Chiudi"),
        ],
        Some(&packs::english()),
    )
    .expect("English has every message")
}

#[test]
fn a_language_without_a_pack_and_places_that_take_a_string() {
    let t = translations();
    let toasts = toasts();
    let mut app = TestApp::builder().locale(italian()).mount(move || {
        let page = col![
            text(t.greetings.hello),
            button("Save").on_click(move || {
                toasts.success(t.cart.title);
            }),
        ];
        toast_host(toasts, page)
    });
    app.expect_text("Hello!");
    app.button("Save").click();
    app.expect_text("Your cart");
    let tray = TrayIconConfig::new(t.cart.title)
        .menu_builder(move || vec![TrayMenuItem::action(t.cart.add, || ())]);
    let items = tray.menu_builder.expect("a builder")();
    assert!(matches!(&items[0], TrayMenuItem::Action { label, .. } if label == "Add one"));
}
