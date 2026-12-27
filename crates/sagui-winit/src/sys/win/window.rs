//! A window and what it is made with.

use super::dpi::{PhysicalPosition, PhysicalSize, Position, Size};
use super::error::OsError;
use super::event::KeyEvent;
use super::keyboard::ModifiersState;
use super::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    Win32WindowHandle, WindowHandle,
};
use super::{drop, ime, proc, theme};
use std::num::NonZeroIsize;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow, RDW_INTERNALPAINT,
    RedrawWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, ReleaseCapture, SendInput, VK_MENU,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateIcon, CreateWindowExW, DestroyIcon,
    DestroyWindow, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GWL_EXSTYLE,
    GWL_STYLE, GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, ICON_SMALL,
    IDC_APPSTARTING, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_NO, IDC_SIZEALL, IDC_SIZENESW,
    IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, IDC_WAIT, IsIconic, IsWindowVisible, IsZoomed,
    LoadCursorW, PostMessageW, RegisterClassExW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SendMessageW, SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, WM_NCLBUTTONDOWN, WM_SETICON, WNDCLASSEXW, WS_CAPTION,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPEDWINDOW, WS_SIZEBOX, WS_SYSMENU,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub(super) isize);

impl From<WindowId> for u64 {
    fn from(id: WindowId) -> Self {
        id.0 as u64
    }
}

