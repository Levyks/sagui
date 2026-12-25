//! Rows that arrive while they are read: holding the view, following the end
//! and counting what is new, in `list`, `table` and `virtual_list`.
#![cfg(feature = "headless")]
use sagui::{
    core::{accesskit::Role, event::Key, geometry::Point, touch::TouchPhase},
    headless::TestApp,
    prelude::*,
};
use std::{cell::Cell, rc::Rc};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    List,
    Table,
    Virtual,
}

const KINDS: [Kind; 3] = [Kind::List, Kind::Table, Kind::Virtual];

const AT: Point = Point { x: 100., y: 100. };

fn height(id: u64, measured: bool) -> f64 {
    if measured {
        [30., 50., 40.][(id % 3) as usize]
    } else {
        30.
    }
}

fn name(id: &u64) -> String {
    format!("r{id}")
}

fn view(
    kind: Kind,
    measured: bool,
    rows: RwSignal<Vec<u64>>,
    handle: ScrollHandle,
    follow: bool,
) -> AnyView {
    match kind {
        Kind::List => {
            let list = list(rows, |id| *id)
                .format_label(name)
                .scroll_handle(handle)
                .follow_end(follow);
            if measured {
                list.item(|row: Row<u64>| {
                    let id = row.with(|id| *id);
                    label(name(&id)).frame_height(height(id, true))
                })
                .boxed()
            } else {
                list.row_height(|_| 30.).boxed()
            }
        }
        Kind::Table => {
            let table = table(rows, |id| *id)
                .columns([Column::computed("Name", name)])
                .scroll_handle(handle)
                .follow_end(follow);
            if measured {
                table.row_heights(|id| height(*id, true)).boxed()
            } else {
                table.row_height(30.).boxed()
            }
        }
        Kind::Virtual => {
            let list = virtual_list(rows, move |row: Row<u64>| {
                let id = row.with(|id| *id);
                label(name(&id)).frame_height(height(id, measured))
            })
            .key(|id| *id)
            .scroll_handle(handle)
            .follow_end(follow);
            if measured {
                list.boxed()
            } else {
                list.item_size(30.).boxed()
            }
        }
    }
}

struct Live {
    ui: TestApp,
    rows: RwSignal<Vec<u64>>,
    handle: ScrollHandle,
}

impl Live {
    fn new(kind: Kind, measured: bool, ids: std::ops::Range<u64>, follow: bool) -> Self {
        let rows = signal(ids.collect::<Vec<_>>());
        let handle = scroll_handle();
        // Asked for before the first layout, as a button would.
        let _ = handle.unseen();
        let mut ui = TestApp::builder()
            .size(300, 320)
            .mount(move || view(kind, measured, rows, handle, follow));
        ui.run_until_idle();
        Live { ui, rows, handle }
    }

    fn update(&mut self, change: impl FnOnce(&mut Vec<u64>)) {
        self.rows.update(change);
        self.ui.run_until_idle();
    }

    /// Appends `n` rows and drops as many from the front.
    fn stream(&mut self, n: u64) {
        self.update(|rows| {
            let next = rows.last().map_or(0, |last| last + 1);
            rows.extend(next..next + n);
            rows.drain(..n as usize);
        });
    }

    fn top(&mut self, id: u64) -> f64 {
        self.ui.by_text(&name(&id)).bounds().y0
    }

    /// The first row that starts inside the view and where it is.
    fn first(&mut self) -> (u64, f64) {
        let ids = self.rows.get_untracked();
        let at = (self.handle.offset().y / 50.) as usize;
        for &id in ids.iter().skip(at) {
            let nodes = self.ui.semantics();
            if nodes.iter().any(|n| n.name() == name(&id)) {
                let y = self.top(id);
                if y >= 45. {
                    return (id, y);
                }
            }
        }
        panic!("no row in sight")
    }

    fn scroll_to(&mut self, y: f64) {
        self.handle.set(Point::new(0., y));
        self.ui.run_until_idle();
    }

    fn at_the_end(&mut self) -> bool {
        let at = self.handle.offset().y;
        at >= self.handle.max_offset().y - 0.5
    }

    #[track_caller]
    fn expect_following(&mut self) {
        let last = *self.rows.get_untracked().last().unwrap();
        assert!(self.at_the_end(), "not at the end");
        assert!(self.handle.at_end());
        assert_eq!(self.handle.unseen(), 0);
        assert!(self.top(last) < 320., "the last row is not in sight");
    }
}

