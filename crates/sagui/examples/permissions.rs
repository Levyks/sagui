//! Run with cargo run -p sagui --example permissions.
use sagui::core::render::Icon;
use sagui::prelude::*;
use std::collections::HashSet;

// Small local icons on the 24 unit grid, in tenths. `sagui::icons` has a full
// set behind the `icons` feature.
const CHIP: Icon = Icon::from_data(&[
    0, 60, 60, 1, 180, 60, 1, 180, 180, 1, 60, 180, 4, 0, 90, 30, 1, 90, 60, 0, 150, 30, 1, 150,
    60, 0, 90, 180, 1, 90, 210, 0, 150, 180, 1, 150, 210, 0, 30, 90, 1, 60, 90, 0, 30, 150, 1, 60,
    150, 0, 180, 90, 1, 210, 90, 0, 180, 150, 1, 210, 150,
]);
const SLIDERS: Icon = Icon::from_data(&[
    48, 140, 170, 33, 50, 170, 32, 190, 70, 49, 100, 70, 48, 200, 170, 35, 200, 187, 187, 200, 170,
    200, 51, 153, 200, 140, 187, 140, 170, 35, 140, 153, 153, 140, 170, 140, 51, 187, 140, 200,
    153, 200, 170, 4, 48, 100, 70, 35, 100, 87, 87, 100, 70, 100, 51, 53, 100, 40, 87, 40, 70, 35,
    40, 53, 53, 40, 70, 40, 51, 87, 40, 100, 53, 100, 70, 4,
]);
const PULSE: Icon = Icon::from_data(&[
    0, 30, 120, 1, 70, 120, 1, 100, 50, 1, 140, 190, 1, 170, 120, 1, 210, 120,
]);
const TERMINAL: Icon =
    Icon::from_data(&[0, 40, 70, 1, 100, 120, 1, 40, 170, 0, 120, 180, 1, 200, 180]);
const DONE: Icon = Icon::from_data(&[
    0, 210, 120, 3, 210, 170, 170, 210, 120, 210, 3, 70, 210, 30, 170, 30, 120, 3, 30, 70, 70, 30,
    120, 30, 3, 170, 30, 210, 70, 210, 120, 0, 80, 120, 1, 110, 150, 1, 160, 95,
]);

const SEARCH: Icon = Icon::from_data(&[
    0, 180, 110, 3, 180, 149, 149, 180, 110, 180, 3, 71, 180, 40, 149, 40, 110, 3, 40, 71, 71, 40,
    110, 40, 3, 149, 40, 180, 71, 180, 110, 0, 160, 160, 1, 210, 210,
]);

const SHIELD: Icon = Icon::from_data(&[
    16, 200, 130, 35, 200, 180, 165, 205, 123, 220, 3, 121, 220, 119, 220, 117, 219, 19, 75, 205,
    40, 180, 40, 130, 17, 40, 60, 35, 40, 54, 44, 50, 50, 50, 3, 70, 50, 95, 38, 112, 23, 3, 117,
    19, 123, 19, 128, 23, 35, 145, 38, 170, 50, 190, 50, 19, 196, 50, 200, 54, 200, 60, 4, 0, 90,
    120, 1, 110, 140, 1, 150, 100,
]);
const SUMMARY: Icon = Icon::from_data(&[
    32, 60, 220, 19, 49, 220, 40, 211, 40, 200, 17, 40, 40, 35, 40, 29, 49, 20, 60, 20, 49, 140,
    20, 3, 146, 20, 153, 23, 157, 27, 1, 193, 63, 51, 197, 67, 200, 74, 200, 80, 17, 200, 200, 35,
    200, 211, 191, 220, 180, 220, 4, 48, 140, 20, 17, 140, 70, 35, 140, 76, 144, 80, 150, 80, 49,
    200, 80, 32, 100, 90, 33, 80, 90, 32, 160, 130, 33, 80, 130, 32, 160, 170, 33, 80, 170,
]);

#[cfg(feature = "sw")]
mod support;
fn main() {
    let pt = std::env::args().any(|a| a == "--pt");
    #[cfg(feature = "sw")]
    if support::capture_if_requested(500., 520., || permissions(pt)) {
        return;
    }
    App::new()
        .title(if pt {
            "Permissões"
        } else {
            "Device permissions"
        })
        .size(500, 520)
        .run(move || permissions(pt));
}

/// "1 de 4", on a pill once something is checked, and muted without one before.
/// `count_pill` shows a single number, so this is the badge with text.
fn count(checked: usize, total: usize, pt: bool) -> impl View {
    let text = format!("{checked} {} {total}", if pt { "de" } else { "of" });
    if checked > 0 {
        badge(text).accent().boxed()
    } else {
        // The badge's side padding, so both kinds of count line up.
        label(text)
            .caption()
            .muted()
            .margin(Insets::new(0.0, 0.0, 8.0, 0.0))
            .boxed()
    }
}

struct Permission {
    id: String,
    label: String,
    children: Vec<Permission>,
    lazy: bool,
}

fn group(id: &str, label: &str, children: Vec<Permission>) -> Permission {
    Permission {
        id: id.into(),
        label: label.into(),
        children,
        lazy: false,
    }
}

fn leaf(id: &str, label: &str) -> Permission {
    group(id, label, Vec::new())
}

/// A group whose actions are asked for when it is first opened.
fn lazy(id: &str, label: &str) -> Permission {
    Permission {
        lazy: true,
        ..leaf(id, label)
    }
}

