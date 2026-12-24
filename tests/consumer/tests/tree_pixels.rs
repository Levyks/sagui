#![cfg(feature = "pixels")]
use sagui::{
    headless::TestApp,
    prelude::*,
    sw::{FontData, SoftwareRenderer},
};
use std::collections::HashSet;
#[test]
fn permission_states() {
    for (mode, t, scale) in [("light", Theme::indigo(), 1.), ("dark", Theme::indigo().dark(), 1.25)] {
        let font =
            FontData::from_bytes(include_bytes!("../fonts/Inter-Regular.ttf").to_vec()).unwrap();
        let mut ui = TestApp::builder()
            .size(360, 244)
            .theme(t)
            .scale(scale)
            .software(SoftwareRenderer::pinned(font))
            .mount(|| {
                let nodes = signal(vec![
                    TreeNode::group(
                        "zeus",
                        "Zeus NG",
                        vec![
                            TreeNode::leaf("read", "Read parameters"),
                            TreeNode::leaf("write", "Write parameters"),
                            TreeNode::leaf("lock", "Firmware update"),
                            TreeNode::lazy("busy", "Advanced settings"),
                        ],
                    ),
                    TreeNode::group(
                        "odin",
                        "Odin F40",
                        vec![TreeNode::leaf("logs", "Read logs")],
                    ),
                    TreeNode::leaf(
                        "long",
                        "Long label cropped at the edge of the scroll viewport",
                    ),
                    TreeNode::leaf("end", "End of list"),
                ]);
                col![
                    tree(nodes, |n| n.id.clone())
                        .children(|n| &n.children)
                        .label(|n| &n.label)
                        .disabled_if(|n| n.id == "lock")
                        .lazy(|n| n.lazy, |_, _| {})
                        .selected(signal(Some("read".to_string())))
                        .expanded(signal(HashSet::from([
                            "zeus".to_string(),
                            "busy".to_string()
                        ])))
                        .checkboxes()
                        .flex(1)
                ]
                .padding(10)
            });
        ui.tree_item("Read parameters").check();
        ui.tree_item("Zeus NG").expect_mixed();
        ui.press_key(Key::Tab, Modifiers::empty());
        let snapshot = |name: &str| {
            format!(
                "{}/snapshots/tree-{mode}-{name}.png",
                env!("CARGO_MANIFEST_DIR")
            )
        };
        ui.assert_snapshot(snapshot("focus"));
        ui.wheel_at(Point::new(180., 80.), 0., -2.);
        ui.assert_snapshot(snapshot("scrolled"));
    }
}