#[test]
fn what_is_on_screen_stays_when_rows_come_and_go_above_it() {
    for kind in KINDS {
        for measured in [false, true] {
            let case = format!("{kind:?} measured={measured}");
            let mut live = Live::new(kind, measured, 100..400, false);
            live.scroll_to(1507.);
            let (id, y) = live.first();
            // Inserted above.
            live.update(|rows| {
                rows.splice(0..0, 0..40);
            });
            assert!((live.top(id) - y).abs() < 0.6, "{case}: insert");
            // Trimmed from the front, fewer than the rows above.
            live.update(|rows| {
                rows.drain(..60);
            });
            assert!((live.top(id) - y).abs() < 0.6, "{case}: trim");
            // Both at once, with rows appended.
            live.stream(7);
            assert!((live.top(id) - y).abs() < 0.6, "{case}: stream");
            // The rows at the top go: the next one stays where it was.
            let ids = live.rows.get_untracked();
            let at = ids.iter().position(|&row| row == id).unwrap();
            let (gone, kept) = (ids[at - 4..=at].to_vec(), ids[at + 1]);
            let next = live.top(kept);
            live.update(|rows| rows.retain(|row| !gone.contains(row)));
            assert!((live.top(kept) - next).abs() < 0.6, "{case}: removed");
        }
    }
}

#[test]
fn more_than_a_screen_trimmed_at_once_leaves_the_oldest_rows_in_view() {
    for kind in KINDS {
        let mut live = Live::new(kind, false, 0..300, false);
        live.scroll_to(600.);
        live.stream(100);
        assert_eq!(live.handle.offset().y, 0., "{kind:?}");
    }
}

#[test]
fn at_the_very_top_a_list_that_does_not_follow_stays_there() {
    for kind in KINDS {
        let mut live = Live::new(kind, false, 100..200, false);
        live.update(|rows| {
            rows.splice(0..0, 0..5);
        });
        assert_eq!(live.handle.offset().y, 0., "{kind:?}");
        assert!(live.top(0) < 100.);
    }
}

#[test]
fn following_keeps_the_end_in_view_through_changes() {
    for kind in KINDS {
        for measured in [false, true] {
            let mut live = Live::new(kind, measured, 0..100, true);
            live.expect_following();
            live.update(|rows| rows.extend(100..150));
            live.expect_following();
            live.stream(40);
            live.expect_following();
            // A smaller and then a larger window.
            live.ui.resize(300, 200);
            live.ui.run_until_idle();
            live.expect_following();
            live.ui.resize(300, 320);
            live.ui.run_until_idle();
            live.expect_following();
            // Emptied and filled again.
            live.update(Vec::clear);
            live.update(|rows| rows.extend(500..600));
            live.expect_following();
        }
    }
}

#[test]
fn following_survives_a_filter_and_a_row_that_grows() {
    let rows = signal((0..100u64).collect::<Vec<_>>());
    let typed = signal(String::new());
    let tall = signal(false);
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(300, 320).mount(move || {
        list(rows, |id| *id)
            .format_label(name)
            .item(move |row: Row<u64>| {
                let id = row.with(|id| *id);
                label(name(&id))
                    .frame_height(move || if id == 99 && tall.get() { 120. } else { 30. })
            })
            .filter_text(typed)
            .scroll_handle(handle)
            .follow_end(true)
    });
    ui.run_until_idle();
    for text in ["r1", "r", ""] {
        typed.set(text.to_owned());
        ui.run_until_idle();
        assert!(handle.at_end(), "{text:?}");
        assert_eq!(handle.offset().y, handle.max_offset().y, "{text:?}");
    }
    tall.set(true);
    ui.run_until_idle();
    assert_eq!(handle.offset().y, handle.max_offset().y);
    assert!(ui.by_text("r99").bounds().y1 <= 320.);
}

