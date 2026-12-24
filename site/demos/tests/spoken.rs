//! The site shows `spoken.txt`. This keeps it equal to what the example reports
//! to a screen reader. Run with `UPDATE_SPOKEN=1` to write it again.
use sagui::headless::TestApp;
use sagui_site_demos::demos::split_bill;

#[test]
fn the_site_shows_what_is_spoken() {
    let ui = TestApp::builder().size(420, 270).mount(split_bill::view);
    let told: String = ui
        .semantics()
        .iter()
        .map(|node| {
            let node = &node.node;
            let (name, value) = (node.label().unwrap_or(""), node.value().unwrap_or(""));
            format!("{:?}|{name}|{value}\n", node.role())
        })
        .collect();
    if std::env::var_os("UPDATE_SPOKEN").is_some() {
        std::fs::write("spoken.txt", &told).unwrap();
    }
    assert_eq!(std::fs::read_to_string("spoken.txt").unwrap().replace('\r', ""), told);
}
