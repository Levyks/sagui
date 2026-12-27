//! How messages meet the application's language and the ways to use a text.
use sagui::core::platform::{AppConfig, PlatformHost, RootBuilder};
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

/// Portuguese in Brazil is the closest to that of Portugal, before the default.
#[test]
fn an_application_starts_in_the_closest_language_of_the_user() {
    let packs = || [packs::english(), packs::brazilian_portuguese()];
    assert_eq!(LANGUAGES, ["en", "pt-BR"]);
    let ui = TestApp::new(text(""));
    let starts_in = |user: &[&str]| {
        ui.system().set_languages(user.iter().copied());
        locale_for_user(packs()).formats().language_tag.clone()
    };
    assert_eq!(starts_in(&["pt-PT"]), "pt-BR");
    assert_eq!(starts_in(&["fr", "pt-PT", "en"]), "pt-BR");
    assert_eq!(starts_in(&["en-GB", "pt-BR"]), "en-US");
    assert_eq!(starts_in(&["ja"]), "en-US");
    assert_eq!(starts_in(&[]), "en-US");
}

#[test]
#[should_panic(expected = "number 1 is \"pt-BR\", but the file is \"en\"")]
fn the_packs_have_to_be_those_of_the_files() {
    let _ = locale_for_user([packs::brazilian_portuguese(), packs::english()]);
}

/// Keeps what a window is made from, and makes its tree as a real host does.
#[derive(Default, Clone)]
struct Window(std::rc::Rc<std::cell::RefCell<Option<(AppConfig, UiTree)>>>);

impl PlatformHost for Window {
    fn run(self, config: AppConfig, build: Option<RootBuilder>) {
        let mut tree = match config.localization_signal {
            Some(locale) => UiTree::with_localization_signal(locale),
            None => UiTree::new(),
        };
        let root = build.expect("a window")(&mut tree);
        tree.set_root(root);
        *self.0.borrow_mut() = Some((config, tree));
    }
}

#[test]
fn titles_and_tooltips_have_the_language_from_the_first_frame() {
    let t = translations();
    let locale = signal(packs::brazilian_portuguese());
    let window = Window::default();
    App::new()
        .title(t.cart.title) // before the language is given
        .tray_icon(TrayIconConfig::new(t.greetings.hello))
        .localization_signal(locale)
        .run_with(window.clone(), move || text(t.greetings.hello));
    let made = window.0.take();
    let (config, tree) = made.expect("the window");
    assert_eq!(config.title, "Seu carrinho");
    let tray = config.tray.expect("the icon");
    assert_eq!(tray.tooltip, "Olá!");
    assert_eq!(tree.window_title().as_deref(), Some("Seu carrinho"));
    // The host asks right after the change, before it updates the tree.
    locale.set(packs::english());
    assert_eq!(tree.window_title().as_deref(), Some("Your cart"));
    assert_eq!(tray.tooltip_source.expect("live").eval(), "Hello!");
}

#[test]
fn placeholders_and_busy_messages_follow_the_language() {
    let t = translations();
    let locale = signal(packs::english());
    let chosen = signal(None::<String>);
    let mut app = TestApp::with_localization_signal(
        col![
            select(signal(vec!["a".to_owned()]), |s: &String| s.clone())
                .label(|s| s)
                .selected(chosen)
                .placeholder(t.cart.title),
            busy_indicator(true, text("page")).message(t.greetings.hello),
        ],
        locale,
    );
    let drawn = |app: &TestApp| app.drawn_texts().join("|");
    assert!(drawn(&app).contains("Your cart") && drawn(&app).contains("Hello!"));
    locale.set(packs::brazilian_portuguese());
    app.pump_frame();
    let now = drawn(&app);
    assert!(
        now.contains("Seu carrinho") && now.contains("Olá!"),
        "{now}"
    );
}

/// An error of an application, worded by its messages.
#[derive(Debug)]
struct Offline;

impl std::fmt::Display for Offline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&translations().greetings.hello.get())
    }
}

#[test]
fn a_failure_on_screen_changes_with_the_language() {
    let locale = signal(packs::english());
    let mut app = TestApp::with_localization_signal(
        sagui::core::tree::scoped_view(|_| {
            load(|| async { Err::<String, _>(Offline) }).view(|name| text(name))
        }),
        locale,
    );
    app.expect_text("Hello!");
    locale.set(packs::brazilian_portuguese());
    app.pump_frame();
    app.expect_text(&translations().greetings.hello.get());
    assert_ne!(translations().greetings.hello.get(), "Hello!");
}