impl From<u64> for WindowId {
    fn from(id: u64) -> Self {
        Self(id as isize)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WindowLevel {
    #[default]
    Normal,
    AlwaysOnTop,
}

/// Over the whole of a monitor, the one the window is on if it names none.
#[derive(Debug, Clone, PartialEq)]
pub enum Fullscreen {
    Borderless(Option<MonitorHandle>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserAttentionType {
    Critical,
    Informational,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeDirection {
    East,
    North,
    NorthEast,
    NorthWest,
    South,
    SouthEast,
    SouthWest,
    West,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CursorIcon {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    Move,
    NotAllowed,
    Wait,
    Progress,
    NsResize,
    EwResize,
    NeswResize,
    NwseResize,
    Grab,
    Grabbing,
}

impl CursorIcon {
    /// A cursor of the system, which is never freed.
    fn load(self) -> isize {
        let name = match self {
            Self::Default => IDC_ARROW,
            Self::Pointer => IDC_HAND,
            Self::Text => IDC_IBEAM,
            Self::Crosshair => IDC_CROSS,
            Self::Move | Self::Grab | Self::Grabbing => IDC_SIZEALL,
            Self::NotAllowed => IDC_NO,
            Self::Wait => IDC_WAIT,
            Self::Progress => IDC_APPSTARTING,
            Self::NsResize => IDC_SIZENS,
            Self::EwResize => IDC_SIZEWE,
            Self::NeswResize => IDC_SIZENESW,
            Self::NwseResize => IDC_SIZENWSE,
        };
        // SAFETY: the name of a cursor of the system.
        unsafe { LoadCursorW(null_mut(), name) as isize }
    }
}

/// A picture for a window, in RGBA.
#[derive(Debug, Clone)]
pub struct Icon {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

/// The bytes are not those of a picture of that size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadIcon;

impl Icon {
    pub fn from_rgba(rgba: Vec<u8>, width: u32, height: u32) -> Result<Self, BadIcon> {
        let bytes = u64::from(width) * u64::from(height) * 4;
        if bytes == 0 || bytes != rgba.len() as u64 {
            return Err(BadIcon);
        }
        Ok(Self {
            rgba,
            width,
            height,
        })
    }

    /// Zero if Windows does not take it.
    fn load(mut self) -> isize {
        let mut mask = Vec::with_capacity(self.rgba.len() / 4);
        for pixel in self.rgba.as_chunks_mut::<4>().0 {
            mask.push(!pixel[3]);
            pixel.swap(0, 2);
        }
        // SAFETY: both have a value for each pixel, and are copied.
        unsafe {
            CreateIcon(
                null_mut(),
                self.width as i32,
                self.height as i32,
                1,
                32,
                mask.as_ptr(),
                self.rgba.as_ptr(),
            ) as isize
        }
    }
}

#[derive(Debug, Clone)]
pub struct WindowAttributes {
    pub title: String,
    pub inner_size: Option<Size>,
    pub min_inner_size: Option<Size>,
    pub max_inner_size: Option<Size>,
    pub position: Option<Position>,
    pub resizable: bool,
    pub decorations: bool,
    pub visible: bool,
    pub active: bool,
    pub maximized: bool,
    pub fullscreen: Option<Fullscreen>,
    pub window_level: WindowLevel,
    pub window_icon: Option<Icon>,
    /// `None` follows the system.
    pub preferred_theme: Option<Theme>,
    pub skip_taskbar: bool,
}

impl Default for WindowAttributes {
    fn default() -> Self {
        Self {
            title: String::new(),
            inner_size: None,
            min_inner_size: None,
            max_inner_size: None,
            position: None,
            resizable: true,
            decorations: true,
            visible: true,
            active: true,
            maximized: false,
            fullscreen: None,
            window_level: WindowLevel::Normal,
            window_icon: None,
            preferred_theme: None,
            skip_taskbar: false,
        }
    }
}

impl WindowAttributes {
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    pub fn with_inner_size(mut self, size: impl Into<Size>) -> Self {
        self.inner_size = Some(size.into());
        self
    }
    pub fn with_min_inner_size(mut self, size: impl Into<Size>) -> Self {
        self.min_inner_size = Some(size.into());
        self
    }
    pub fn with_max_inner_size(mut self, size: impl Into<Size>) -> Self {
        self.max_inner_size = Some(size.into());
        self
    }
    pub fn with_position(mut self, position: impl Into<Position>) -> Self {
        self.position = Some(position.into());
        self
    }
    pub fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }
    pub fn with_decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }
    pub fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
    /// Whether showing the window takes the focus.
    pub fn with_active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    pub fn with_fullscreen(mut self, fullscreen: Option<Fullscreen>) -> Self {
        self.fullscreen = fullscreen;
        self
    }
    pub fn with_window_level(mut self, level: WindowLevel) -> Self {
        self.window_level = level;
        self
    }
    pub fn with_window_icon(mut self, icon: Option<Icon>) -> Self {
        self.window_icon = icon;
        self
    }
    pub fn with_theme(mut self, theme: Option<Theme>) -> Self {
        self.preferred_theme = theme;
        self
    }
    pub fn with_skip_taskbar(mut self, skip: bool) -> Self {
        self.skip_taskbar = skip;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorHandle(isize);

impl MonitorHandle {
    pub(super) fn all() -> Vec<Self> {
        unsafe extern "system" fn each(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            all: LPARAM,
        ) -> i32 {
            // SAFETY: the vector below, which lives through the call.
            unsafe { (*(all as *mut Vec<MonitorHandle>)).push(MonitorHandle(monitor as isize)) };
            1
        }
        let mut all = Vec::new();
        // SAFETY: `each` gets the vector for the length of the call.
        unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &raw mut all as LPARAM) };
        all
    }

    pub(super) fn primary() -> Self {
        // SAFETY: the primary monitor is the one with the origin.
        Self(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) as isize })
    }

    pub(super) fn info(self) -> MONITORINFO {
        // SAFETY: plain data, which the call fills in; its size goes with it.
        unsafe {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..std::mem::zeroed()
            };
            GetMonitorInfoW(self.0 as HMONITOR, &mut info);
            info
        }
    }

    pub fn position(&self) -> PhysicalPosition<i32> {
        let rect = self.info().rcMonitor;
        PhysicalPosition::new(rect.left, rect.top)
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        size_of_rect(&self.info().rcMonitor)
    }

    pub fn scale_factor(&self) -> f64 {
        let (mut x, mut y) = (96, 96);
        // SAFETY: both live through the call.
        unsafe { GetDpiForMonitor(self.0 as HMONITOR, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
        f64::from(x) / 96.0
    }
}

pub(super) fn size_of_rect(rect: &RECT) -> PhysicalSize<u32> {
    PhysicalSize::new(
        (rect.right - rect.left).max(0) as u32,
        (rect.bottom - rect.top).max(0) as u32,
    )
}

/// How far composing a text has got.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Composing {
    No,
    Started,
    Shown,
}

/// What a window remembers.
pub(super) struct Props {
    pub scale: f64,
    pub min: Option<Size>,
    pub max: Option<Size>,
    pub decorations: bool,
    pub resizable: bool,
    pub level: WindowLevel,
    pub skip_taskbar: bool,
    pub fullscreen: Option<Fullscreen>,
    /// To be maximized once it is shown.
    pub maximize: bool,
    /// Showing it takes the focus.
    pub active: bool,
    pub cursor: isize,
    pub icon: isize,
    pub preferred: Option<Theme>,
    pub theme: Theme,
    pub ime: bool,
    pub composing: Composing,
    /// Buttons held, for as long as which the window has the mouse.
    pub buttons: u32,
    /// The pointer is over the window.
    pub inside: bool,
    pub pointer: Option<(i32, i32)>,
    pub modifiers: ModifiersState,
    /// Keys held, by their number, to be let go when the focus leaves.
    pub held: Vec<(u16, KeyEvent)>,
    /// The first half of a character that came in two presses.
    pub half: Option<u16>,
    /// The window is the active one, and has the keyboard itself.
    pub frame_active: bool,
    pub has_keyboard: bool,
    pub focused: bool,
    /// Dragged by the application, which gets the release afterwards.
    pub dragged: bool,
    #[cfg(feature = "a11y")]
    pub access: Option<Access>,
}

/// Answers a message, or leaves it to the window.
#[cfg(feature = "a11y")]
pub(crate) type Access = Arc<dyn Fn(u32, WPARAM, LPARAM) -> Option<isize> + Send + Sync>;

pub(super) struct State {
    window: AtomicIsize,
    props: Mutex<Props>,
}

impl State {
    pub fn window(&self) -> HWND {
        self.window.load(Ordering::Acquire) as HWND
    }

    pub fn set_window(&self, window: HWND) {
        self.window.store(window as isize, Ordering::Release);
    }

    /// Reads or changes what it remembers. `f` calls nothing of Windows, which could
    /// come back here.
    pub fn with<R>(&self, f: impl FnOnce(&mut Props) -> R) -> R {
        f(&mut self.props.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn styles(&self) -> (u32, u32) {
        self.with(|p| {
            // Without decorations too: the frame is taken away in `WM_NCCALCSIZE`, and
            // the window keeps its shadow, its animations and snapping.
            let mut style = WS_CLIPSIBLINGS
                | WS_CLIPCHILDREN
                | WS_CAPTION
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX;
            if p.resizable {
                style |= WS_SIZEBOX;
            }
            if p.fullscreen.is_some() {
                style &= !WS_OVERLAPPEDWINDOW;
            }
            let mut ex = WS_EX_WINDOWEDGE;
            ex |= if p.skip_taskbar {
                WS_EX_TOOLWINDOW
            } else {
                WS_EX_APPWINDOW
            };
            if p.level == WindowLevel::AlwaysOnTop {
                ex |= WS_EX_TOPMOST;
            }
            (style, ex)
        })
    }

    /// The size of the window around content of `size`.
    pub fn outer(&self, size: PhysicalSize<u32>, dpi: u32) -> (i32, i32) {
        let (style, ex) = self.styles();
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: size.width as i32,
            bottom: size.height as i32,
        };
        if self.with(|p| p.decorations && p.fullscreen.is_none()) {
            // SAFETY: the rectangle lives through the call.
            unsafe { AdjustWindowRectExForDpi(&mut rect, style, 0, ex, dpi) };
        }
        (rect.right - rect.left, rect.bottom - rect.top)
    }
}

pub struct Window {
    pub(super) state: Arc<State>,
}

impl Window {
    pub fn default_attributes() -> WindowAttributes {
        WindowAttributes::default()
    }

    /// Has `answer` asked for the messages that are of interest to screen readers.
    #[cfg(feature = "a11y")]
    pub(crate) fn set_access(&self, answer: Access) {
        self.state.with(|p| p.access = Some(answer));
    }

    pub(super) fn new(attributes: WindowAttributes) -> Result<Self, OsError> {
        let theme = attributes.preferred_theme.unwrap_or_else(theme::system);
        let state = Arc::new(State {
            window: AtomicIsize::new(0),
            props: Mutex::new(Props {
                scale: 1.0,
                min: attributes.min_inner_size,
                max: attributes.max_inner_size,
                decorations: attributes.decorations,
                resizable: attributes.resizable,
                level: attributes.window_level,
                skip_taskbar: attributes.skip_taskbar,
                fullscreen: None,
                maximize: attributes.maximized,
                active: attributes.active,
                cursor: CursorIcon::Default.load(),
                icon: attributes.window_icon.map_or(0, Icon::load),
                preferred: attributes.preferred_theme,
                theme,
                ime: true,
                composing: Composing::No,
                buttons: 0,
                inside: false,
                pointer: None,
                modifiers: ModifiersState::default(),
                held: Vec::new(),
                half: None,
                frame_active: false,
                has_keyboard: false,
                focused: false,
                dragged: false,
                #[cfg(feature = "a11y")]
                access: None,
            }),
        });
        let (class, title) = (super::wide("sagui window"), super::wide(&attributes.title));
        let (style, ex) = state.styles();
        // SAFETY: the strings live through the calls. The window gets a count of the
        // state in `WM_NCCREATE`, and gives it back in `WM_NCDESTROY`.
        let window = unsafe {
            let instance = GetModuleHandleW(null());
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc::answer),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            });
            CreateWindowExW(
                ex,
                class.as_ptr(),
                title.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                null_mut(),
                null_mut(),
                instance,
                Arc::as_ptr(&state).cast(),
            )
        };
        if window.is_null() {
            return Err(OsError::last());
        }
        let this = Self { state };
        // On its monitor first, which says how large a pixel is.
        if let Some(position) = attributes.position {
            this.set_outer_position(position);
        }
        this.state.with(|p| p.scale = this_scale(window));
        if let Some(size) = attributes.inner_size {
            this.resize(size);
        }
        theme::paint_title_bar(window, theme);
        let icon = this.state.with(|p| p.icon);
        if icon != 0 {
            // SAFETY: an icon of this process, freed after the window.
            unsafe { SendMessageW(window, WM_SETICON, ICON_SMALL as WPARAM, icon) };
        }
        drop::accept(window);
        if attributes.fullscreen.is_some() {
            this.fill_monitor(attributes.fullscreen);
        }
        if attributes.visible {
            this.set_visible(true);
        }
        Ok(this)
    }

    pub(crate) fn hwnd(&self) -> HWND {
        self.state.window()
    }

    pub fn id(&self) -> WindowId {
        WindowId(self.hwnd() as isize)
    }

    pub fn scale_factor(&self) -> f64 {
        self.state.with(|p| p.scale)
    }

    /// Draws a frame when the other messages are answered.
    pub fn request_redraw(&self) {
        // SAFETY: a window of this process. It only marks it.
        unsafe { RedrawWindow(self.hwnd(), null(), null_mut(), RDW_INTERNALPAINT) };
    }

    pub fn inner_size(&self) -> PhysicalSize<u32> {
        size_of_rect(&self.client())
    }

    pub(super) fn client(&self) -> RECT {
        let mut rect = RECT::default();
        // SAFETY: the rectangle lives through the call.
        unsafe { GetClientRect(self.hwnd(), &mut rect) };
        rect
    }

    fn bounds(&self) -> RECT {
        let mut rect = RECT::default();
        // SAFETY: the rectangle lives through the call.
        unsafe { GetWindowRect(self.hwnd(), &mut rect) };
        rect
    }

    pub fn outer_size(&self) -> PhysicalSize<u32> {
        size_of_rect(&self.bounds())
    }

    pub fn outer_position(&self) -> Result<PhysicalPosition<i32>, OsError> {
        let rect = self.bounds();
        Ok(PhysicalPosition::new(rect.left, rect.top))
    }

    pub fn inner_position(&self) -> Result<PhysicalPosition<i32>, OsError> {
        let mut point = POINT { x: 0, y: 0 };
        // SAFETY: the point lives through the call.
        unsafe { ClientToScreen(self.hwnd(), &mut point) };
        Ok(PhysicalPosition::new(point.x, point.y))
    }

    pub fn set_outer_position(&self, position: impl Into<Position>) {
        let at = position.into().to_physical::<i32>(self.scale_factor());
        self.place(at.x, at.y, 0, 0, SWP_NOSIZE);
    }

    fn place(&self, x: i32, y: i32, width: i32, height: i32, flags: u32) {
        let flags = flags | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: a window of this process.
        unsafe { SetWindowPos(self.hwnd(), null_mut(), x, y, width, height, flags) };
    }

    fn resize(&self, size: Size) {
        let size = size.to_physical::<u32>(self.scale_factor());
        let (width, height) = self.state.outer(size, dpi_of(self.hwnd()));
        self.place(0, 0, width, height, SWP_NOMOVE);
    }

    pub fn request_inner_size(&self, size: impl Into<Size>) -> Option<PhysicalSize<u32>> {
        if self.is_maximized() {
            self.set_maximized(false);
        }
        self.resize(size.into());
        None
    }

    pub fn set_title(&self, title: &str) {
        let title = super::wide(title);
        // SAFETY: the string lives through the call.
        unsafe { SetWindowTextW(self.hwnd(), title.as_ptr()) };
    }

    pub fn title(&self) -> String {
        // SAFETY: the buffer is as long as the call is told.
        unsafe {
            let mut text = vec![0; GetWindowTextLengthW(self.hwnd()) as usize + 1];
            let read = GetWindowTextW(self.hwnd(), text.as_mut_ptr(), text.len() as i32);
            String::from_utf16_lossy(&text[..read.max(0) as usize])
        }
    }

    fn show(&self, how: i32) {
        // SAFETY: a window of this process.
        unsafe { ShowWindow(self.hwnd(), how) };
    }

    pub fn set_visible(&self, visible: bool) {
        let how = self.state.with(|p| {
            // Only the first showing leaves the focus alone.
            let active = std::mem::replace(&mut p.active, true);
            match visible {
                false => SW_HIDE,
                true if std::mem::take(&mut p.maximize) => SW_MAXIMIZE,
                true if active => SW_SHOW,
                true => SW_SHOWNOACTIVATE,
            }
        });
        self.show(how);
    }

    pub fn is_visible(&self) -> Option<bool> {
        // SAFETY: it only asks.
        Some(unsafe { IsWindowVisible(self.hwnd()) != 0 })
    }

    pub fn is_minimized(&self) -> Option<bool> {
        // SAFETY: it only asks.
        Some(unsafe { IsIconic(self.hwnd()) != 0 })
    }

    pub fn is_maximized(&self) -> bool {
        // SAFETY: it only asks.
        self.state.with(|p| p.maximize) || unsafe { IsZoomed(self.hwnd()) != 0 }
    }

    pub fn set_minimized(&self, minimized: bool) {
        if minimized {
            self.show(SW_MINIMIZE);
        } else if self.is_minimized() == Some(true) {
            self.show(SW_RESTORE);
        }
    }

    pub fn set_maximized(&self, maximized: bool) {
        if self.is_visible() != Some(true) {
            self.state.with(|p| p.maximize = maximized);
        } else if maximized != self.is_maximized() {
            self.show(if maximized { SW_MAXIMIZE } else { SW_RESTORE });
        }
    }

    pub fn fullscreen(&self) -> Option<Fullscreen> {
        self.state.with(|p| p.fullscreen.clone())
    }

    /// For the life of the window: nothing in sagui goes back.
    fn fill_monitor(&self, fullscreen: Option<Fullscreen>) {
        let monitor = match &fullscreen {
            Some(Fullscreen::Borderless(Some(monitor))) => *monitor,
            _ => self.monitor(),
        };
        self.state.with(|p| p.fullscreen = fullscreen);
        let (style, ex) = self.state.styles();
        // SAFETY: styles of a window of this process.
        unsafe {
            SetWindowLongPtrW(self.hwnd(), GWL_STYLE, style as isize);
            SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, ex as isize);
        }
        let (at, size) = (monitor.position(), monitor.size());
        let (width, height) = (size.width as i32, size.height as i32);
        self.place(at.x, at.y, width, height, SWP_FRAMECHANGED);
    }

