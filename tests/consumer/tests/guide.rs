#![cfg(feature = "headless")]
use sagui::headless::TestHarness;
use sagui::prelude::*;

#[test]
fn counter_increments() {
    let count = RwSignal::new(0);
    let mut increment = NodeId::default();
    let mut harness = TestHarness::new(
        vstack((
            label(move || format!("Count: {}", count.get())),
            button("Increment")
                .on_click(move |_| count.update(|c| *c += 1))
                .capture_id(&mut increment),
        ))
        .padding(20.0),
    )
    .with_size(320.0, 240.0);

    harness.click(increment);
    assert_eq!(count.get(), 1);
    assert!(harness.drawn_texts().contains(&"Count: 1"));
    assert_eq!(harness.performance_stats().overflow_count, 0);
}
