//! Run with cargo run -p sagui --example permissions.
use sagui::prelude::*;
use std::collections::HashSet;

#[cfg(feature = "sw")]
mod support;
fn main() {
    #[cfg(feature = "sw")]
    if support::capture_if_requested(500., 460., permissions) {
        return;
    }
    App::new()
        .title("Device permissions")
        .size(500, 460)
        .run(permissions);
}
fn permissions() -> impl View {
    let devices = signal(vec![
        TreeNode::group(
            "zeus",
            "Zeus NG",
            vec![
                TreeNode::group(
                    "config",
                    "Configuration",
                    vec![
                        TreeNode::leaf("read", "Read parameters"),
                        TreeNode::leaf("write", "Write parameters"),
                    ],
                ),
                TreeNode::leaf("health", "Diagnostics"),
                TreeNode::lazy("advanced", "Advanced settings"),
            ],
        ),
        TreeNode::group(
            "odin",
            "Odin F40",
            vec![
                TreeNode::leaf("odin_read", "Read parameters"),
                TreeNode::leaf("odin_reset", "Reset"),
            ],
        ),
    ]);
    let mut initial = CheckSet::default();
    initial.set("read".to_owned(), true);
    let checks = signal(initial);
    let expanded = signal(HashSet::from(["zeus".to_string(), "config".to_string()]));
    let selection = signal(Some("config".to_owned()));
    col![
        text("Device permissions").title(),
        text("Check a group to include all of its actions.").wrap(),
        tree(devices, |device| device.id.clone())
            .children(|d| &d.children)
            .label(|d| &d.label)
            .checked(checks)
            .expanded(expanded)
            .selected(selection)
            .lazy(
                |d| d.lazy,
                |_, request| {
                    request.complete(vec![TreeNode::leaf("factory", "Restore factory defaults")]);
                }
            )
            .row(|row| row![
                text(row.label).font_size(14),
                spacer(),
                text(if row.branch { "Group" } else { "" }).caption()
            ]
            .align(Alignment::Center)
            .padding((2., 0., 14., 0.)))
            .flex(1),
        row![
            text(move || match checks.with(|set| set.checked().count()) {
                1 => "1 item checked".to_owned(),
                n => format!("{n} items checked"),
            }),
            spacer(),
            button("Clear checks").on_click(move || checks.update(CheckSet::clear))
        ]
        .align(Alignment::Center)
        .fill_width()
    ]
    .padding(20)
    .gap(12)
}