    fn monitor(&self) -> MonitorHandle {
        // SAFETY: it only asks.
        MonitorHandle(unsafe { MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONEAREST) as isize })
    }

    pub fn current_monitor(&self) -> Option<MonitorHandle> {
        Some(self.monitor())
    }

    pub fn primary_monitor(&self) -> Option<MonitorHandle> {
        Some(MonitorHandle::primary())
    }

    /// The theme the title bar is painted in.
    pub fn theme(&self) -> Option<Theme> {
        Some(self.state.with(|p| p.theme))
    }

    /// `None` follows the system.
    pub fn set_theme(&self, theme: Option<Theme>) {
        let shown = theme.unwrap_or_else(theme::system);
        self.state.with(|p| (p.preferred, p.theme) = (theme, shown));
        theme::paint_title_bar(self.hwnd(), shown);
    }

    pub fn set_cursor(&self, cursor: CursorIcon) {
        let cursor = cursor.load();
        let inside = self.state.with(|p| {
            p.cursor = cursor;
            p.inside
        });
        if inside {
            // SAFETY: a cursor of the system.
            unsafe { SetCursor(cursor as _) };
        }
    }

    pub fn has_focus(&self) -> bool {
        self.state.with(|p| p.focused)
    }

    /// Brings the window to the front.
    pub fn focus_window(&self) {
        let window = self.hwnd();
        // SAFETY: a window of this process, and two well-formed inputs.
        unsafe {
            let hidden = IsWindowVisible(window) == 0 || IsIconic(window) != 0;
            if hidden || GetForegroundWindow() == window {
                return;
            }
            // Windows lets a program take the front only if it had the last input.
            let alt = |flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_MENU,
                        wScan: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let press = [alt(0), alt(KEYEVENTF_KEYUP)];
            SendInput(2, press.as_ptr(), size_of::<INPUT>() as i32);
            SetForegroundWindow(window);
        }
    }

    /// Flashes the button in the taskbar until the window is looked at; `None` stops it.
    pub fn request_user_attention(&self, how: Option<UserAttentionType>) {
        let (flags, times) = match how {
            None => (0, 0),
            Some(UserAttentionType::Critical) => (3 | FLASHW_TIMERNOFG, u32::MAX),
            Some(UserAttentionType::Informational) => (FLASHW_TRAY, 0),
        };
        // SAFETY: the description lives through the call, and its size goes with it.
        unsafe {
            FlashWindowEx(&FLASHWINFO {
                cbSize: size_of::<FLASHWINFO>() as u32,
                hwnd: self.hwnd(),
                dwFlags: flags,
                uCount: times,
                dwTimeout: 0,
            })
        };
    }

    /// Goes on as if the user had pressed `part` of the frame.
    fn press_frame(&self, part: u32) {
        let mut at = POINT { x: 0, y: 0 };
        self.state.with(|p| p.dragged = true);
        // SAFETY: the point lives through the call, and the message has no pointers.
        unsafe {
            GetCursorPos(&mut at);
            ReleaseCapture();
            let at = (at.x as u16 as isize) | ((at.y as u16 as isize) << 16);
            PostMessageW(self.hwnd(), WM_NCLBUTTONDOWN, part as WPARAM, at);
        }
    }

    pub fn drag_window(&self) -> Result<(), OsError> {
        self.press_frame(HTCAPTION);
        Ok(())
    }

    pub fn drag_resize_window(&self, direction: ResizeDirection) -> Result<(), OsError> {
        self.press_frame(match direction {
            ResizeDirection::East => HTRIGHT,
            ResizeDirection::North => HTTOP,
            ResizeDirection::NorthEast => HTTOPRIGHT,
            ResizeDirection::NorthWest => HTTOPLEFT,
            ResizeDirection::South => HTBOTTOM,
            ResizeDirection::SouthEast => HTBOTTOMRIGHT,
            ResizeDirection::SouthWest => HTBOTTOMLEFT,
            ResizeDirection::West => HTLEFT,
        });
        Ok(())
    }

    pub fn set_ime_allowed(&self, allowed: bool) {
        self.state.with(|p| p.ime = allowed);
        ime::allow(self.hwnd(), allowed);
    }

    /// Where the text is, for the list of candidates to open beside it.
    pub fn set_ime_cursor_area(&self, position: impl Into<Position>, size: impl Into<Size>) {
        let scale = self.scale_factor();
        let at = position.into().to_physical::<i32>(scale);
        let size = size.into().to_physical::<i32>(scale);
        ime::place(
            self.hwnd(),
            RECT {
                left: at.x,
                top: at.y,
                right: at.x + size.width,
                bottom: at.y + size.height,
            },
        );
    }
}

