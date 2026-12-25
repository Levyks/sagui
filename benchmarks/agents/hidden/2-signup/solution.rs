use sagui::prelude::*;

pub fn view() -> impl View {
    let (email, password) = (signal(String::new()), signal(String::new()));
    let country = signal(None::<&'static str>);
    let terms = ValidatedSignal::new(false, |on: &bool| if *on { Ok(()) } else { Err("Accept the terms to continue") });
    let done = signal(false);
    switch(done, move |finished| {
        if *finished {
            return col![text(format!("Welcome, {}", email.get_untracked())).title()].padding(24).boxed();
        }
        form![
            text("Create your account").title(),
            text_input(email).label("Email").required().validate(|s| if s.contains('@') { Ok(()) } else { Err("Enter a valid email") }),
            password_input(password).label("Password").required().validate(|s| if s.chars().count() >= 8 { Ok(()) } else { Err("Use at least 8 characters") }),
            select_of(signal(vec!["Brazil", "Japan", "Portugal"])).field_label("Country").placeholder("Choose a country").required().selected(country),
            checkbox("I accept the terms", &terms),
            row![spacer(), submit_button("Create account")].fill_width(),
        ].on_submit(move || done.set(true)).padding(24).boxed()
    })
}
