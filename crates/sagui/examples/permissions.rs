//! Run with cargo run -p sagui --example permissions.
use sagui::core::{
    geometry::{Point, RoundedRect},
    render::Icon,
};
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
    0, 40, 60, 1, 200, 60, 0, 40, 120, 1, 200, 120, 0, 40, 180, 1, 200, 180, 0, 150, 40, 1, 150,
    80, 0, 90, 100, 1, 90, 140, 0, 130, 160, 1, 130, 200,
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

/// "1 de 4", on a pill once something is checked.
// PILL: replace with the badge widget when it lands.
fn count(checked: usize, total: usize, pt: bool) -> impl View {
    let text = format!("{checked} {} {total}", if pt { "de" } else { "of" });
    let width = text.chars().count() as f64 * 6. + 16.;
    custom_paint(width, 18., move |cx, b| {
        let theme = *cx.theme();
        let ink = if checked > 0 {
            cx.fill_rounded_rect(
                RoundedRect::from_rect(b, b.height() / 2.),
                theme.colors.pill,
            );
            theme.colors.on_pill
        } else {
            theme.colors.muted
        };
        let style = theme.typography.caption;
        let y = b.center().y - f64::from(style.line_height) / 2.;
        cx.draw_text(
            text.clone(),
            Point::new(b.x0 + 8., y),
            f64::from(style.size),
            ink,
        );
    })
}

fn permissions(pt: bool) -> impl View {
    let tr = move |en: &'static str, br: &'static str| if pt { br } else { en };
    let devices = signal(vec![
        TreeNode::group(
            "zeus",
            "Zeus NG",
            vec![
                TreeNode::group(
                    "config",
                    tr("Configuration", "Configuração"),
                    vec![
                        TreeNode::leaf("read", tr("Read parameters", "Ler parâmetros")),
                        TreeNode::leaf("write", tr("Write parameters", "Alterar parâmetros")),
                    ],
                ),
                TreeNode::leaf("health", tr("Diagnostics", "Diagnóstico")),
                TreeNode::lazy("advanced", tr("Advanced settings", "Opções avançadas")),
            ],
        ),
        TreeNode::group(
            "odin",
            "Odin F40",
            vec![
                TreeNode::leaf("odin_read", tr("Read parameters", "Ler parâmetros")),
                TreeNode::leaf("odin_reset", tr("Reset", "Restaurar")),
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
    let content = col![
        col![
            text(tr("Device permissions", "Permissões por dispositivo")).title(),
            text(tr(
                "Check a group to include all of its actions.",
                "Marque um grupo para incluir todas as suas ações."
            ))
            .muted()
            .wrap(),
        ]
        .gap(2),
        // SEARCH ICON: add a leading icon once inputs take one.
        text_input(query)
            .placeholder(tr("Search device or action", "Buscar dispositivo ou ação"))
            .accessible_label(tr("Search device or action", "Buscar dispositivo ou ação")),
        tree(devices, |device| device.id.clone())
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
            .lazy(
                |d| d.lazy,
                move |_, request| {
                    request.complete(vec![TreeNode::leaf(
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
        row![
            icon(DONE).muted(),
            text(move || match (pt, marked()) {
                (true, 1) => "1 item marcado".into(),
                (true, n) => format!("{n} itens marcados"),
                (false, 1) => "1 item checked".into(),
                (false, n) => format!("{n} items checked"),
            })
            .muted(),
            spacer(),
            button(tr("Clear", "Limpar"))
                .quiet()
                .on_click(move || checks.update(CheckSet::clear)),
            button(tr("Save", "Salvar")).primary().on_click(move || {
                let n = marked();
                saved.set(if pt {
                    format!("Itens marcados: {n}")
                } else {
                    format!("Checked items: {n}")
                });
                selected_tab.set(1);
            }),
        ]
        .gap(8)
        .align(Alignment::Center)
        .fill_width()
    ]
    .padding(20)
    .gap(16);
    tabs(
        selected_tab,
        vec![
            tab(tr("Permissions", "Permissões"), content),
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
                .gap(14)
                .padding(20),
            ),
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
    ui.button("Limpar").click();
    ui.tree_item("Zeus NG").expect_unchecked();
    ui.expect_no_overflow();
}