fn permissions(pt: bool) -> impl View {
    let tr = move |en: &'static str, br: &'static str| if pt { br } else { en };
    let devices = signal(vec![
        group(
            "zeus",
            "Zeus NG",
            vec![
                group(
                    "config",
                    tr("Configuration", "Configuração"),
                    vec![
                        leaf("read", tr("Read parameters", "Ler parâmetros")),
                        leaf("write", tr("Write parameters", "Alterar parâmetros")),
                    ],
                ),
                leaf("health", tr("Diagnostics", "Diagnóstico")),
                lazy("advanced", tr("Advanced settings", "Opções avançadas")),
            ],
        ),
        group(
            "odin",
            "Odin F40",
            vec![
                leaf("odin_read", tr("Read parameters", "Ler parâmetros")),
                leaf("odin_reset", tr("Reset", "Restaurar")),
            ],
        ),
    ]);
    let mut initial = CheckSet::default();
    initial.set("read".to_owned(), true);
    let checks = signal(initial);
    let expanded = signal(HashSet::from(["zeus".to_string(), "config".to_string()]));
    let selection = signal(Some("config".to_owned()));
    let query = signal(String::new());
    let selected_tab = signal(0);
    let saved = signal(String::new());
    let marked = move || checks.with(|set| set.checked().count());
    let save = action(tr("Save", "Salvar"))
        .shortcut(KeyChord::ctrl(Key::Char('s')))
        .run(move || {
            let n = marked();
            saved.set(if pt {
                format!("Itens marcados: {n}")
            } else {
                format!("Checked items: {n}")
            });
            selected_tab.set(1);
        });
    let search = tr("Search device or action", "Buscar dispositivo ou ação");
    let body = col![
        col![
            text(tr("Device permissions", "Permissões por dispositivo")).title(),
            text(tr(
                "Check a group to include all of its actions.",
                "Marque um grupo para incluir todas as suas ações."
            ))
            .description()
            .wrap(),
        ]
        .gap(2),
        text_input(query)
            .icon(SEARCH)
            .placeholder(search)
            .accessible_label(search),
        tree(devices, |device: &Permission| device.id.clone())
            .children(|d| &d.children)
            .label(|d| &d.label)
            .icon(|d| match d.id.as_str() {
                "zeus" | "odin" => Some(CHIP),
                "config" => Some(SLIDERS),
                "health" => Some(PULSE),
                "advanced" => Some(TERMINAL),
                _ => None,
            })
            .group_roots()
            .filter_text(query)
            .checked(checks)
            .expanded(expanded)
            .selected(selection)
            .accessible_label("Permissions")
            .lazy(
                |d| d.lazy,
                move |_, request| {
                    request.complete(vec![leaf(
                        "factory",
                        tr("Restore factory defaults", "Restaurar padrões"),
                    )]);
                }
            )
            .trailing(move |row| if row.branch {
                count(row.checked_count, row.leaf_count, pt).boxed()
            } else {
                ().boxed()
            })
            .flex(1),
    ]
    .padding(Insets::new(20.0, 20.0, 20.0, 16.0))
    .gap(16)
    .stretch()
    .flex(1);
    let footer = row![
        icon(DONE).accent(),
        text(move || match (pt, marked()) {
            (true, 1) => "1 item marcado".into(),
            (true, n) => format!("{n} itens marcados"),
            (false, 1) => "1 item checked".into(),
            (false, n) => format!("{n} items checked"),
        })
        .description(),
        spacer(),
        button(tr("Clear", "Limpar"))
            .quiet()
            .on_click(move || checks.update(CheckSet::clear)),
        button(save).primary().shortcut_hint("Ctrl S"),
    ]
    .gap(8)
    .align(Alignment::Center)
    .padding(Insets::new(20.0, 12.0, 20.0, 12.0));
    let content = col![body, hseparator().line_margin(0.0), footer].stretch();
    tabs(
        selected_tab,
        vec![
            tab(tr("Permissions", "Permissões"), content).icon(SHIELD),
            tab(
                tr("Summary", "Resumo"),
                col![
                    text(tr("Last save", "Última alteração")).heading(),
                    text(move || if saved.get().is_empty() {
                        tr("No changes saved", "Nenhuma alteração salva").to_string()
                    } else {
                        saved.get()
                    }),
                    button(tr("Back", "Voltar")).on_click(move || selected_tab.set(0))
                ]
                .gap(16)
                .padding(20),
            )
            .icon(SUMMARY),
        ],
    )
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn permissions_flow() {
    let mut ui = sagui::headless::TestApp::builder()
        .size(500, 520)
        .mount(|| permissions(true));
    ui.tree_item("Configuração").expect_mixed();
    ui.input("Buscar dispositivo ou ação").fill("parametros");
    ui.tree_item("Alterar parâmetros").expect_visible();
    ui.tree_item("Diagnóstico").expect_hidden();
    ui.input("Buscar dispositivo ou ação").fill("");
    ui.tree_item("Zeus NG").check();
    ui.tree_item("Opções avançadas").expand();
    ui.tree_item("Restaurar padrões").expect_checked();
    ui.tree_item("Odin F40").expect_unchecked();
    ui.button("Salvar").click();
    ui.tab("Resumo").expect_selected();
    ui.button("Voltar").click();
    ui.press_key(Key::Char('s'), Modifiers::CTRL);
    ui.tab("Resumo").expect_selected();
    ui.button("Voltar").click();
    ui.button("Limpar").click();
    ui.tree_item("Zeus NG").expect_unchecked();
    ui.expect_no_overflow();
}
