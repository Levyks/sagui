//! Core reactive, layout, input, and retained rendering primitives for `sagui`.
//!
//! The guides are in the package `sagui`, in `docs`. AI agents start with
//! [`docs/ai-agents.md`](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/ai-agents.md).
//!
//! This crate intentionally has zero OS, windowing, or GPU dependencies so it
//! compiles quickly, targets WebAssembly cleanly, and runs headless tests in parallel.

#[cfg(feature = "a11y")]
pub use accesskit;

pub mod animation;
pub mod app;
pub mod channel;
pub mod color;
pub mod command;
pub mod diagnostics;
pub mod event;
#[doc(hidden)]
pub mod fonts;
pub mod geometry;
#[doc(hidden)]
pub mod held;
pub mod host;
pub mod id;
pub mod layout;
#[doc(hidden)]
pub mod line_break;
pub mod localization;
#[doc(hidden)]
pub mod map;
pub mod platform;
pub mod reactive;
pub mod render;
pub mod style;
pub mod system;
pub mod task;
pub mod timer;
pub mod touch;
pub mod tree;

/// Stable `u32` sort compiled once for the whole workspace so every table,
/// widget, and helper does not instantiate its own copy of `slice::sort`.
#[doc(hidden)]
#[inline(never)]
pub fn sort_u32_by(rows: &mut [u32], cmp: &mut dyn FnMut(u32, u32) -> std::cmp::Ordering) {
    rows.sort_by(|&a, &b| cmp(a, b));
}

#[inline(never)]
fn sort_indices(len: usize, cmp: &mut dyn FnMut(usize, usize) -> std::cmp::Ordering) -> Vec<u32> {
    let mut order: Vec<u32> = (0..len as u32).collect();
    sort_u32_by(&mut order, &mut |a, b| cmp(a as usize, b as usize));
    order
}

/// Stable sort for any slice via insertion sort (small slices) or the shared
/// `sort_u32_by` index sort + in-place cycle permutation.
#[doc(hidden)]
pub fn sort_slice_by<T>(items: &mut [T], cmp: &mut dyn FnMut(&T, &T) -> std::cmp::Ordering) {
    if items.len() < 2 {
        return;
    }
    if items.len() <= 16 {
        for i in 1..items.len() {
            let mut j = i;
            while j > 0 && cmp(&items[j - 1], &items[j]) == std::cmp::Ordering::Greater {
                items.swap(j - 1, j);
                j -= 1;
            }
        }
        return;
    }
    let mut order = sort_indices(items.len(), &mut |a, b| cmp(&items[a], &items[b]));
    for i in 0..order.len() {
        if order[i] as usize == i {
            continue;
        }
        let mut cur = i;
        loop {
            let next = order[cur] as usize;
            order[cur] = cur as u32;
            if next == i {
                break;
            }
            items.swap(cur, next);
            cur = next;
        }
    }
}

/// The units Windows takes text in, with room for the zero that ends it.
#[doc(hidden)]
#[inline(never)]
pub fn utf16(text: &str) -> Vec<u16> {
    let mut units = Vec::with_capacity(text.len() + 1);
    for unit in text.encode_utf16() {
        units.push(unit);
    }
    units
}

#[doc(hidden)]
#[inline(never)]
pub fn sort_f64(values: &mut [f64]) {
    sort_slice_by(values, &mut f64::total_cmp);
}

#[doc(hidden)]
#[inline(never)]
pub fn sort_usize(values: &mut [usize]) {
    sort_slice_by(values, &mut Ord::cmp);
}
