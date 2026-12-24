//! Interactive `sagui` WebAssembly component catalog engine.
//!
//! Exports `start`, `start_with_font`, `select_view`, and `set_dark_theme` via `wasm-bindgen`
//! so the static documentation site can drive a single live `sagui` `<canvas>`.

// MSVC reports "Creating library ..." for every cdylib, which is not a problem.
#![allow(linker_messages)]

mod catalog;
mod demo_app;
mod switcher;

use sagui::prelude::*;
use std::cell::RefCell;
use std::sync::Arc;

struct CatalogBridge {
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    active_slot: RwSignal<usize>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    theme: RwSignal<Theme>,
    dispatcher: Option<UiDispatcher>,
}

thread_local! {
    static BRIDGE: RefCell<Option<CatalogBridge>> = const { RefCell::new(None) };
}

/// Launches the live `sagui` component catalog inside `#sagui-root`.
pub fn run_catalog(font_bytes: Option<Vec<u8>>, initial_slot: usize) {
    let active_slot = RwSignal::new(initial_slot);
    let theme = RwSignal::new(Theme::sagui());

    BRIDGE.with(|cell| {
        *cell.borrow_mut() = Some(CatalogBridge {
            active_slot,
            theme,
            dispatcher: None,
        });
    });

    let mut app = App::new()
        .title("sagui — Component Catalog")
        .size(680.0, 320.0)
        .theme(theme)
        .on_dispatcher_ready(|disp| {
            BRIDGE.with(|cell| {
                if let Some(bridge) = cell.borrow_mut().as_mut() {
                    bridge.dispatcher = Some(disp);
                }
            });
        });

    if let Some(bytes) = font_bytes {
        app = app.font_bytes(Arc::<[u8]>::from(bytes));
    }

    app.run(move || catalog::build_catalog_switcher(active_slot));
}

/// The renderer of this build. The software one needs a font to start with.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn renderer() -> String {
    // With both built in, the host draws with the canvas.
    if cfg!(feature = "canvas") {
        "canvas".into()
    } else {
        "sw".into()
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start() {
    run_catalog(None, 0);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start_with_font(font_bytes: &[u8]) {
    run_catalog(Some(font_bytes.to_vec()), 0);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn select_view(slot: usize) {
    BRIDGE.with(|cell| {
        if let Some(bridge) = cell.borrow().as_ref() {
            bridge.active_slot.set(slot);
            if let Some(disp) = &bridge.dispatcher {
                disp.post(|| {});
            }
        }
    });
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn set_dark_theme(is_dark: bool) {
    BRIDGE.with(|cell| {
        if let Some(bridge) = cell.borrow().as_ref() {
            bridge.theme.set(if is_dark {
                Theme::sagui().dark()
            } else {
                Theme::sagui()
            });
            if let Some(disp) = &bridge.dispatcher {
                disp.post(|| {});
            }
        }
    });
}
