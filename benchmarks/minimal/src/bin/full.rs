//! The control for `minimal`: the same controls with every optional feature, so that
//! each symbol the check looks for is shown to exist when it should.

use sagui::prelude::*;
use std::collections::HashSet;

#[derive(Clone)]
struct Item {
    id: u32,
    name: String,
    children: Vec<Item>,
}

struct Content;

impl sagui::core::tree::NativeContent for Content {
    fn attach(
        &self,
        _: &dyn std::any::Any,
        _: sagui::core::tree::NativeEvents,
        _: &sagui::core::tree::NativePlacement,
    ) -> Result<Box<dyn sagui::core::tree::NativeView>, String> {
        Err("none".into())
    }
}

fn main() {
    let app = App::new()
        .app_id("dev.sagui.full")
        .remember_window()
        .single_instance(|_| {});
    app.touch_screen().run(|| {
        let items = signal(vec![Item {
            id: 1,
            name: "one".into(),
            children: Vec::new(),
        }]);
        let text = signal(String::new());
        let chosen = signal(None::<u32>);
        let many = signal(HashSet::<u32>::new());
        let picked = signal(Vec::<u32>::new());
        let open = signal(Some(1u32));
        let handle = text_handle();
        let link = tab_link::<u32, u32>(|_| {});
        let remote_items = remote(|_, reply: Reply<Item>| reply.page(Vec::new(), false));
        // Two stacks: one takes at most twelve views.
        vstack((
            vstack((
                label("label").tooltip("tip"),
                markup_text_block(vec![Run::new("link").link(|_| {})]),
                text_block("copy me").selectable(true),
                button("drag").draggable(|| 1u32),
                button("copy").on_click_with(|cx| {
                    cx.clipboard_set_files(&["a".into()]);
                }),
                label("drop").on_drop(|_: u32, _| {}),
                sagui::core::tree::native_view(Content).frame_height(20.0),
                text_box(text)
                    .suggestions(signal(vec!["a", "b"]))
                    .text_handle(handle)
                    .validate_async(|_, reply| reply.ok()),
                multi_line_text_box(text).text_handle(handle),
                vstack((
                    code_box(text).language(syntax::JSON),
                    code_box(text).language(syntax::XML),
                    code_box(text).language(syntax::RUST),
                )),
            )),
            vstack((
                list(items, |i| i.id)
                    .label(|i| &i.name)
                    .group_by(|i| i.name.clone())
                    .collapsible_groups()
                    .on_reorder(|_| {}),
                list(remote_items, |i: &Item| i.id).label(|i| &i.name),
                table(items, |i| i.id)
                    .columns([Column::text("Name", |i: &Item| &i.name)
                        .editor(|i| CellEditor::new(text_box(signal(i.name.clone()))))])
                    .configurable_columns()
                    .copyable()
                    .row_menu(|_| Vec::new())
                    .filter_text(text)
                    .on_reorder(|_| {}),
                tree(items, |i| i.id)
                    .label(|i| &i.name)
                    .children(|i| &i.children)
                    .selected_many(many)
                    .on_reorder(|_| {}),
                select(items, |i| i.id)
                    .label(|i| &i.name)
                    .selected(chosen)
                    .search(),
                select(items, |i| i.id)
                    .label(|i| &i.name)
                    .selected_many(picked),
                keyed_tabs(items, open, |i| i.id, |i| i.name.clone(), |_| label("page"))
                    .on_reorder(|_| {})
                    .linked(&link, 0),
                keyed_tabs(items, open, |i| i.id, |i| i.name.clone(), |_| label("page"))
                    .closable(true),
                hstack((label("a"), button("b"))).align_controls(),
                wrap_panel((label("a"), button("b"))).align_controls(),
                theme_scope_with(
                    |theme: Theme| theme.light(),
                    button_group((button("a"), button("b"))),
                ),
                vstack((
                    zoomable(
                        button("a").on_click(|| drop(system::open_url("https://example.com"))),
                    ),
                    button("b").on_click(|| {
                        let _ = system::share(system::Share::text("a"));
                        let _ = system::notify(system::Notification::new(1, "a"));
                        let _ = system::open_path("a.txt");
                        let _ = system::reveal_path("a.txt");
                    }),
                )),
            )),
        ))
    });
}
