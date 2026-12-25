use super::*;
use sagui_core::reactive::signal;
use sagui_core::system::{self, FilePicker, Notification, Permission, PickedFile, SystemError};
use sagui_widgets::{button, label, vstack};

#[test]
fn a_test_sees_what_was_opened_and_decides_what_is_picked() {
    let got = signal(String::from("nothing"));
    let mut app = TestHarness::new(vstack((
        button("Open").on_click(|| system::open_url("https://example.com").unwrap()),
        button("Pick").on_click(move || {
            system::pick_files(FilePicker::new().images(), move |files| {
                let names: Vec<_> = files.iter().map(PickedFile::name).collect();
                got.set(format!("{} picked {names:?}", files.len()));
            })
            .unwrap();
        }),
        label(move || got.get()),
    )));
    let system = app.system();
    app.button("Open").click();
    assert_eq!(system.opened(), ["https://example.com"]);

    system.pick(vec![PickedFile::from_bytes("a.png", "image/png", *b"x")]);
    app.button("Pick").click();
    app.run_tasks();
    assert_eq!(got.get(), "1 picked [\"a.png\"]");
    assert!(system.pickers()[0].images_only());

    // Nothing decided is a cancelled picker.
    app.button("Pick").click();
    app.run_tasks();
    assert_eq!(got.get(), "0 picked []");
}

#[test]
fn permissions_notifications_and_taps_are_played_through() {
    let tapped = signal(0);
    let mut app = TestHarness::builder().mount(move || {
        system::on_notification(move |id| tapped.set(id)).unwrap();
        label("")
    });
    let system = app.system();
    let asked = signal(None);
    system::request_permission(Permission::Notifications, move |state| {
        asked.set(Some(state));
    })
    .unwrap();
    assert_eq!(asked.get(), None);
    app.run_tasks();
    assert_eq!(asked.get(), Some(system::PermissionState::Granted));

    system::notify(Notification::new(3, "Hi").body("there")).unwrap();
    assert_eq!(system.notifications()[0].body, "there");
    system.tap_notification(3);
    app.run_tasks();
    assert_eq!(tapped.get(), 3);
    assert!(system.notifications().is_empty());

    system.fail_with(SystemError::Unsupported);
    assert_eq!(
        system::notify(Notification::new(4, "No")),
        Err(SystemError::Unsupported)
    );
}

#[test]
fn folders_and_paths_are_played_through() {
    let chosen = signal(None);
    let mut app = TestHarness::new(label(""));
    let system = app.system();
    system.pick_next_folder("/home/me/photos");
    system::pick_folder(move |folder| chosen.set(folder)).unwrap();
    assert_eq!(chosen.get(), None, "not from inside the call");
    app.run_tasks();
    assert_eq!(chosen.get(), Some("/home/me/photos".into()));
    system::pick_folder(move |folder| chosen.set(folder)).unwrap();
    app.run_tasks();
    assert_eq!(chosen.get(), None, "nothing set is a cancelled picker");

    system::open_path("report.pdf").unwrap();
    system::reveal_path("report.pdf").unwrap();
    assert_eq!(
        system.opened_paths(),
        [std::path::PathBuf::from("report.pdf")]
    );
    assert_eq!(system.revealed_paths(), system.opened_paths());
    assert!(matches!(system::open_path(""), Err(SystemError::Failed(_))));
    system.fail_with(SystemError::Unsupported);
    assert_eq!(system::reveal_path("a"), Err(SystemError::Unsupported));
}
