//! A range and a step written as numbers, for every type `number_input` edits.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

macro_rules! range_of {
    ($($t:ty),*) => {$({
        let value = signal(1 as $t);
        let mut ui = TestApp::builder().mount(|| {
            number_input(value).label("N").range(1, 9).step(4)
        });
        ui.input("N").click();
        for _ in 0..3 {
            ui.press_key(Key::Up, Default::default());
        }
        assert_eq!(value.get(), 9 as $t, stringify!($t));
    })*};
}

#[test]
fn every_integer_type_takes_literals() {
    range_of!(i32, i64, u8, u16, u32, u64, usize);
}
