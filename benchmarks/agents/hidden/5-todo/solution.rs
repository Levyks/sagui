use sagui::prelude::*;
use sagui::icons;

#[derive(Clone, PartialEq)]
struct Task { id: u32, name: String, done: bool }

pub fn view() -> impl View {
    let tasks = signal(Vec::<Task>::new());
    let next = signal(0u32);
    let draft = signal(String::new());
    let filter = signal("All");
    let add = move || {
        let name = draft.get_untracked().trim().to_owned();
        if !name.is_empty() {
            let id = next.get_untracked();
            next.set(id + 1);
            tasks.update(|t| t.push(Task { id, name, done: false }));
        }
        draft.set(String::new());
    };
    let shown = Memo::new(move || tasks.get().into_iter().filter(|t| match filter.get() { "Active" => !t.done, "Done" => t.done, _ => true }).collect::<Vec<_>>());
    let left = move || format!("{} left", tasks.with(|t| t.iter().filter(|t| !t.done).count()));
    let any_done = move || tasks.with(|t| t.iter().any(|t| t.done));
    col![
        text("To do").title(),
        row![text_input(draft).label("New task").on_submit(add).flex(1), button("Add").primary().on_click(add)].gap(8).align(Alignment::End).fill_width(),
        segmented(["All", "Active", "Done"], filter).label(|f| *f).accessible_label("Show"),
        stack![
            scroll(for_each_keyed(shown, |t| t.id, move |_, task| {
                let id = task.get_untracked().id;
                let name = task.get_untracked().name;
                let done = Binding::new(move || task.get().done, move |on| tasks.update(|t| if let Some(t) = t.iter_mut().find(|t| t.id == id) { t.done = on }));
                row![checkbox(name.clone(), done).flex(1), icon_button(icons::TRASH_2, format!("Delete {name}")).quiet().on_click(move || tasks.update(|t| t.retain(|t| t.id != id)))].gap(8).fill_width()
            })),
            show(move || shown.get().is_empty(), text("Nothing to do").muted()),
        ].flex(1),
        row![text(left).muted(), spacer(), button("Clear done").enabled(any_done).on_click(move || tasks.update(|t| t.retain(|t| !t.done)))].fill_width(),
    ].gap(12).padding(16)
}