#[test]
fn scrolling_up_stops_following_until_the_end_is_reached_again() {
    for kind in KINDS {
        let mut live = Live::new(kind, false, 0..100, true);
        let leave = |live: &mut Live, how: &str| {
            match how {
                "wheel" => live.ui.wheel_at(AT, 0., 2.),
                "finger" => {
                    live.ui.touch(TouchPhase::Started, 1, AT);
                    live.ui.touch(TouchPhase::Moved, 1, Point::new(100., 160.));
                    live.ui.touch(TouchPhase::Moved, 1, Point::new(100., 220.));
                    live.ui
                        .touch(TouchPhase::Cancelled, 1, Point::new(100., 220.));
                }
                // The thumb is at the foot of the right edge.
                "bar" => live.ui.drag(Point::new(295., 310.), Point::new(295., 150.)),
                _ => {
                    // Without moving the view, then up past it.
                    live.ui.click_at(AT);
                    live.ui.run_until_idle();
                    for _ in 0..3 {
                        let key = if live.handle.offset().y >= 0. && how == "keys" {
                            Key::PageUp
                        } else {
                            Key::Up
                        };
                        live.ui.press_key(key, Default::default());
                        live.ui.run_until_idle();
                    }
                }
            }
            live.ui.run_until_idle();
        };
        for how in ["wheel", "finger", "bar", "keys"] {
            // A click on a row of a virtual list does not focus it: its keys
            // are tried through the handle below.
            leave(&mut live, how);
            assert!(!live.at_the_end(), "{kind:?} {how}: still at the end");
            assert!(!live.handle.at_end(), "{kind:?} {how}");
            let (id, y) = live.first();
            live.stream(5);
            assert!((live.top(id) - y).abs() < 0.6, "{kind:?} {how}: moved");
            assert_eq!(live.handle.unseen(), 5, "{kind:?} {how}");
            live.handle.scroll_to_bottom();
            live.ui.run_until_idle();
            live.expect_following();
            live.stream(3);
            live.expect_following();
        }
        // Back by hand.
        live.ui.wheel_at(AT, 0., 3.);
        live.ui.run_until_idle();
        live.ui.wheel_at(AT, 0., -10.);
        live.ui.run_until_idle();
        live.stream(3);
        live.expect_following();
    }
}

#[test]
fn a_stream_with_a_trimmed_front_counts_what_is_new() {
    for kind in KINDS {
        // 10,000 kept, 5,000 a second at 60 updates a second.
        let mut live = Live::new(kind, false, 0..10_000, true);
        for _ in 0..5 {
            live.stream(83);
            live.expect_following();
        }
        live.ui.wheel_at(AT, 0., 5.);
        live.ui.run_until_idle();
        let (id, y) = live.first();
        for _ in 0..5 {
            live.stream(83);
        }
        assert!((live.top(id) - y).abs() < 0.6, "{kind:?}: moved");
        // The rows already there below the view were seen.
        assert_eq!(live.handle.unseen(), 5 * 83, "{kind:?}");
        // Seeing some of them counts them off.
        let before = live.handle.unseen();
        live.scroll_to(live.handle.max_offset().y - 100. * 30.);
        let left = live.handle.unseen();
        assert!(left < before && left >= 100, "{kind:?}: {left}");
        // Until everything seen has been dropped.
        live.stream(9_990);
        assert_eq!(live.handle.offset().y, 0., "{kind:?}");
        assert!(live.handle.unseen() > 9_900, "{kind:?}");
        live.handle.scroll_to_bottom();
        live.ui.run_until_idle();
        live.expect_following();
    }
}

#[test]
fn rows_there_from_the_start_are_not_new() {
    for kind in KINDS {
        let mut live = Live::new(kind, false, 0..100, false);
        assert_eq!(live.handle.unseen(), 0, "{kind:?}");
        assert!(!live.handle.at_end());
        live.update(|rows| rows.extend(100..110));
        assert_eq!(live.handle.unseen(), 10, "{kind:?}");
    }
}

#[test]
fn a_filter_does_not_make_seen_rows_new() {
    let rows = signal((0..200u64).collect::<Vec<_>>());
    let odd = signal(false);
    let handle = scroll_handle();
    let _ = handle.unseen();
    let mut ui = TestApp::builder().size(300, 320).mount(move || {
        list(rows, |id| *id)
            .format_label(name)
            .filter(move |id| !odd.get() || id % 2 == 1)
            .scroll_handle(handle)
    });
    ui.run_until_idle();
    rows.update(|rows| rows.extend(200..220));
    ui.run_until_idle();
    assert_eq!(handle.unseen(), 20);
    odd.set(true);
    ui.run_until_idle();
    assert_eq!(handle.unseen(), 10);
    odd.set(false);
    ui.run_until_idle();
    assert_eq!(handle.unseen(), 20);
}

/// The calls to the key and label functions that one update of a log makes.
fn calls(count: u64, follow: bool) -> (usize, usize) {
    let rows = signal((0..count).collect::<Vec<_>>());
    let handle = scroll_handle();
    let _ = handle.unseen();
    let keys = Rc::new(Cell::new(0));
    let labels = Rc::new(Cell::new(0));
    let (key, text) = (keys.clone(), labels.clone());
    let mut ui = TestApp::builder().size(300, 320).mount(move || {
        list(rows, move |id| {
            key.set(key.get() + 1);
            *id
        })
        .format_label(move |id| {
            text.set(text.get() + 1);
            name(id)
        })
        .scroll_handle(handle)
        .follow_end(follow)
    });
    ui.run_until_idle();
    keys.set(0);
    labels.set(0);
    rows.update(|rows| {
        rows.extend(count..count + 10);
        rows.drain(..10);
    });
    ui.run_until_idle();
    (keys.get(), labels.get())
}

