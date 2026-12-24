//! Run with cargo run -p sagui --example form.
use sagui::prelude::*;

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
    if support::capture_if_requested(460., 530., || build(status, unsaved)) {
        return;
    }
    App::new()
        .title("Team settings")
        .size(460, 530)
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
    form![
        text("New team member").title(),
        text_input(field!(member.name))
            .label("Name")
            .required()
            .placeholder("Full name"),
        text_input(field!(member.email))
            .label("Email")
            .required()
            .placeholder("name@example.com")
            .validate(|s| match s.split_once('@') {
                Some((name, domain)) if !name.is_empty() && domain.contains('.') => Ok(()),
                _ => Err("Enter a work email address.".into()),
            }),
        field(
            "Role",
            select(signal(vec!["Engineer", "Designer", "Manager"]), |s| *s)
                .label(|s| s)
                .selected(role)
        ),
        row![
            number_input(field!(member.team_size))
                .range(1, 50)
                .label("Team size")
                .flex(1),
            field("Start date", date_picker(date)).flex(1),
        ]
        .gap(12),
        checkbox(
            "Subscribe to the team newsletter",
            field!(member.newsletter)
        ),
        row![spacer(), button(discard), submit_button("Submit")]
            .gap(8)
            .fill_width(),
        text(status).caption().wrap(),
    ]
    .gap(12)
    .on_submit(move || {
        saved.set(snapshot());
        status.set(format!("Added {} to the team.", field!(member.name).get()));
    })
    .margin(20)
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn guarded_submit_and_discard() {
    let unsaved = signal(false);
    let mut ui = sagui::headless::TestApp::builder()
        .size(460, 530)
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