impl std::ops::Drop for Window {
    fn drop(&mut self) {
        let window = self.hwnd();
        // SAFETY: a window is destroyed on the thread that made it, once: this is its
        // only owner, and other threads ask that one for it.
        unsafe {
            let icon = self.state.with(|p| p.icon);
            if GetWindowThreadProcessId(window, null_mut()) == GetCurrentThreadId() {
                DestroyWindow(window);
                if icon != 0 {
                    DestroyIcon(icon as _);
                }
            } else {
                PostMessageW(window, proc::DESTROY, 0, 0);
            }
        }
    }
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let window = NonZeroIsize::new(self.hwnd() as isize).ok_or(HandleError::Unavailable)?;
        let mut handle = Win32WindowHandle::new(window);
        // SAFETY: the program's own module.
        handle.hinstance = NonZeroIsize::new(unsafe { GetModuleHandleW(null()) as isize });
        // SAFETY: the window lives as long as `self`.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

fn dpi_of(window: HWND) -> u32 {
    // SAFETY: it only asks. Zero is a window that is gone.
    match unsafe { GetDpiForWindow(window) } {
        0 => 96,
        dpi => dpi,
    }
}

fn this_scale(window: HWND) -> f64 {
    f64::from(dpi_of(window)) / 96.0
}

/// The state a new window is given, from what `CreateWindowExW` was called with.
pub(super) unsafe fn given(create: *const CREATESTRUCTW) -> *const State {
    // SAFETY: as the caller says, `create` is that of `WM_NCCREATE`.
    unsafe { (*create).lpCreateParams as *const State }
}
