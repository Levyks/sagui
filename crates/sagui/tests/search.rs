//! What the built-in searches match, and `table(..).filter_text(..)`.
#![cfg(feature = "headless")]
use sagui::search::{fold, matches_words};
use sagui::{headless::TestApp, prelude::*};
use std::{cell::RefCell, rc::Rc};

#[test]
fn every_word_in_any_order_ignoring_case_and_accents() {
    assert_eq!(fold("São PAULO"), "sao paulo");
    assert!(matches_words("Relatório de vendas", "VENDAS relatorio"));
    assert!(matches_words("Relatório de vendas", "  "));
    assert!(!matches_words("Relatório de vendas", "vendas estoque"));
}

#[derive(Clone)]
struct Part {
    id: u32,
    name: &'static str,
    stock: u32,
}

fn parts() -> RwSignal<Vec<Part>> {
    let part = |id, name, stock| Part { id, name, stock };
    signal(vec![
        part(1, "Porca sextavada", 40),
        part(2, "Parafuso de aço", 7),
        part(3, "Arruela", 12),
    ])
}

fn shown(ui: &mut TestApp) -> Vec<&'static str> {
    ui.run_until_idle();
    // Rows are named by their first column, however it is drawn.
    let tree = ui.dump();
    ["Porca sextavada", "Parafuso de aço", "Arruela"]
        .into_iter()
        .filter(|name| tree.contains(name))
        .collect()
}

#[test]
fn a_table_filters_by_the_text_of_its_columns_and_marks_it() {
    let query = signal(String::new());
    let items = parts();
    let mut ui = TestApp::builder().size(600., 300.).mount(move || {
        table(items, |p: &Part| p.id)
            .columns([
                Column::text("Name", |p: &Part| p.name),
                Column::number("Id", |p: &Part| p.id).hidden(),
                Column::computed("Stock", |p: &Part| format!("{} un", p.stock)),
                Column::view("Code", |_: Row<Part>| label("tag"))
                    .as_text(|p: &Part| format!("PC-{:03}", p.id)),
            ])
            .filter_text(query)
    });
    assert_eq!(shown(&mut ui).len(), 3);
    query.set("ACO para".into());
    assert_eq!(shown(&mut ui), ["Parafuso de aço"]);
    // One word of the query is drawn apart, in the heavier weight.
    assert!(ui.drawn_texts().contains(&"aço"), "{:?}", ui.drawn_texts());
    query.set("40 porca".into());
    assert_eq!(shown(&mut ui), ["Porca sextavada"]);
    // A hidden column is searched too.
    query.set("3 arruela".into());
    assert_eq!(shown(&mut ui), ["Arruela"]);
    query.set("pc-003".into());
    assert_eq!(shown(&mut ui), ["Arruela"]);
    query.set(String::new());
    assert_eq!(shown(&mut ui).len(), 3);
    assert!(ui.drawn_texts().contains(&"Parafuso de aço"));
}

#[test]
fn a_remote_table_sends_the_filter_text_to_the_loader() {
    let query = signal("porca".to_owned());
    let asked = Rc::new(RefCell::new(Vec::new()));
    let out = asked.clone();
    let mut ui = TestApp::builder().size(600., 300.).mount(move || {
        let source = remote(move |query: Query, reply: Reply<Part>| {
            out.borrow_mut().push(query.text);
            reply.page(vec![], false);
        })
        .debounce(std::time::Duration::ZERO);
        table(source, |p: &Part| p.id)
            .columns([Column::text("Name", |p: &Part| p.name)])
            .filter_text(query)
    });
    ui.run_until_idle();
    query.set("sextavada".into());
    ui.run_until_idle();
    assert_eq!(*asked.borrow(), ["porca", "sextavada"]);
}

#[test]
fn list_tree_and_select_match_words_in_any_order() {
    let names = || signal(vec!["Parafuso de aço".to_owned(), "Arruela".to_owned()]);
    let mut ui = TestApp::builder().size(300., 300.).mount(move || {
        list(names(), |n| n.clone())
            .label(|n| n)
            .filter_text("aco parafuso")
    });
    ui.run_until_idle();
    assert!(ui.drawn_texts().contains(&"aço"), "{:?}", ui.drawn_texts());
    assert!(!ui.drawn_texts().contains(&"Arruela"));

    let mut ui = TestApp::builder().size(300., 300.).mount(move || {
        tree(names(), |n| n.clone())
            .label(|n| n)
            .filter_text("aco parafuso")
    });
    ui.run_until_idle();
    assert!(ui.drawn_texts().contains(&"Parafuso de aço"));
    assert!(!ui.drawn_texts().contains(&"Arruela"));
}

#[test]
fn a_select_matches_words_in_any_order() {
    let picked = signal(None);
    let mut ui = TestApp::builder().size(300., 300.).mount(move || {
        select_of(signal(vec!["Parafuso de aço", "Arruela"]))
            .field_label("Part")
            .search()
            .selected(picked)
    });
    ui.select("Part")
        .search("aco parafuso")
        .choose("Parafuso de aço");
    assert_eq!(picked.get(), Some("Parafuso de aço"));
}
