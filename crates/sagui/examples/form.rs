//! Run with cargo run -p sagui --example form.
use sagui::core::render::Icon;
use sagui::prelude::*;

// Two icons on the 24 unit grid, in tenths. `sagui::icons` has a full set
// behind the `icons` feature.
const USER: Icon = Icon::from_data(&[
    16, 190, 210, 17, 190, 190, 35, 190, 168, 172, 150, 150, 150, 33, 90, 150, 19, 68, 150, 50,
    168, 50, 190, 17, 50, 210, 16, 160, 70, 35, 160, 92, 142, 110, 120, 110, 19, 98, 110, 80, 92,
    80, 70, 35, 80, 48, 98, 30, 120, 30, 19, 142, 30, 160, 48, 160, 70, 4,
]);
const MAIL: Icon = Icon::from_data(&[
    16, 220, 70, 1, 130, 127, 3, 124, 131, 116, 131, 110, 127, 17, 20, 70, 32, 40, 40, 33, 200, 40,
    19, 211, 40, 220, 49, 220, 60, 17, 220, 180, 35, 220, 191, 211, 200, 200, 200, 33, 40, 200, 19,
    29, 200, 20, 191, 20, 180, 17, 20, 60, 35, 20, 49, 29, 40, 40, 40, 4,
]);

#[cfg(feature = "sw")]
mod support;

#[derive(Clone, PartialEq)]
struct Member {
    name: String,
    email: String,
    team_size: f64,
    newsletter: bool,
}

fn main() {
    let status = signal("Complete the required fields to add a member.".to_owned());
    let unsaved = signal(false);
    #[cfg(feature = "sw")]
    if support::capture_if_requested(460., 520., || build(status, unsaved)) {
        return;
    }
    App::new()
        .title("Team settings")
        .size(460, 520)
        .on_closing(move || {
            if unsaved.get() {
                status.set("Submit or discard your changes before closing.".to_owned());
                return false;
            }
            true
        })
        .run(move || build(status, unsaved));
}

fn build(status: Signal<String>, unsaved: Signal<bool>) -> impl View {
    let member = signal(Member {
        name: String::new(),
        email: String::new(),
        team_size: 1.,
        newsletter: true,
    });
    let role = signal(Some("Engineer"));
    let date = signal(SimpleDate::new(2026, 3, 1));
    let snapshot = move || (member.get(), role.get(), date.get());
    let saved = signal(snapshot());
    Effect::new(move || {
        unsaved.set_if_changed(snapshot() != saved.get());
    });

    let discard = action("Discard").enabled(unsaved).run(move || {
        let (old, old_role, old_date) = saved.get();
        member.set(old);
        role.set(old_role);
        date.set(old_date);
        status.set("Changes discarded.".into());
    });
    let fields = col![
        // The description under the title also reports what happened.
        col![
            text("New team member").title(),
            text(status).description().wrap()
        ]
        .gap(2),
        text_input(field!(member.name))
            .label("Name")
            .required()
            .icon(USER)
            .placeholder("Full name"),
        text_input(field!(member.email))
            .label("Email")
            .required()
            .icon(MAIL)
            .placeholder("name@example.com")
            .validate(|s| match s.split_once('@') {
                Some((name, domain)) if !name.is_empty() && domain.contains('.') => Ok(()),
                _ => Err("Enter a work email address."),
            }),
        select(signal(vec!["Engineer", "Designer", "Manager"]), |s| *s)
            .label(|s| s)
            .field_label("Role")
            .selected(role),
        row![
            number_input(field!(member.team_size))
                .range(1, 50)
                .label("Team size")
                .flex(1),
            date_picker(date).label("Start date").flex(1),
        ]
        .gap(12),
        projects(),
        checkbox(
            "Subscribe to the team newsletter",
            field!(member.newsletter)
        ),
    ]
    .gap(16)
    .padding(20);
    form![
        scroll_viewer(fields).flex(1),
        hseparator().line_margin(0.0),
        row![spacer(), button(discard), submit_button("Submit")]
            .gap(8)
            .padding(Insets::new(20.0, 12.0, 20.0, 12.0)),
    ]
    .gap(0)
    .on_submit(move || {
        saved.set(snapshot());
        status.set(format!("Added {} to the team.", field!(member.name).get()));
    })
}

/// Fields of different heights with a button beside their boxes, not beside their
/// labels or errors.
fn projects() -> impl View {
    let added = signal(Vec::<String>::new());
    let name = signal(String::new());
    let hours = signal(8u32);
    let from = signal(SimpleDate::new(2026, 3, 1));
    let named = move || name.with(|n| !n.trim().is_empty());
    let add = move || {
        if named() {
            added.update(|all| all.push(name.get().trim().to_owned()));
            name.set(String::new());
        }
    };
    col![
        row![
            text_input(name).label("Project").on_submit(add).flex(1),
            number_input(hours).label("Hours").range(1, 40).width(100),
            date_picker(from).label("From").width(140),
            button("Add").enabled(named).on_click(add),
        ]
        .gap(8)
        .align_controls(),
        show(
            move || added.with(|all| !all.is_empty()),
            text(move || added.with(|all| all.join(", ")))
                .description()
                .wrap(),
        ),
    ]
    .gap(4)
    .stretch()
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn projects_are_added_from_their_row() {
    let mut ui = sagui::headless::TestApp::builder()
        .size(460, 520)
        .mount(projects);
    ui.button("Add").expect_disabled();
    ui.input("Project").fill("Lamp");
    ui.button("Add").click();
    ui.expect_text("Lamp");
    ui.input("Project").expect_value("");
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn guarded_submit_and_discard() {
    let unsaved = signal(false);
    let mut ui = sagui::headless::TestApp::builder()
        .size(460, 520)
        .mount(|| build(signal(String::new()), unsaved));
    ui.button("Submit").click();
    ui.input("Name").expect_focused();
    ui.expect_no_overflow();
    ui.input("Name").fill("Ada");
    ui.input("Email").fill("ada@example.com");
    assert!(unsaved.get());
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.expect_text("Added Ada to the team.");
    assert!(!unsaved.get());
    ui.input("Name").fill("Changed");
    ui.button("Discard").click();
    ui.input("Name").expect_value("Ada");
    ui.button("Discard").expect_disabled();
    ui.expect_no_overflow();
}
