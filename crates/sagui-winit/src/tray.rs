//! Desktop system tray integration via `tray-icon` and `muda`, supporting both
//! `TrayMenuMode::Native` (OS-native menu) and `TrayMenuMode::Rendered` (`sagui`'s own themed popup).

use muda::{Menu, MenuEvent, MenuId, MenuItem as MudaItem, PredefinedMenuItem, Submenu};
use sagui_core::platform::{
    TrayClickDisambiguator, TrayIconConfig, TrayMenuBuilder, TrayMenuItem, TrayMenuMode,
};
use std::collections::HashMap;
use std::rc::Rc;
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::EventLoopProxy;

/// User event pushed into the `winit` event loop when a tray icon, native menu, AccessKit, dispatcher, or Ctrl+C event arrives.
pub enum TrayUserEvent {
    Tray(TrayIconEvent),
    Menu(MenuEvent),
    #[cfg(feature = "a11y")]
    AccessKit(accesskit_winit::Event),
    Dispatch(Box<dyn FnOnce() + Send>),
    ReactiveWake,
    Shutdown,
}

impl std::fmt::Debug for TrayUserEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tray(ev) => f.debug_tuple("Tray").field(ev).finish(),
            Self::Menu(ev) => f.debug_tuple("Menu").field(ev).finish(),
            #[cfg(feature = "a11y")]
            Self::AccessKit(ev) => f.debug_tuple("AccessKit").field(ev).finish(),
            Self::Dispatch(_) => f.write_str("Dispatch(<fn>)"),
            Self::ReactiveWake => f.write_str("ReactiveWake"),
            Self::Shutdown => f.write_str("Shutdown"),
        }
    }
}

#[cfg(feature = "a11y")]
impl From<accesskit_winit::Event> for TrayUserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
}

/// Owns the OS `TrayIcon`, native `muda` menu callbacks, and click disambiguator.
pub struct LiveTray {
    tray: TrayIcon,
    menu_mode: TrayMenuMode,
    menu_items: Vec<TrayMenuItem>,
    menu_builder: Option<TrayMenuBuilder>,
    tooltip_signal: Option<sagui_core::reactive::RwSignal<String>>,
    tooltip_source: Option<sagui_core::reactive::ReactiveProp<String>>,
    cached_tooltip: String,
    native_callbacks: HashMap<MenuId, Rc<dyn Fn()>>,
    disambiguator: TrayClickDisambiguator,
    on_click: Option<Box<dyn FnMut()>>,
    on_double_click: Option<Box<dyn FnMut()>>,
    on_menu_opening: Option<Box<dyn FnMut() -> bool>>,
    /// What the menu reads as, to know when it has to be made again.
    #[cfg(x11)]
    menu_shape: String,
    // Declared last, so that GTK still runs while the icon is taken down.
    #[cfg(x11)]
    _gtk: crate::gtk_loop::GtkLoop,
}

/// Actions requested by `LiveTray` for the `winit` host to execute.
pub enum TrayHostAction {
    None,
    OpenRenderedMenu {
        screen_x: f64,
        screen_y: f64,
        items: Vec<TrayMenuItem>,
        live_items: Option<TrayMenuBuilder>,
    },
}

