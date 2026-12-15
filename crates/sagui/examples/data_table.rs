//! A realistic data table: sortable/resizable GridView columns over a
//! signal-backed dataset, with selection, row mutation, and a detail pane —
//! the canonical pattern for data-heavy sagui applications.
//!
//! Run with: cargo run --example data_table

use sagui::prelude::*;

fn main() {
    App::new()
        .title("sagui — Data Table")
        .size(680.0, 520.0)
        .run(|| {
            // Rows are plain Vec<Vec<String>> inside a signal: replacing the
            // vector re-renders the grid, keyed reconciliation preserves what
            // it can. Click column headers to sort; drag dividers to resize.
            let rows = RwSignal::new(vec![
                vec![
                    "sagui-core".into(),
                    "Core".into(),
                    "14".into(),
                    "stable".into(),
                ],
                vec![
                    "sagui-widgets".into(),
                    "Widgets".into(),
                    "22".into(),
                    "stable".into(),
                ],
                vec![
                    "sagui-headless".into(),
                    "Testing".into(),
                    "27".into(),
                    "stable".into(),
                ],
                vec![
                    "sagui-winit".into(),
                    "Host".into(),
                    "2".into(),
                    "stable".into(),
                ],
                vec![
                    "sagui-sw".into(),
                    "Backend".into(),
                    "1".into(),
                    "stable".into(),
                ],
                vec![
                    "sagui-wgpu".into(),
                    "Backend".into(),
                    "3".into(),
                    "experimental".into(),
                ],
                vec![
                    "tiny-gdi".into(),
                    "Win32".into(),
                    "1".into(),
                    "stable".into(),
                ],
                vec![
                    "sagui-gdi".into(),
                    "Backend".into(),
                    "2".into(),
                    "stable".into(),
                ],
            ]);
            let selected = RwSignal::new(Some(0usize));
            let filter = RwSignal::new(String::new());

            let detail_rows = rows;
            let detail_selected = selected;

            hsplitter(
                RwSignal::new(0.62f64),
                vstack((
                    hstack((
                        label("Filter:").font_size(13.5),
                        text_box(filter)
                            .placeholder("Type to filter crate names…")
                            .width(220.0),
                        button("Add row").on_click(move |_| {
                            rows.update(|r| {
                                let n = r.len() + 1;
                                r.push(vec![
                                    format!("new-crate-{n}"),
                                    "Custom".into(),
                                    "0".into(),
                                    "experimental".into(),
                                ]);
                            });
                        }),
                    ))
                    .spacing(10.0)
                    .align(Alignment::Center),
                    grid_view(
                        vec![
                            GridColumn::new("Crate", 170.0),
                            GridColumn::new("Role", 100.0),
                            GridColumn::new("Files", 70.0),
                            GridColumn::new("Status", 110.0),
                        ],
                        detail_rows,
                        selected,
                    )
                    // The grid virtualizes rows: thousands of entries cost
                    // the same as dozens. Size it explicitly inside layouts
                    // that offer infinite height.
                    .size(430.0, 360.0),
                    label("Click a column header to sort · drag dividers to resize")
                        .font_size(12.0)
                        .muted(),
                ))
                .spacing(10.0)
                .padding(12.0),
                card(
                    vstack((
                        label("Selection").font_size(15.0).bold(),
                        // The detail pane derives entirely from signals — no
                        // event wiring beyond the selection itself.
                        label(move || match detail_selected.get() {
                            Some(i) => detail_rows
                                .get()
                                .get(i)
                                .map(|r| {
                                    format!(
                                        "Crate: {}\nRole: {}\nFiles: {}\nStatus: {}",
                                        r[0], r[1], r[2], r[3]
                                    )
                                })
                                .unwrap_or_else(|| "Row no longer exists".into()),
                            None => "Nothing selected".into(),
                        })
                        .font_size(13.0),
                        button("Remove selected").on_click(move |_| {
                            if let Some(i) = detail_selected.get() {
                                detail_rows.update(|r| {
                                    if i < r.len() {
                                        r.remove(i);
                                    }
                                });
                                detail_selected.set(None);
                            }
                        }),
                    ))
                    .spacing(10.0)
                    .padding(14.0),
                ),
            )
            .min_first(320.0)
            .min_second(180.0)
        });
}
