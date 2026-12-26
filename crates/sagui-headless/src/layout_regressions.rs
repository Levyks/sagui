use super::*;
use sagui_core::{reactive::RwSignal, tree::NodeRef};
use sagui_widgets::{
    button, card, either, expander, hstack, label, show, tab_control, tab_item, vstack,
};

#[test]
fn overflow_prunes_hidden_branches_with_stale_bounds() {
    let hidden = RwSignal::new(false);
    let active = RwSignal::new(0);
    let mut ui = TestHarness::new(vstack((
        label("Before"),
        show(false, vstack((button("hidden"),))),
        either(hidden, button("alternate"), button("visible")),
        vstack((button("hidden"),)).visible(false),
        expander("closed", hidden, button("in expander")),
        tab_control(
            active,
            vec![tab_item("A", label("a")), tab_item("B", label("b"))],
        ),
    )));
    for state in [false, true, false] {
        hidden.set(state);
        active.set(state as usize);
        ui.pump_frame();
        assert_eq!(ui.performance_stats().overflow_count, 0);
    }
}

#[test]
fn stack_gaps_only_separate_participating_children() {
    for vertical in [false, true] {
        let a = RwSignal::new(true);
        let b = RwSignal::new(true);
        let c = RwSignal::new(true);
        let children = (
            show(a, label("A").frame_size(10., 10.)),
            label("B").frame_size(10., 10.).visible(b),
            show(c, label("C").frame_size(10., 10.)),
        );
        let id_ref = NodeRef::new();
        let mut ui = if vertical {
            TestHarness::new(hstack((vstack(children)
                .spacing(8.)
                .bind_ref(id_ref.clone()),)))
        } else {
            TestHarness::new(vstack((hstack(children)
                .spacing(8.)
                .bind_ref(id_ref.clone()),)))
        };
        let id = id_ref.id().unwrap();
        for mask in [7usize, 5, 3, 6, 0, 4, 7] {
            a.set(mask & 1 != 0);
            b.set(mask & 2 != 0);
            c.set(mask & 4 != 0);
            ui.pump_frame();
            let n = mask.count_ones();
            let bounds = ui.bounds_of(id);
            assert_eq!(
                if vertical {
                    bounds.height()
                } else {
                    bounds.width()
                },
                (n * 10 + n.saturating_sub(1) * 8) as f64
            );
        }
    }
    let tail_ref = NodeRef::new();
    let ui = TestHarness::new(
        vstack((
            label("a").frame_height(10.),
            label("").frame_size(0., 0.),
            label("b").bind_ref(tail_ref.clone()),
        ))
        .spacing(8.),
    );
    let tail = tail_ref.id().unwrap();
    assert_eq!(ui.bounds_of(tail).y0, 26.);
}

#[test]
fn forced_frames_commit_diagnostics() {
    let mut ui = TestHarness::new(vstack((button("one"), button("two"), button("three"))))
        .with_size(180., 45.);
    ui.pump_frame();
    assert_eq!(ui.performance_stats().overflow_count, 2);
    let ui = ui
        .with_size(180., 200.)
        .with_text_measurer(sagui_core::render::ApproximateTextMeasurer);
    assert_eq!(ui.performance_stats().overflow_count, 0);
    assert_eq!(ui.frames_rendered(), ui.performance_stats().frame_count);
}

#[test]
fn hover_preserves_overflow_until_relayout() {
    let mut ui = TestHarness::new(vstack((button("Hover"), label("Below").frame_height(500.))));
    assert_eq!(ui.performance_stats().overflow_count, 1);
    ui.move_to(Point::new(10., 10.));
    assert!(!ui.performance_stats().layout_ran);
    assert_eq!(ui.performance_stats().overflow_count, 1);
    assert_eq!(
        ui.with_size(400., 600.).performance_stats().overflow_count,
        0
    );
}

#[test]
fn cards_reserve_their_painted_strokes() {
    for width in [0., 0.5, 1., 2.] {
        let id_ref = NodeRef::new();
        let ui = TestHarness::new(
            card(
                card(button("OK").bind_ref(id_ref.clone()))
                    .padding(2.)
                    .border_width(width),
            )
            .padding(0.)
            .border_width(width)
            .border_color(Color::BLACK),
        );
        let id = id_ref.id().unwrap();
        let inset = 2. * width + 2.;
        assert_eq!(
            ui.bounds_of(id),
            Rect::new(inset, inset, 400. - inset, 300. - inset)
        );
        assert_eq!(ui.hit_test(Point::new(inset + 0.1, 10.)), Some(id));
        assert_ne!(ui.hit_test(Point::new(inset - 0.1, 10.)), Some(id));
    }
}

#[test]
fn rgba_comparison_checks_dimensions_and_all_channels() {
    let diff = SmokeSnapshot::diff_rgba;
    assert_eq!(diff(&[], &[], 0), 0);
    assert_eq!(diff(&[0; 4], &[0, 0, 0, 4], 4), 0);
    assert_eq!(diff(&[0; 4], &[0, 0, 0, 4], 3), 1);
    assert!(std::panic::catch_unwind(|| diff(&[0; 4], &[0; 8], 0)).is_err());
    assert!(std::panic::catch_unwind(|| diff(&[0; 5], &[0; 5], 0)).is_err());
}

#[test]
fn collapsed_nodes_are_exempt_in_offset_parents() {
    let ui = TestHarness::new(
        vstack((vstack((label("Before"), show(false, button("hidden")))),)).padding(16.0),
    );
    assert_eq!(ui.performance_stats().overflow_count, 0);
}