impl LiveTray {
    pub fn new(config: TrayIconConfig, proxy: EventLoopProxy<TrayUserEvent>) -> Option<Self> {
        // Before anything of muda or tray-icon, which are GTK here.
        #[cfg(x11)]
        let gtk = match linux::start() {
            Ok(gtk) => gtk,
            Err(why) => {
                eprintln!("sagui: no tray icon: {why}");
                return None;
            }
        };

        let icon = match config.icon_rgba {
            Some((rgba, w, h)) => Icon::from_rgba(rgba, w, h).ok()?,
            None => default_sagui_icon()?,
        };

        let mut native_callbacks = HashMap::new();
        let mut builder = TrayIconBuilder::new()
            .with_tooltip(&config.tooltip)
            .with_icon(icon);

        let initial_items = config
            .menu_builder
            .as_ref()
            .map(|builder| builder())
            .unwrap_or_else(|| config.menu_items.clone());

        // AppIndicator says nothing of clicks and shows no icon without a menu,
        // so on Linux the menu is the system's own whatever the mode.
        let native = cfg!(x11) || config.menu_mode == TrayMenuMode::Native;
        if native && !initial_items.is_empty() {
            builder =
                builder.with_menu(Box::new(native_menu(&initial_items, &mut native_callbacks)));
        }

        let proxy_tray = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |ev| {
            let _ = proxy_tray.send_event(TrayUserEvent::Tray(ev));
        }));

        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev| {
            let _ = proxy.send_event(TrayUserEvent::Menu(ev));
        })));

        let tray = builder
            .build()
            .map_err(|error| eprintln!("sagui: no tray icon: {error}"))
            .ok()?;
        #[cfg(x11)]
        let menu_shape = linux::shape(&initial_items);
        let cached_tooltip = config
            .tooltip_signal
            .map(|signal| signal.get_untracked())
            .unwrap_or_else(|| config.tooltip.clone());
        let _ = tray.set_tooltip(Some(&cached_tooltip));
        Some(Self {
            tray,
            menu_mode: config.menu_mode,
            menu_items: initial_items,
            menu_builder: config.menu_builder,
            tooltip_signal: config.tooltip_signal,
            tooltip_source: config.tooltip_source,
            cached_tooltip,
            native_callbacks,
            disambiguator: TrayClickDisambiguator::new(),
            on_click: config.on_click,
            on_double_click: config.on_double_click,
            on_menu_opening: config.on_menu_opening,
            #[cfg(x11)]
            menu_shape,
            #[cfg(x11)]
            _gtk: gtk,
        })
    }

    /// Applies the explicit live tray model after the host is woken by reactive writes.
    /// Rendered menus use the latest snapshot; native OS menus remain creation-time
    /// structures, except on Linux, where a rendered menu is shown as a native one.
    pub fn sync_live_model(&mut self) {
        let next = match (self.tooltip_signal, &self.tooltip_source) {
            (Some(signal), _) => Some(signal.get_untracked()),
            (None, Some(source)) => Some(sagui_core::reactive::untracked(|| source.eval())),
            (None, None) => None,
        };
        if let Some(next) = next {
            if next != self.cached_tooltip {
                self.cached_tooltip = next;
                let _ = self.tray.set_tooltip(Some(&self.cached_tooltip));
            }
        }
        if let Some(builder) = &self.menu_builder {
            self.menu_items = builder();
            #[cfg(x11)]
            if self.menu_mode == TrayMenuMode::Rendered {
                let mut callbacks = HashMap::new();
                let menu = native_menu(&self.menu_items, &mut callbacks);
                let shape = linux::shape(&self.menu_items);
                if shape != self.menu_shape {
                    self.tray.set_menu(Some(Box::new(menu)));
                    self.menu_shape = shape;
                }
                // The ids follow the order, so these fit the menu that stayed.
                self.native_callbacks = callbacks;
            }
        }
    }

    pub fn handle_event(&mut self, event: TrayUserEvent) -> TrayHostAction {
        match event {
            TrayUserEvent::Shutdown | TrayUserEvent::Dispatch(_) | TrayUserEvent::ReactiveWake => {
                TrayHostAction::None
            }
            #[cfg(feature = "a11y")]
            TrayUserEvent::AccessKit(_) => TrayHostAction::None,
            TrayUserEvent::Menu(menu_ev) => {
                if let Some(cb) = self.native_callbacks.get(&menu_ev.id) {
                    cb();
                }
                TrayHostAction::None
            }
            TrayUserEvent::Tray(tray_ev) => match tray_ev {
                TrayIconEvent::Click {
                    button: MouseButton::Right,
                    button_state: MouseButtonState::Up,
                    position,
                    ..
                } => {
                    if self.menu_mode == TrayMenuMode::Rendered && !self.menu_items.is_empty() {
                        let allow = self.on_menu_opening.as_mut().map(|f| f()).unwrap_or(true);
                        if allow {
                            return TrayHostAction::OpenRenderedMenu {
                                screen_x: position.x,
                                screen_y: position.y,
                                items: self.menu_items.clone(),
                                live_items: self.menu_builder.clone(),
                            };
                        }
                    }
                    TrayHostAction::None
                }
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    if self.on_double_click.is_none() {
                        self.disambiguator.reset();
                        if let Some(cb) = &mut self.on_click {
                            cb();
                        }
                    } else if self.disambiguator.on_primary_release() {
                        // Immediate fallback when no OS timer is armed yet.
                        if self.disambiguator.on_double_click_time_elapsed()
                            && let Some(cb) = &mut self.on_click
                        {
                            cb();
                        }
                    }
                    TrayHostAction::None
                }
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    if let Some(cb) = &mut self.on_double_click {
                        self.disambiguator.on_primary_double_click();
                        cb();
                    }
                    TrayHostAction::None
                }
                _ => TrayHostAction::None,
            },
        }
    }
}

