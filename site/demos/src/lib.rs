//! Every live demo of the site, by name. The pages show the source of the same
//! files, so what is read is what runs.
#![allow(linker_messages)]

mod demos;

use sagui::prelude::*;
use std::{cell::RefCell, sync::Arc};

pub use demos::DEMOS;

/// A demo: its name, and what builds it.
pub type Demo = (&'static str, fn() -> AnyView);

/// The theme a page asks for.
pub fn theme(windows: bool, dark: bool, accent: u32, radius: f64, density: u32) -> Theme {
    let base = if windows { Theme::windows() } else { Theme::indigo() };
    let base = if dark { base.dark() } else { base.light() };
    let base = match accent {
        1 => base.accent(Accent::Blue),
        2 => base.accent(Accent::Teal),
        3 => base.accent(Accent::Green),
        4 => base.accent(Accent::Amber),
        5 => base.accent(Accent::Red),
        6 => base.accent(Accent::Pink),
        _ => base,
    };
    let base = if radius >= 0.0 { base.radius(radius as _) } else { base };
    match density {
        1 => base.density(Density::Compact),
        2 => base.density(Density::Touch),
        _ => base,
    }
}

struct Page {
    theme: RwSignal<Theme>,
    dispatcher: Option<UiDispatcher>,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

/// Runs one demo in the element with the id `sagui-root`.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn run(name: &str, font: Vec<u8>, dark: bool) -> bool {
    let Some((_, build)) = DEMOS.iter().find(|(id, _)| *id == name) else {
        return false;
    };
    let theme = signal(theme(false, dark, 0, -1.0, 0));
    PAGE.with(|page| *page.borrow_mut() = Some(Page { theme, dispatcher: None }));
    App::new()
        .title(name)
        .size(640.0, 360.0)
        .theme(theme)
        .font_bytes(Arc::<[u8]>::from(font))
        .on_dispatcher_ready(|dispatcher| {
            PAGE.with(|page| {
                if let Some(page) = page.borrow_mut().as_mut() {
                    page.dispatcher = Some(dispatcher);
                }
            });
        })
        .run(*build);
    true
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub fn start(name: &str, font: Vec<u8>, dark: bool) -> bool {
        console_error_panic_hook::set_once();
        super::run(name, font, dark)
    }

    #[wasm_bindgen]
    pub fn set_theme(windows: bool, dark: bool, accent: u32, radius: f64, density: u32) {
        super::PAGE.with(|page| {
            if let Some(page) = page.borrow().as_ref() {
                page.theme.set(super::theme(windows, dark, accent, radius, density));
                // Wakes the page, which sleeps while nothing happens.
                if let Some(dispatcher) = &page.dispatcher {
                    dispatcher.post(|| {});
                }
            }
        });
    }
}
