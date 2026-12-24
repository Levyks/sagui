use super::*;
use sagui_core::{reactive::signal, style::Theme};
use sagui_widgets::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[test]
fn first_frame_uses_configuration_and_semantics_are_logical() {
    let mut ui = TestApp::builder()
        .size(320, 160)
        .scale(1.25)
        .theme(Theme::indigo().dark())
        .clipboard("initial")
        .mount(|| button("Start"));
    assert_eq!(ui.frames_rendered(), 1);
    assert_eq!(ui.renderer.last_size, (400, 200));
    assert_eq!(
        ui.renderer.last_clear,
        Some(Theme::indigo().dark().colors.window)
    );
    assert_eq!(ui.clipboard_text().as_deref(), Some("initial"));
    assert_eq!(ui.button("Start").bounds().width(), 320.);
    assert_eq!(
        ui.accessibility_tree().nodes[0].1.bounds().unwrap().width(),
        400.
    );
}

#[test]
fn live_queries_and_real_input() {
    let name = signal(String::new());
    let done = signal(false);
    let mut ui = TestApp::builder().mount(|| {
        vstack((
            text_box(name).accessible_label("Name"),
            checkbox("Ready", signal(false)),
            button("Save")
                .disabled(move || name.get().is_empty())
                .on_click(move || done.set(true)),
            show(done, label("Saved")),
        ))
    });
    ui.button("Save").expect_disabled();
    assert!(catch_unwind(AssertUnwindSafe(|| ui.button("Save").click())).is_err());
    ui.input("Name").fill("Ada");
    ui.input("Name").expect_value("Ada");
    ui.checkbox("Ready").check();
    ui.checkbox("Ready").expect_checked();
    ui.button("Save").click();
    ui.run_until_idle();
    ui.expect_text("Saved");
    ui.expect_no_overflow();
    ui.assert_accessible();
}

#[test]
fn ambiguous_covered_and_clipped_controls_are_rejected() {
    let mut ui = TestHarness::new(layers((
        vstack((button("Save"),)).test_id("panel"),
        button("Save"),
    )));
    ui.by_role(sagui_core::accesskit::Role::Button)
        .expect_count(2);
    assert!(catch_unwind(AssertUnwindSafe(|| ui.button("Save").click())).is_err());
    assert!(
        catch_unwind(AssertUnwindSafe(|| ui
            .by_test_id("panel")
            .button("Save")
            .click()))
        .is_err()
    );
    let mut ui = TestHarness::new(scroll_viewer(vstack((
        label("A").frame_height(400),
        button("Gone"),
    ))));
    ui.button("Gone").expect_hidden();
    assert!(catch_unwind(AssertUnwindSafe(|| ui.button("Gone").click())).is_err());
}

#[test]
fn tabs_are_individually_addressable() {
    let active = signal(0);
    let mut ui = TestHarness::new(tab_control(
        active,
        vec![
            tab_item("A", label("First")),
            tab_item("B", label("Second")),
        ],
    ));
    ui.tab("B").select();
    ui.expect_text("Second");
    ui.by_text("First").expect_hidden();
    ui.tab("A").perform(sagui_core::accesskit::Action::Click);
    ui.tab("A").expect_selected();
}

#[test]
fn spinning_owner_has_a_deadline_but_collapsed_one_sleeps() {
    let visible = signal(true);
    let mut ui = TestHarness::new(show(visible, progress_ring()));
    assert!(
        catch_unwind(AssertUnwindSafe(
            || ui.run_until_idle_for(Duration::from_millis(32))
        ))
        .is_err()
    );
    visible.set(false);
    ui.run_until_idle();
}

