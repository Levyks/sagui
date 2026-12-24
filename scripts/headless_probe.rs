//! Shared fixture compiled against each checkout by compare-releases.ps1.
//! No native window, sleeping, system clipboard, or GPU is involved.
use sagui::{headless::TestHarness, prelude::*};
use std::{
    cell::Cell,
    hint::black_box,
    io::{self, Write},
    rc::Rc,
    time::Instant,
};

fn measure(name: &str, count: usize, mut operation: impl FnMut(usize)) {
    let mut times = Vec::with_capacity(count);
    for i in 0..count {
        let start = Instant::now();
        operation(i);
        times.push(start.elapsed().as_nanos());
    }
    times.sort_unstable();
    println!(
        "{name} samples={count} p50_ns={} p95_ns={}",
        times[count / 2],
        times[count * 95 / 100]
    );
}

fn checkpoint(name: &str) {
    println!("checkpoint {name}");
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
}

struct Retained(Rc<Cell<usize>>, Vec<u8>);
impl Drop for Retained {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

fn main() {
    let start = Instant::now();
    let checked = RwSignal::new(false);
    let mut ui = TestHarness::new(vstack((label("Settings"), checkbox("Apply", checked))));
    println!("first_frame_ns={}", start.elapsed().as_nanos());
    if std::env::args().any(|a| a == "--cold") {
        return;
    }
    let count = ui.frames_rendered();
    measure("idle_1000_pumps", 100, |_| {
        for _ in 0..1000 {
            black_box(&mut ui).pump_frame();
        }
    });
    println!("idle_new_frames={}", ui.frames_rendered() - count);
    measure("checkbox_click", 1000, |i| {
        ui.click_at(Point::new(10., 28.));
        assert_eq!(checked.get(), i % 2 == 0);
    });
    let text = RwSignal::new(String::new());
    let mut input = TestHarness::new(text_box(text));
    input.click_at(Point::new(10., 10.));
    let long = "a".repeat(8192);
    measure("replace_8192", 40, |i| {
        input.press_key(Key::Char('a'), Modifiers::CTRL);
        input.type_text(if i % 2 == 0 { &long } else { &long[..8191] });
        assert_eq!(text.with(String::len), 8192 - i % 2);
    });
    let mut list;
    let list_selection = RwSignal::new(None);
    let rows = RwSignal::new((0..100_000).map(|i| format!("Item {i}")).collect());
    #[cfg(not(feature = "candidate"))]
    {
        list = TestHarness::new(list_box(list_selection, rows));
    }
    #[cfg(feature = "candidate")]
    {
        list = TestHarness::new(
            sagui::widgets::list(rows, |row: &String| row.clone())
                .label(|row| row)
                .selected(list_selection),
        );
    }
    measure("list_selection_100k", 100, |i| {
        #[cfg(not(feature = "candidate"))]
        list_selection.set(Some(i % 5));
        #[cfg(feature = "candidate")]
        list_selection.set(Some(format!("Item {}", i % 5)));
        list.pump_frame();
    });
    let selection = RwSignal::new(None);
    let mut tree;
    #[cfg(not(feature = "candidate"))]
    {
        let roots = RwSignal::new(
            (0..100_000)
                .map(|i| TreeNode::leaf(i.to_string(), format!("Item {i}")))
                .collect(),
        );
        tree = TestHarness::new(tree_view(selection, roots));
    }
    #[cfg(feature = "candidate")]
    {
        let roots = RwSignal::new(
            (0..100_000)
                .map(|i| (i.to_string(), format!("Item {i}")))
                .collect::<Vec<_>>(),
        );
        tree = TestHarness::new(
            sagui::widgets::tree(roots, |n: &(String, String)| n.0.clone())
                .label(|n| &n.1)
                .selected(selection),
        );
    }
    measure("tree_selection_100k", 40, |i| {
        selection.set(Some((i % 5).to_string()));
        tree.pump_frame();
    });
    drop((ui, list, input, tree));
    let key = RwSignal::new(0);
    let live = Rc::new(Cell::new(0usize));
    let track = live.clone();
    let mut view = TestHarness::new(dyn_view(
        move || key.get(),
        move |_| {
            track.set(track.get() + 1);
            let buffer = RwSignal::new(Retained(track.clone(), vec![1u8; 4096]));
            label(move || buffer.with(|b| b.1.len().to_string()))
        },
    ));
    checkpoint("before_mount_loop");
    measure("replace_subtree", 2000, |i| {
        key.set(i + 1);
        view.pump_frame();
    });
    checkpoint("after_mount_loop");
    println!("live_buffers_mounted={}", live.get());
    drop(view);
    println!("live_buffers_after_drop={}", live.get());
}
