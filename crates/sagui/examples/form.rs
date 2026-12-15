//! A realistic data-entry form: validated inputs, grid layout, and
//! submit/cancel semantics — the most common desktop application shape.
//!
//! Run with: cargo run --example form

use sagui::prelude::*;

fn main() {
    App::new()
        .title("sagui — Form Example")
        .size(460.0, 420.0)
        .run(|| {
            // ValidatedSignal pairs a value with a validation function.
            // The error is itself a signal, so visuals update automatically.
            let name = ValidatedSignal::new(String::new(), |value: &String| {
                if value.trim().len() >= 3 {
                    Ok(())
                } else {
                    Err("Name needs at least 3 characters".to_owned())
                }
            });
            let email = ValidatedSignal::new(String::new(), |value: &String| {
                if value.contains('@') && value.contains('.') {
                    Ok(())
                } else {
                    Err("Enter a valid email address".to_owned())
                }
            });
            let role = RwSignal::new(0usize);
            let team_size = RwSignal::new(1.0f64);
            let start_date = RwSignal::new(SimpleDate::new(2026, 3, 1));
            let newsletter = RwSignal::new(true);
            let status = RwSignal::new("Fill in the form and press Submit".to_owned());
            // ValidatedSignal itself is not Copy, but its inner signals are —
            // extract them once so multiple closures can share the handles.
            let name_value = name.signal();
            let name_error = name.error_signal();
            let email_value = email.signal();
            let email_error = email.error_signal();

            vstack((
                label("New team member").font_size(20.0).bold(),
                // A two-column grid keeps labels and inputs aligned.
                form_row(
                    "Name",
                    text_box(name.signal())
                        .placeholder("Full name")
                        .validation_error(name.error_signal()),
                ),
                form_row(
                    "Email",
                    text_box(email.signal())
                        .placeholder("name@example.com")
                        .validation_error(email.error_signal()),
                ),
                form_row(
                    "Role",
                    combo_box(
                        role,
                        vec!["Engineer".into(), "Designer".into(), "Manager".into()],
                    ),
                ),
                form_row("Team size", numeric_up_down(team_size).range(1.0, 50.0)),
                form_row("Start date", date_picker(start_date)),
                checkbox("Subscribe to the team newsletter", newsletter),
                hstack((
                    button("Submit").on_click(move |_| {
                        let valid = name_error.get().is_none()
                            && email_error.get().is_none()
                            && !name_value.get().is_empty()
                            && !email_value.get().is_empty();
                        if valid {
                            status.set(format!(
                                "Submitted: {} ({})",
                                name_value.get(),
                                email_value.get()
                            ));
                        } else {
                            status.set("Fix the validation errors first".to_owned());
                        }
                    }),
                    button("Clear").on_click(move |_| {
                        name_value.set(String::new());
                        email_value.set(String::new());
                        status.set("Form cleared".to_owned());
                    }),
                ))
                .spacing(10.0),
                // Tracked closures re-evaluate on any signal read — the status
                // line updates without any explicit wiring.
                label(move || status.get()).font_size(12.5).muted(),
            ))
            .spacing(14.0)
            .padding(20.0)
        });
}

/// Composable custom views are plain functions — the equivalent of MewUI
/// UserControls. This one keeps form labels aligned at a fixed minimum width.
fn form_row(text: &'static str, input: impl View) -> impl View {
    hstack((label(text).min_size(90.0, 0.0), input))
        .spacing(10.0)
        .align(Alignment::Center)
}
