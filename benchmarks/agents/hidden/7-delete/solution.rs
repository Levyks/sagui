use sagui::prelude::*;

pub fn view() -> impl View {
    let projects = signal(vec!["Atlas", "Borealis", "Comet", "Delta"]);
    let selected = signal(None::<&'static str>);
    let asking = signal(false);
    let notes = toasts();
    let name = move || selected.get().unwrap_or_default();
    let remove = move || {
        asking.set(false);
        let Some(name) = selected.get_untracked() else { return };
        let Some(at) = projects.with(|p| p.iter().position(|p| *p == name)) else { return };
        projects.update(|p| { p.remove(at); });
        notes.show(format!("{name} deleted")).action("Undo", move || projects.update(|p| { let at = at.min(p.len()); p.insert(at, name) }));
    };
    toast_host(notes, col![
        row![text("Projects").title(), spacer(), button("Delete").danger().enabled(move || selected.get().is_some()).on_click(move || asking.set(true))].fill_width(),
        list(projects, |p| *p).label(|p| *p).selected(selected).empty(|| text("No projects")).flex(1),
        dialog(asking, move || col![
            text(move || format!("{} will be removed for good.", name())).wrap(),
            row![spacer(), button("Cancel").on_click(move || asking.set(false)), button("Delete project").danger().on_click(remove)].gap(8).fill_width(),
        ].gap(16)).title("Delete project?"),
    ].gap(12).padding(20))
}
