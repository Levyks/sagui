//! Every live demo of the site, by name. The pages show the source of the same
//! files, so what is read is what runs.
#![allow(linker_messages)]

pub mod demos;

use sagui::localization::{Localization, packs};
use sagui::prelude::*;
use std::cell::RefCell;

pub use demos::DEMOS;

/// The module that a visitor downloads is a tenth smaller.
#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOCATOR: sagui::Allocator = sagui::Allocator::system();

/// A demo: its name, and what builds it.
pub type Demo = (&'static str, fn() -> AnyView);

/// The theme a page asks for.
pub fn theme(windows: bool, dark: bool, accent: u32, radius: f64, density: u32) -> Theme {
    let base = if windows { Theme::windows() } else { Theme::sagui() };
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

// Only the page in the browser reads it.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
struct Page {
    /// Finger-sized controls, whatever density is asked for.
    phone: bool,
    theme: RwSignal<Theme>,
    dispatcher: Option<UiDispatcher>,
}

thread_local! {
    static LANGUAGE: RwSignal<Localization> = signal(packs::english());
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

/// The language of the page, which a demo may change.
pub fn language() -> RwSignal<Localization> {
    LANGUAGE.with(|language| *language)
}

/// Runs one demo in the element with this id.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn run(name: &str, id: &str, dark: bool) -> bool {
    let Some((_, build)) = DEMOS.iter().find(|(id, _)| *id == name) else {
        return false;
    };
    let phone = name.starts_with("phone_");
    let theme = signal(theme(false, dark, 0, -1.0, if phone { 2 } else { 0 }));
    PAGE.with(|page| *page.borrow_mut() = Some(Page { phone, theme, dispatcher: None }));
    App::new()
        .title(name)
        .size(640.0, 360.0)
        .theme(theme)
        .localization_signal(language())
        .mount_id(id)
        .font_family("Inter Variable")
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
    pub fn start(name: &str, id: &str, dark: bool) -> bool {
        console_error_panic_hook::set_once();
        super::run(name, id, dark)
    }

    #[wasm_bindgen]
    pub fn set_theme(windows: bool, dark: bool, accent: u32, radius: f64, density: u32) {
        super::PAGE.with(|page| {
            if let Some(page) = page.borrow().as_ref() {
                let density = if page.phone { 2 } else { density };
                page.theme.set(super::theme(windows, dark, accent, radius, density));
                // Wakes the page, which sleeps while nothing happens.
                if let Some(dispatcher) = &page.dispatcher {
                    dispatcher.post(|| {});
                }
            }
        });
    }
}
