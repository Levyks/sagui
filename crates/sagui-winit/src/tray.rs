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
    cached_tooltip: String,
    native_callbacks: HashMap<MenuId, Rc<dyn Fn()>>,
    disambiguator: TrayClickDisambiguator,
    on_click: Option<Box<dyn FnMut()>>,
    on_double_click: Option<Box<dyn FnMut()>>,
    on_menu_opening: Option<Box<dyn FnMut() -> bool>>,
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
        let icon = match config.icon_rgba {
            Some((rgba, w, h)) => Icon::from_rgba(rgba, w, h).ok()?,
            None => default_sagui_icon()?,
        };

        let mut native_callbacks = HashMap::new();
        let mut builder = TrayIconBuilder::new()
            .with_tooltip(&config.tooltip)
            .with_icon(icon);

        if config.menu_mode == TrayMenuMode::Native && !config.menu_items.is_empty() {
            let menu = Menu::new();
            append_native_items(&menu, &config.menu_items, &mut native_callbacks);
            builder = builder.with_menu(Box::new(menu));
        }

        let proxy_tray = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |ev| {
            let _ = proxy_tray.send_event(TrayUserEvent::Tray(ev));
        }));

        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev| {
            let _ = proxy.send_event(TrayUserEvent::Menu(ev));
        })));

        let tray = builder.build().ok()?;

        let initial_items = config
            .menu_builder
            .as_ref()
            .map(|builder| builder())
            .unwrap_or_else(|| config.menu_items.clone());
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
            cached_tooltip,
            native_callbacks,
            disambiguator: TrayClickDisambiguator::new(),
            on_click: config.on_click,
            on_double_click: config.on_double_click,
            on_menu_opening: config.on_menu_opening,
        })
    }

    /// Applies the explicit live tray model after the host is woken by reactive writes.
    /// Rendered menus use the latest snapshot; native OS menus remain creation-time structures.
    pub fn sync_live_model(&mut self) {
        if let Some(signal) = self.tooltip_signal {
            let next = signal.get_untracked();
            if next != self.cached_tooltip {
                self.cached_tooltip = next;
                let _ = self.tray.set_tooltip(Some(&self.cached_tooltip));
            }
        }
        if let Some(builder) = &self.menu_builder {
            self.menu_items = builder();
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
                let mi = MudaItem::new(label, *enabled, None);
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
                let mi = MudaItem::new(label, *enabled, None);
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
