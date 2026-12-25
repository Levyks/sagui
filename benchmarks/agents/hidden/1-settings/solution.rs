use sagui::prelude::*;

#[derive(Clone, Copy, PartialEq)]
struct Settings { theme: &'static str, reduce: bool, email: bool, digest: u32 }

pub fn view() -> impl View {
    let first = Settings { theme: "System", reduce: false, email: true, digest: 8 };
    let (saved, now) = (signal(first), signal(first));
    let told = signal(false);
    let dirty = move || saved.get() != now.get();
    col![
        text("Settings").title(),
        scroll(col![
            text("Appearance").heading(),
            segmented(["System", "Light", "Dark"], now.slice(|s| &s.theme, |s| &mut s.theme)).label(|t| *t).accessible_label("Theme"),
            toggle_switch("Reduce motion", now.slice(|s| &s.reduce, |s| &mut s.reduce)),
            text("Notifications").heading(),
            toggle_switch("Email notifications", now.slice(|s| &s.email, |s| &mut s.email)),
            number_input(now.slice(|s| &s.digest, |s| &mut s.digest)).label("Digest every (hours)").range(1, 24).enabled(move || now.get().email),
        ].gap(12)).flex(1),
        row![
            show(move || told.get() && !dirty(), text("Saved").muted()),
            spacer(),
            button("Discard").enabled(dirty).on_click(move || now.set(saved.get())),
            button("Save").primary().enabled(dirty).on_click(move || { saved.set(now.get()); told.set(true) }),
        ].gap(8).fill_width(),
    ].gap(12).padding(20)
}
