//! A font file is input. Damaged ones, made from the test font with fixed
//! seeds, may draw nothing or nonsense, but may not end the application, hang it
//! or take its memory.
#![cfg(feature = "swash-text")]

use sagui_core::render::text_service::{FontData, SwashTextMeasurer, color_glyph, outline_glyph};
use sagui_core::style::FontSpec;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use swash::scale::ScaleContext;
use swash::tag_from_bytes;

mod test_font {
    #![allow(dead_code)]
    include!("../src/render/text_service/test_font.rs");
}

/// The largest single allocation so far.
static LARGEST: AtomicUsize = AtomicUsize::new(0);

struct Watched;

// SAFETY: everything is passed on to `System`.
unsafe impl GlobalAlloc for Watched {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        // SAFETY: as promised by the caller.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: as promised by the caller.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Watched = Watched;

thread_local! {
    /// Whether the last panic came from this library rather than from `swash`,
    /// whose unchecked arithmetic a debug build stops at.
    static OURS: Cell<bool> = const { Cell::new(false) };
}

/// Shapes and draws what an emoji face would with `bytes`.
fn draw(bytes: Vec<u8>) {
    let Some(face) = FontData::from_bytes(bytes) else {
        return;
    };
    let service = SwashTextMeasurer::pinned(face.clone());
    let spec = FontSpec::default();
    let resolved = service.resolve(&spec).expect("pinned");
    let text = "a1\u{FE0F}\u{20E3}👍🏽👍\u{200D}😀❤\u{FE0F}";
    let _ = service.glyphs(&spec, resolved, text, 20.).count();
    let mut scale = ScaleContext::new();
    for id in 0..11 {
        let _ = color_glyph(&mut scale, &face, id, 64.);
        let mut scaler = scale.builder(face.as_ref()).size(64.).build();
        let _ = outline_glyph(&mut scaler, id, None, 0.);
    }
}

/// One test, as the count of memory is shared.
#[test]
fn damaged_fonts_are_harmless() {
    // An em of one unit makes each glyph thousands of times the size asked.
    let mut huge = test_font::colr_font();
    let face = FontData::from_bytes(huge.clone()).expect("the test font");
    let head = face.as_ref().table(tag_from_bytes(b"head")).expect("head");
    let at = huge
        .windows(head.len())
        .position(|window| window == head)
        .expect("head is in the file");
    huge[at + 18..at + 20].copy_from_slice(&1u16.to_be_bytes());
    let face = FontData::from_bytes(huge.clone()).expect("still a font");
    let mut scale = ScaleContext::new();
    assert!(color_glyph(&mut scale, &face, 4, 64.).is_none());
    let mut scaler = scale.builder(face.as_ref()).size(64.).build();
    assert!(outline_glyph(&mut scaler, 4, None, 0.).is_none());

    std::panic::set_hook(Box::new(|panic| {
        let ours = panic
            .location()
            .is_none_or(|at| !at.file().contains("swash-"));
        OURS.set(ours);
        if ours {
            eprintln!("{panic}");
        }
    }));
    let seeds = [
        test_font::font(true),
        test_font::colr_font(),
        test_font::font(false),
    ];
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let mut failed = Vec::new();
    for round in 0..1500 {
        let mut bytes = seeds[next(seeds.len())].clone();
        for _ in 0..1 + next(8) {
            let at = next(bytes.len() - 1);
            match next(4) {
                0 => bytes[at] = next(256) as u8,
                1 => bytes[at] = 0xFF,
                2 => bytes[at] ^= 1 << next(8),
                _ => bytes[at..at + 2].copy_from_slice(&[0x7F, 0xFF]),
            }
        }
        if next(10) == 0 {
            let length = next(bytes.len());
            bytes.truncate(length);
        }
        OURS.set(false);
        if std::panic::catch_unwind(|| draw(bytes)).is_err() && OURS.get() {
            failed.push(round);
        }
    }
    let _ = std::panic::take_hook();
    assert!(failed.is_empty(), "panicked in rounds {failed:?}");
    let largest = LARGEST.load(Ordering::Relaxed);
    assert!(largest <= 128 << 20, "one allocation of {largest} bytes");
}