#[test]
fn following_and_counting_add_no_work_that_grows_with_the_rows() {
    for count in [1_000, 10_000] {
        let (keys, labels) = calls(count, true);
        let (plain_keys, plain_labels) = calls(count, false);
        assert_eq!(keys, plain_keys, "{count}");
        assert!(labels <= plain_labels + 40, "{labels} {plain_labels}");
    }
    assert!(calls(10_000, true).1 <= calls(1_000, true).1 + 5);
}

#[test]
fn a_keyed_count_finds_its_rows_near_where_they_were() {
    let calls = |count: usize| {
        let base = signal(0usize);
        let shown = signal(count);
        let handle = scroll_handle();
        let keys = Rc::new(Cell::new(0));
        let key = keys.clone();
        let mut ui = TestApp::builder().size(300, 320).mount(move || {
            virtual_list(shown, move |i| {
                label(move || format!("line {}", base.get() + i))
            })
            .key(move |&i| {
                key.set(key.get() + 1);
                base.get_untracked() + i
            })
            .item_size(30.)
            .scroll_handle(handle)
        });
        ui.run_until_idle();
        handle.set(Point::new(0., 3000.));
        ui.run_until_idle();
        keys.set(0);
        base.set(7);
        shown.set(count);
        ui.run_until_idle();
        assert_eq!(handle.offset().y, 3000. - 7. * 30.);
        keys.get()
    };
    // A hundred times the items, and only the few far ones held are more.
    let (few, many) = (calls(1_000), calls(100_000));
    assert!(many <= few + 30, "{few} {many}");
}

#[test]
fn a_list_can_be_as_tall_as_its_rows_and_have_no_frame() {
    let rows = signal((0..2u64).collect::<Vec<_>>());
    let mut ui = TestApp::builder().size(300, 600).mount(move || {
        col![
            list(rows, |id| *id)
                .format_label(name)
                .row_height(|_| 30.)
                .max_rows(4)
                .frameless(),
            label("below"),
        ]
        .spacing(0)
    });
    ui.run_until_idle();
    let option = |ui: &mut TestApp, name: &str| ui.by_role(Role::ListBoxOption).name(name).bounds();
    assert_eq!(option(&mut ui, "r0").y0, 0., "no frame padding");
    assert_eq!(option(&mut ui, "r0").x0, 0.);
    assert_eq!(ui.by_text("below").bounds().y0, 60.);
    for count in [3, 10, 1] {
        rows.set((0..count).collect());
        ui.run_until_idle();
        let tall = count.min(4) as f64 * 30.;
        assert_eq!(ui.by_text("below").bounds().y0, tall, "{count} rows");
    }
}

#[test]
fn a_list_as_tall_as_measured_rows_takes_their_heights() {
    let rows = signal((0..3u64).collect::<Vec<_>>());
    let mut ui = TestApp::builder().size(300, 600).mount(move || {
        col![
            list(rows, |id| *id)
                .item(|row: Row<u64>| label(name(&row.with(|id| *id))).frame_height(50))
                .max_rows(2)
                .frameless(),
            label("below"),
        ]
        .spacing(0)
    });
    ui.run_until_idle();
    let below = ui.by_text("below").bounds().y0;
    let row = ui.by_text("r1").bounds();
    assert!(below >= row.y1 && below < row.y1 + 20., "{below} {row:?}");
}

#[test]
fn a_group_header_counts_as_a_row_and_an_empty_list_has_room_to_say_so() {
    let rows = signal(Vec::<u64>::new());
    let mut ui = TestApp::builder().size(300, 600).mount(move || {
        col![
            list(rows, |id| *id)
                .format_label(name)
                .row_height(|_| 30.)
                .group_by(|id| if *id < 2 { "low" } else { "high" })
                .max_rows(3)
                .frameless(),
            label("below"),
        ]
        .spacing(0)
    });
    ui.run_until_idle();
    let below = |ui: &mut TestApp| ui.by_text("below").bounds().y0;
    let text = ui.by_text("No items").bounds();
    assert!(below(&mut ui) >= text.y1, "{}", below(&mut ui));
    // A header and two rows, though there are more.
    rows.set((0..6).collect());
    ui.run_until_idle();
    let second = ui.by_role(Role::ListBoxOption).name("r1").bounds();
    assert_eq!(below(&mut ui), second.y1);
}