#[cfg(feature = "pixels")]
#[test]
fn software_baselines_and_diff_artifacts() {
    let path = std::env::temp_dir().join(format!("sagui-{}-frame.png", std::process::id()));
    let mut ui = TestApp::builder()
        .size(320, 160)
        .scale(1.25)
        .software(sagui_sw::SoftwareRenderer::new(None))
        .mount(|| button("Go"));
    assert_eq!((ui.pixmap().width(), ui.pixmap().height()), (400, 200));
    ui.save_png(&path).unwrap();
    ui.assert_snapshot(&path);
    if std::env::var("SAGUI_UPDATE_SNAPSHOTS").as_deref() != Ok("1") {
        ui.set_theme(Theme::indigo().dark());
        assert!(catch_unwind(AssertUnwindSafe(|| ui.assert_snapshot(&path))).is_err());
        for suffix in ["actual.png", "diff.png"] {
            std::fs::remove_file(path.with_extension(suffix)).unwrap();
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reveal_offscreen_and_virtual_targets() {
    let mut ui = TestHarness::new(scroll_viewer(vstack((
        label("first").frame_height(500),
        button("last"),
    ))));
    ui.button("last").expect_hidden();
    ui.button("last").scroll_into_view();
    ui.button("last").click();
    ui.button("last").expect_focused();
    let mut ui = TestHarness::new(
        tree(signal((0..1000).collect()), |v| *v)
            .format_label(|i| format!("Node {i}"))
            .checkboxes(),
    );
    ui.tree_item("Node 999").scroll_into_view();
    ui.tree_item("Node 999").check();
    ui.tree_item("Node 999").expect_checked();
    ui.tree_item("Node 0").scroll_into_view();
    ui.tree_item("Node 0").expect_visible();
}

#[test]
fn positioned_text_respects_nested_clips_and_explains_overflow() {
    let mut ui = TestHarness::new(scroll_viewer(vstack((
        text_block("First").frame_height(450),
        label("Offscreen"),
    ))));
    let runs = ui.text_runs();
    assert!(runs[0].visible_bounds().area() > 0.);
    assert!(runs[1].visible_bounds().area() == 0.);
    ui.by_text("Offscreen").expect_hidden();
    let mut custom = TestHarness::new(custom_paint(90., 80., |cx, _| {
        cx.draw_text("Canvas label", Point::new(1., 5.), 14., Color::BLACK)
    }));
    custom.by_text("Canvas label").expect_visible();
    let app = TestHarness::new(vstack((button("Tall").height(320).test_id("oversize"),)));
    let explanation = app.tree.overflow_report();
    assert!(
        explanation.contains("oversize") && explanation.contains("20.00 vertical"),
        "{explanation}"
    );
}

#[test]
fn a_mounted_view_gets_the_hosts_dispatcher() {
    use sagui_core::{host::ui_dispatcher, reactive::signal};
    assert!(ui_dispatcher().is_none(), "outside a mount");
    let text = signal("waiting".to_owned());
    let mut app = TestApp::builder().mount(|| {
        let ui = ui_dispatcher().expect("headless sets a dispatcher");
        let sender = ui.latest_channel(move |value| text.set(value));
        std::thread::spawn(move || sender.send("from a thread".to_owned()).unwrap())
            .join()
            .unwrap();
        label(move || text.get())
    });
    assert!(app.drawn_texts().contains(&"waiting"));
    app.run_tasks();
    assert!(app.drawn_texts().contains(&"from a thread"));
}

#[test]
fn debounce_waits_for_quiet_on_the_virtual_clock() {
    use sagui_core::{reactive::signal, timer::debounce};
    use std::{cell::RefCell, rc::Rc, time::Duration};
    let ms = Duration::from_millis;
    let runs = signal(0);
    let handle = Rc::new(RefCell::new(None));
    let slot = handle.clone();
    let mut app = TestApp::builder().mount(|| {
        *slot.borrow_mut() = Some(debounce(ms(250), move || runs.update(|n| *n += 1)));
        label(move || runs.get().to_string())
    });
    let search = handle.borrow().clone().unwrap();
    app.advance_time(ms(1000));
    assert_eq!(runs.get(), 0, "nothing runs without a call");

    search.call();
    app.advance_time(ms(200));
    search.call();
    app.advance_time(ms(200));
    assert_eq!(runs.get(), 0, "the second call restarted the delay");
    app.advance_time(ms(50));
    assert_eq!(runs.get(), 1);
    assert!(app.drawn_texts().contains(&"1"));
    app.advance_time(ms(1000));
    assert_eq!(runs.get(), 1, "once per burst");

    search.call();
    search.cancel();
    app.advance_time(ms(1000));
    assert_eq!(runs.get(), 1);

    search.flush();
    assert_eq!(runs.get(), 1, "nothing pending to flush");
    search.call();
    search.flush();
    assert_eq!(runs.get(), 2);
    app.advance_time(ms(1000));
    assert_eq!(runs.get(), 2, "flushing consumed the call");

    search.call();
    app.run_until_idle();
    assert_eq!(runs.get(), 3);
}

#[test]
fn debounce_is_cancelled_with_the_view_that_made_it() {
    use sagui_core::{reactive::signal, timer::debounce};
    use std::{cell::RefCell, rc::Rc, time::Duration};
    let ms = Duration::from_millis;
    let shown = signal(true);
    let runs = signal(0);
    let handle = Rc::new(RefCell::new(None));
    let slot = handle.clone();
    let mut app = TestApp::builder().mount(move || {
        dyn_view(
            move || shown.get(),
            move |visible| {
                if *visible {
                    let search = debounce(ms(100), move || runs.update(|n| *n += 1));
                    *slot.borrow_mut() = Some(search);
                }
                label("field")
            },
        )
    });
    let search = handle.borrow().clone().unwrap();
    search.call();
    app.pump_frame();
    shown.set(false);
    app.advance_time(ms(500));
    assert_eq!(runs.get(), 0);
    search.call();
    search.flush();
    app.run_until_idle();
    assert_eq!(runs.get(), 0, "a disposed handle does nothing");
}
