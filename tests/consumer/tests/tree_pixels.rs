#![cfg(feature = "pixels")]
use sagui::{
    headless::TestApp,
    prelude::*,
    sw::{FontData, SoftwareRenderer},
};
use std::collections::HashSet;

struct Node {
    id: &'static str,
    label: &'static str,
    children: Vec<Node>,
    lazy: bool,
}

fn group(id: &'static str, label: &'static str, children: Vec<Node>) -> Node {
    Node {
        id,
        label,
        children,
        lazy: false,
    }
}

fn leaf(id: &'static str, label: &'static str) -> Node {
    group(id, label, Vec::new())
}

fn lazy(id: &'static str, label: &'static str) -> Node {
    Node {
        lazy: true,
        ..leaf(id, label)
    }
}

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
                    group(
                        "zeus",
                        "Zeus NG",
                        vec![
                            leaf("read", "Read parameters"),
                            leaf("write", "Write parameters"),
                            leaf("lock", "Firmware update"),
                            lazy("busy", "Advanced settings"),
                        ],
                    ),
                    group(
                        "odin",
                        "Odin F40",
                        vec![leaf("logs", "Read logs")],
                    ),
                    leaf(
                        "long",
                        "Long label cropped at the edge of the scroll viewport",
                    ),
                    leaf("end", "End of list"),
                ]);
                col![
                    tree(nodes, |n: &Node| n.id.to_owned())
                        .children(|n| &n.children)
                        .label(|n| n.label)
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
