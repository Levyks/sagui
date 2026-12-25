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

#[derive(Clone, PartialEq)]
struct Route(String);

impl RoutePath for Route {
    fn to_path(&self) -> String {
        self.0.clone()
    }

    fn from_path(path: &str) -> Option<Self> {
        Some(Self(path.into()))
    }
}

/// What the options added in 0.5.0 bring.
fn newer(items: RwSignal<Vec<Item>>, text: RwSignal<String>, router: Router<Route>) -> impl View {
    let at = scroll_handle();
    let remote_orders = remote(|_, reply: Reply<Item>| reply.page(Vec::new(), false));
    let fetched = load(|| async { Ok::<_, String>(1_u32) }).every(std::time::Duration::from_secs(5));
    let delete = task(|()| async { Ok::<_, String>(()) });
    if let Some(dispatcher) = ui_dispatcher() {
        let _ = dispatcher.batches(8, |_: Batch<u32>| {});
    }
    vstack((
        vstack((
            table(items, |i| i.id)
                .columns([Column::text("Name", |i: &Item| &i.name)])
                .scroll_handle(at)
                .follow_end(true)
                .activate_on_click()
                .on_activate(|_| {})
                .max_rows(3)
                .row_tone(|i| (i.id > 1).then_some(BadgeTone::Warning)),
            list(items, |i| i.id)
                .label(|i| &i.name)
                .scroll_handle(at)
                .follow_end(true),
            button("end").on_click(move || {
                let _ = at.unseen();
                at.scroll_to_bottom();
            }),
            label("a long label")
                .trimming(TextTrimming::MiddleEllipsis)
                .tooltip_when_cut(),
            code_box(text)
                .marks(vec![CodeMark::new(0..1, MarkTone::Error)])
                .quiet(),
            border(label("edges"))
                .border_widths((0.0, 0.0, 0.0, 1.0))
                .corner_radii((4.0, 4.0, 0.0, 0.0)),
            button("hold").on_click_with(|cx| cx.autoscroll_while_held()),
            command_palette()
                .results("Results", |_| [action("a")])
                .remote_results("Remote", remote_orders, |i: &Item| {
                    palette_item(action(i.name.clone()))
                })
                .group_limit(5),
        )),
        vstack((
            {
                let mut entries = vec![
                    nav_item("Home", label("home"))
                        .badge("1")
                        .badge_tone(BadgeTone::Danger),
                ];
                entries.extend(nav_section("Data", [nav_item("Queue", label("queue"))]));
                navigation_view(signal(0), entries)
                    .header(|_| label("header"))
                    .footer(|_| label("footer"))
                    .footer_items(vec![nav_item("Settings", label("settings"))])
            },
            fetched.view(|n| label(n.to_string())),
            button("delete").action(delete),
            router.view(move |route| label(route.0)),
            link("home", router, Route("/".into())),
            nav_routes(router, vec![nav_route(Route("/".into()), "Home")], |route| {
                label(route.0)
            }),
            info_bar("bar").on_close(|| {}),
            details().item(detail("name", "value").copyable()),
            status_dot("on").pulse(true),
            metric_card("name", "1").on_click(|| {}),
            master_detail(signal(false), label("list"), label("detail")),
        )),
    ))
}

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
    let router = router(Route("/".into()));
    let languages = sagui::system::languages();
    assert!(!languages.is_empty());
    let app = app
        .localization(sagui::localization::for_user([
            sagui::localization::packs::english(),
        ]))
        .font("Own", std::fs::read("own.ttf").unwrap_or_default())
        .spawner(|future| drop(std::thread::spawn(move || drop(future))))
        .routes(router, |path| Route(path.into()));
    app.touch_screen().run(move || {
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
            newer(items, text, router),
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