fn native_menu(items: &[TrayMenuItem], callbacks: &mut HashMap<MenuId, Rc<dyn Fn()>>) -> Menu {
    let menu = Menu::new();
    append_native_items(&menu, items, callbacks);
    menu
}

#[cfg(x11)]
mod linux {
    use super::TrayMenuItem;
    use std::fmt::Write;

    /// GTK running, and the library AppIndicator is in, which the crate loading
    /// it later would panic without.
    pub(super) fn start() -> Result<crate::gtk_loop::GtkLoop, String> {
        let found = [c"libayatana-appindicator3.so.1", c"libappindicator3.so.1"]
            .iter()
            // SAFETY: a name ending in zero; the library is one tray-icon loads anyway.
            .any(|name| !unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY) }.is_null());
        if !found {
            return Err("libayatana-appindicator3 is not installed".to_owned());
        }
        crate::gtk_loop::start()
    }

    /// Everything of a menu that is seen.
    pub(super) fn shape(items: &[TrayMenuItem]) -> String {
        let mut out = String::new();
        add(items, &mut out);
        out
    }

    fn add(items: &[TrayMenuItem], out: &mut String) {
        for item in items {
            match item {
                TrayMenuItem::Action { label, enabled, .. } => {
                    let _ = write!(out, "{enabled}{label:?};");
                }
                TrayMenuItem::Submenu {
                    label,
                    enabled,
                    items,
                } => {
                    let _ = write!(out, "{enabled}{label:?}(");
                    add(items, out);
                    out.push(')');
                }
                _ => out.push('-'),
            }
        }
    }
}

/// Recursively appends `TrayMenuItem`s (including nested submenus) to a `muda::Menu`.
fn append_native_items(
    menu: &Menu,
    items: &[TrayMenuItem],
    callbacks: &mut HashMap<MenuId, Rc<dyn Fn()>>,
) {
    for item in items {
        // handles every TrayMenuItem
        match item {
            TrayMenuItem::Separator => {
                let _ = menu.append(&PredefinedMenuItem::separator());
            }
            TrayMenuItem::Action {
                label,
                enabled,
                on_click,
            } => {
                let id = callbacks.len().to_string();
                let mi = MudaItem::with_id(id, label, *enabled, None);
                callbacks.insert(mi.id().clone(), on_click.clone());
                let _ = menu.append(&mi);
            }
            TrayMenuItem::Submenu {
                label,
                enabled,
                items: children,
            } => {
                let sub = build_native_submenu(label, *enabled, children, callbacks);
                let _ = menu.append(&sub);
            }
            _ => debug_assert!(false, "a new TrayMenuItem is not handled here"),
        }
    }
}

fn build_native_submenu(
    label: &str,
    enabled: bool,
    items: &[TrayMenuItem],
    callbacks: &mut HashMap<MenuId, Rc<dyn Fn()>>,
) -> Submenu {
    let sub = Submenu::new(label, enabled);
    for item in items {
        // handles every TrayMenuItem
        match item {
            TrayMenuItem::Separator => {
                let _ = sub.append(&PredefinedMenuItem::separator());
            }
            TrayMenuItem::Action {
                label,
                enabled,
                on_click,
            } => {
                let id = callbacks.len().to_string();
                let mi = MudaItem::with_id(id, label, *enabled, None);
                callbacks.insert(mi.id().clone(), on_click.clone());
                let _ = sub.append(&mi);
            }
            TrayMenuItem::Submenu {
                label,
                enabled,
                items: children,
            } => {
                let child_sub = build_native_submenu(label, *enabled, children, callbacks);
                let _ = sub.append(&child_sub);
            }
            _ => debug_assert!(false, "a new TrayMenuItem is not handled here"),
        }
    }
    sub
}

/// Generates a crisp 32x32 blue rounded-badge fallback icon so tray apps work with zero asset files.
fn default_sagui_icon() -> Option<Icon> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    let c = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * size + x) * 4;
            if dist <= 13.5 {
                // Blue badge (#3B82F6) with white inner dot.
                if dist <= 5.0 {
                    rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
                } else {
                    rgba[idx..idx + 4].copy_from_slice(&[59, 130, 246, 255]);
                }
            }
        }
    }
    Icon::from_rgba(rgba, size as u32, size as u32).ok()
}
