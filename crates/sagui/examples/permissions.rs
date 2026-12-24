//! Run with cargo run -p sagui --example permissions.
use sagui::prelude::*;
use std::collections::HashSet;

#[cfg(feature = "sw")]
mod support;
fn main() {
    let pt = std::env::args().any(|a| a == "--pt");
    #[cfg(feature = "sw")]
    if support::capture_if_requested(500., 490., || permissions(pt)) {
        return;
    }
    App::new()
        .title(if pt {
            "Permissões"
        } else {
            "Device permissions"
        })
        .size(500, 490)
        .run(move || permissions(pt));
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
    let selected_tab = signal(0);
    let saved = signal(String::new());
    let content = col![
        text(tr("Device permissions", "Permissões por dispositivo")).title(),
        text(tr(
            "Check a group to include all of its actions.",
            "Marque um grupo para incluir todas as suas ações."
        ))
        .wrap(),
        tree(devices, |device| device.id.clone())
            .children(|d| &d.children)
            .label(|d| &d.label)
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
            .row(move |row| row![
                text(row.label).font_size(14),
                spacer(),
                text(if row.branch { tr("Group", "Grupo") } else { "" })
                    .caption()
                    .muted()
            ]
            .align(Alignment::Center)
            .padding((2., 0., 14., 0.)))
            .flex(1),
        row![
            button(tr("Save", "Salvar")).primary().on_click(move || {
                let n = checks.with(|c| c.checked().count());
                saved.set(if pt {
                    format!("Itens marcados: {n}")
                } else {
                    format!("Checked items: {n}")
                });
                selected_tab.set(1);
            }),
            button(tr("Clear checks", "Limpar"))
                .quiet()
                .on_click(move || checks.update(CheckSet::clear)),
            spacer(),
            text(
                move || match (pt, checks.with(|set| set.checked().count())) {
                    (true, 1) => "1 item marcado".into(),
                    (true, n) => format!("{n} itens marcados"),
                    (false, 1) => "1 item checked".into(),
                    (false, n) => format!("{n} items checked"),
                }
            )
            .muted()
        ]
        .align(Alignment::Center)
        .fill_width()
    ]
    .padding(20)
    .gap(12);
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
        .size(500, 490)
        .mount(|| permissions(true));
    ui.tree_item("Configuração").expect_mixed();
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
