//! A keyed table over a borrowed domain model. Sort and filter without copying rows.
//! Run with `cargo run -p sagui --example data_table`.

use sagui::prelude::*;

#[cfg(feature = "sw")]
mod support;

fn main() {
    #[cfg(feature = "sw")]
    if support::capture_if_requested(680.0, 520.0, build) {
        return;
    }
    App::new()
        .title("Workspace crates")
        .size(680, 520)
        .run(build);
}

// A UI row can borrow data from the model even if the model is not Clone.
struct Package {
    id: u32,
    name: String,
    role: &'static str,
    files: u32,
    status: &'static str,
}

fn build() -> impl View {
    let rows = signal(
        [
            ("sagui-core", "Core", 14, "Stable"),
            ("sagui-widgets", "Widgets", 22, "Stable"),
            ("sagui-headless", "Testing", 27, "Stable"),
            ("sagui-winit", "Host", 2, "Stable"),
            ("sagui-sw", "Backend", 1, "Stable"),
            ("sagui-wgpu", "Backend", 3, "Preview"),
            ("tiny-gdi", "Win32", 1, "Stable"),
            ("sagui-gdi", "Backend", 2, "Stable"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (name, role, files, status))| Package {
            id: i as u32,
            name: name.into(),
            role,
            files,
            status,
        })
        .collect::<Vec<_>>(),
    );
    let selected = signal(Some(0u32));
    let search = signal(String::new());
    let query = Memo::new(move || search.with(|s| s.trim().to_lowercase()));
    let mut next_id = rows.with(|items| items.len()) as u32;
    let add = move || {
        let id = next_id;
        next_id += 1;
        rows.update(|items| {
            items.push(Package {
                id,
                name: format!("crate-{}", id + 1),
                role: "Custom",
                files: 0,
                status: "Preview",
            })
        });
        search.set(String::new());
        selected.set(Some(id));
    };

    let details = move || {
        let Some(key) = selected.get() else {
            return "No crate selected".to_owned();
        };
        rows.with(|rows| {
            rows.iter()
                .find(|row| row.id == key)
                .map(|row| {
                    format!(
                        "{}\n{}\n{} files\n{}",
                        row.name, row.role, row.files, row.status
                    )
                })
                .unwrap_or_default()
        })
    };
    let remove = move || {
        if let Some(id) = selected.get() {
            rows.update(|items| items.retain(|row| row.id != id));
            // Removing the selected key clears the selection automatically.
        }
    };

    hsplitter(
        signal(0.64),
        col![
            text("Workspace crates").heading(),
            row![
                text_input(search)
                    .accessible_label("Filter crates")
                    .placeholder("Filter by crate name")
                    .clearable(true)
                    .flex(1),
                button("Add row").primary().on_click(add),
            ]
            .gap(8)
            .align(Alignment::Center)
            .fill_width(),
            table(rows, |row| row.id)
                .columns([
                    Column::text("Crate", |row: &Package| &row.name).flex(2),
                    Column::text("Role", |row: &Package| row.role).width(86),
                    Column::number("Files", |row: &Package| row.files)
                        .width(72)
                        .footer(|rows| rows.map(|row| row.files).sum::<u32>().to_string()),
                    Column::text("Status", |row: &Package| row.status).width(80),
                ])
                .selected(selected)
                .accessible_label("Crates")
                .row_menu(move |row: &Package| {
                    let id = row.id;
                    vec![MenuItem::action("Remove", move |_| {
                        rows.update(|items| items.retain(|row| row.id != id));
                    })]
                })
                .configurable_columns()
                .copy_headers()
                .filter(
                    move |row| query.with(|q| q.is_empty() || row.name.to_lowercase().contains(q))
                )
                .flex(1),
            text("Click a heading to sort, drag it to move it. Right click a row for actions.")
                .caption()
                .wrap(),
        ]
        .gap(12)
        .padding(16),
        col![
            text("Selection").heading(),
            text(details).wrap(),
            button("Remove selected")
                .danger()
                .enabled(move || selected.get().is_some())
                .on_click(remove),
        ]
        .gap(12)
        .padding(16),
    )
    .min_first(360.)
    .min_second(180.)
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn filter_sort_add_and_remove() {
    use sagui::{core::accesskit::Role, headless::TestApp};
    let mut ui = TestApp::builder().size(680, 520).mount(build);
    ui.row("sagui-wgpu").select();
    ui.by_role(Role::ColumnHeader).name("Files").click();
    ui.row("sagui-wgpu").expect_selected();
    ui.input("Filter crates").fill("gdi");
    ui.row("sagui-wgpu").expect_hidden();
    ui.by_role(Role::Row).expect_count(2);
    ui.input("Filter crates").fill("");
    ui.row("sagui-wgpu").expect_selected();
    ui.button("Add row").click();
    ui.row("crate-9").expect_selected();
    ui.button("Remove selected").click();
    ui.row("crate-9").expect_hidden();
    ui.button("Remove selected").expect_disabled();
    ui.expect_no_overflow();
    ui.assert_accessible();
}
