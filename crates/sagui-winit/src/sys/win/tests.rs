//! Messages of Windows to windows that are never shown.

use super::application::ApplicationHandler;
use super::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use super::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use super::keyboard::{Key, NamedKey};
use super::window::{Icon, Window, WindowId};
use web_time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ActivateKeyboardLayout, GetKeyboardLayoutList, MAPVK_VK_TO_CHAR, MapVirtualKeyExW,
    SetKeyboardState, VK_CONTROL, VK_F5, VK_RETURN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SendMessageW, WM_CHAR, WM_CLOSE, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCACTIVATE, WM_SETFOCUS,
};

struct Log {
    window: Option<Window>,
    events: Vec<WindowEvent>,
    user: Vec<u32>,
    script: fn(&mut Log, usize, HWND) -> bool,
    step: usize,
    until: Instant,
}

impl ApplicationHandler<u32> for Log {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let icon = Icon::from_rgba(vec![255; 32 * 32 * 4], 32, 32).unwrap();
        let attributes = Window::default_attributes()
            .with_visible(false)
            .with_window_icon(Some(icon));
        self.window = Some(event_loop.create_window(attributes).unwrap());
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.events.push(event);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: u32) {
        self.user.push(event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        assert!(Instant::now() < self.until, "the script never ended");
        let window = self.window.as_ref().unwrap().hwnd();
        let (script, step) = (self.script, self.step);
        self.step += 1;
        if script(self, step, window) {
            event_loop.exit();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(1),
        ));
    }
}

fn run(script: fn(&mut Log, usize, HWND) -> bool) -> Log {
    // One at a time: a dead key waits for the next key of the whole program.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut event_loop = EventLoop::<u32>::with_user_event().build().unwrap();
    let mut log = Log {
        window: None,
        events: Vec::new(),
        user: Vec::new(),
        script,
        step: 0,
        until: Instant::now() + Duration::from_secs(10),
    };
    event_loop.run_app_on_demand(&mut log).unwrap();
    log
}

fn post(window: HWND, message: u32, w: WPARAM, l: LPARAM) {
    // SAFETY: messages without pointers.
    unsafe { PostMessageW(window, message, w, l) };
}

/// Sets which keys this thread takes for held.
fn hold(keys: &[u16]) {
    let mut held = [0_u8; 256];
    keys.iter().for_each(|key| held[usize::from(*key)] = 0x80);
    // SAFETY: the call reads 256 bytes.
    unsafe { SetKeyboardState(held.as_ptr()) };
}

/// The presses, as the key and the text.
fn presses(log: &Log) -> Vec<(Key, Option<String>)> {
    let pressed = |event: &WindowEvent| match event {
        WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
            Some((event.logical_key.clone(), event.text.clone()))
        }
        _ => None,
    };
    log.events.iter().filter_map(pressed).collect()
}

#[test]
fn keys_have_a_name_and_a_text() {
    let log = run(|_, step, window| {
        match step {
            0 => hold(&[]),
            1 => post(window, WM_KEYDOWN, usize::from(b'7'), 1),
            // Bits 30 and 31 say that it was down and goes up.
            2 => post(window, WM_KEYUP, usize::from(b'7'), 0xC000_0001),
            3 => post(window, WM_KEYDOWN, VK_RETURN.into(), 1),
            4 => post(window, WM_KEYDOWN, VK_F5.into(), 1),
            // Alt with numbers, and programs that type: no key goes with it.
            5 => post(window, WM_CHAR, 0xE9, 1),
            // An emoji in its two halves.
            6 => post(window, WM_CHAR, 0xD83D, 1),
            7 => post(window, WM_CHAR, 0xDE00, 1),
            _ => return step > 12,
        }
        false
    });
    let expected = [
        (Key::Character("7".into()), Some("7")),
        (Key::Named(NamedKey::Enter), Some("\r")),
        (Key::Named(NamedKey::F5), None),
        (Key::Unidentified, Some("é")),
        (Key::Unidentified, Some("😀")),
    ];
    let expected: Vec<_> = expected
        .into_iter()
        .map(|(key, text)| (key, text.map(str::to_owned)))
        .collect();
    assert_eq!(presses(&log), expected);
}

#[test]
fn a_shortcut_still_names_its_letter() {
    let log = run(|_, step, window| {
        match step {
            0 => hold(&[VK_CONTROL]),
            1 => post(window, WM_KEYDOWN, usize::from(b'C'), 1),
            2 => hold(&[VK_CONTROL, VK_SHIFT]),
            3 => post(window, WM_KEYDOWN, usize::from(b'C'), 1),
            4 => hold(&[]),
            _ => return step > 8,
        }
        false
    });
    let keys: Vec<Key> = presses(&log).into_iter().map(|(key, _)| key).collect();
    assert_eq!(
        keys,
        [Key::Character("c".into()), Key::Character("C".into())]
    );
    let told = log.events.iter().any(|event| {
        matches!(event, WindowEvent::ModifiersChanged(m)
            if m.state().control_key() && m.state().shift_key() && !m.state().alt_key())
    });
    assert!(told, "{:?}", log.events);
}

#[test]
fn keys_are_let_go_when_the_focus_leaves() {
    let log = run(|_, step, window| {
        // SAFETY: messages without pointers, as Windows sends them.
        let send = |message, w| unsafe { SendMessageW(window, message, w, 0) };
        match step {
            0 => hold(&[]),
            1 => {
                send(WM_NCACTIVATE, 1);
                send(WM_SETFOCUS, 0);
            }
            2 => post(window, WM_KEYDOWN, usize::from(b' '), 1),
            4 => {
                send(WM_KILLFOCUS, 0);
            }
            _ => return step > 7,
        }
        false
    });
    let space = |state, synthetic| {
        move |event: &WindowEvent| {
            matches!(event, WindowEvent::KeyboardInput { event, is_synthetic, .. }
                if event.logical_key == Key::Named(NamedKey::Space)
                    && event.state == state && *is_synthetic == synthetic)
        }
    };
    let at = |f: &dyn Fn(&WindowEvent) -> bool| log.events.iter().position(f);
    let focused = at(&|e| *e == WindowEvent::Focused(true)).unwrap();
    let pressed = at(&space(ElementState::Pressed, false)).unwrap();
    let released = at(&space(ElementState::Released, true)).unwrap();
    let left = at(&|e| *e == WindowEvent::Focused(false)).unwrap();
    assert!(focused < pressed && pressed < released && released < left);
}

#[test]
fn the_mouse_is_told_in_pixels_of_the_window() {
    let log = run(|_, step, window| {
        let at = |x: i16, y: i16| (x as u16 as isize) | ((y as u16 as isize) << 16);
        match step {
            1 => post(window, WM_MOUSEMOVE, 0, at(12, 34)),
            // It rests: Windows says so again.
            2 => post(window, WM_MOUSEMOVE, 0, at(12, 34)),
            3 => post(window, WM_LBUTTONDOWN, 1, at(12, 34)),
            // Held, and out of the window at the left.
            4 => post(window, WM_MOUSEMOVE, 1, at(-5, 34)),
            5 => post(window, WM_LBUTTONUP, 0, at(-5, 34)),
            6 => post(window, WM_MOUSEWHEEL, (-240_i16 as u16 as usize) << 16, 0),
            7 => post(window, WM_CLOSE, 0, 0),
            _ => return step > 11,
        }
        false
    });
    let places: Vec<_> = log
        .events
        .iter()
        .filter_map(|event| match event {
            WindowEvent::CursorMoved { position, .. } => Some((position.x, position.y)),
            _ => None,
        })
        .collect();
    assert_eq!(places, [(12.0, 34.0), (-5.0, 34.0)]);
    let buttons = |event: &&WindowEvent| {
        matches!(
            event,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                ..
            }
        )
    };
    assert_eq!(log.events.iter().filter(buttons).count(), 2);
    assert!(log.events.iter().any(|event| {
        matches!(event, WindowEvent::MouseWheel { delta, .. }
            if *delta == MouseScrollDelta::LineDelta(0.0, -2.0))
    }));
    assert!(log.events.contains(&WindowEvent::CloseRequested));
}

#[test]
fn events_of_other_threads_arrive_in_order_until_the_loop_is_gone() {
    let mut event_loop = EventLoop::<u32>::with_user_event().build().unwrap();
    let proxy = event_loop.create_proxy();
    let sender = proxy.clone();
    let thread = std::thread::spawn(move || (0..500).for_each(|i| sender.send_event(i).unwrap()));
    let mut log = Log {
        window: None,
        events: Vec::new(),
        user: Vec::new(),
        script: |log, _, _| log.user.len() == 500,
        step: 0,
        until: Instant::now() + Duration::from_secs(10),
    };
    event_loop.run_app_on_demand(&mut log).unwrap();
    thread.join().unwrap();
    assert!(log.user.iter().copied().eq(0..500));
    drop(event_loop);
    assert_eq!(proxy.send_event(7).unwrap_err().0, 7);
}

#[test]
#[should_panic = "from the application"]
fn a_panic_of_the_application_comes_out_of_the_loop() {
    run(|_, _, _| panic!("from the application"));
}

/// On the first layout of this computer that has a dead key, if there is one.
#[test]
fn a_dead_key_waits_for_the_next() {
    // SAFETY: the calls fill the list and change the layout of this thread alone.
    let dead = unsafe {
        let mut layouts = [std::ptr::null_mut(); 32];
        let count = GetKeyboardLayoutList(32, layouts.as_mut_ptr());
        layouts[..count as usize].iter().find_map(|layout| {
            let dead = (0xBA..=0xE2_u32)
                .find(|key| MapVirtualKeyExW(*key, MAPVK_VK_TO_CHAR, *layout) >> 31 == 1)?;
            ActivateKeyboardLayout(*layout, 0);
            Some(dead)
        })
    };
    let Some(dead) = dead else { return };
    DEAD.set(dead as usize);
    let log = run(|_, step, window| {
        match step {
            0 => hold(&[]),
            1 => post(window, WM_KEYDOWN, DEAD.get(), 1),
            2 => post(window, WM_KEYDOWN, usize::from(b' '), 1),
            _ => return step > 6,
        }
        false
    });
    let presses = presses(&log);
    assert_eq!(presses[0], (Key::Unidentified, None));
    let (key, text) = &presses[1];
    assert_eq!(*key, Key::Named(NamedKey::Space));
    assert!(text.as_ref().is_some_and(|text| text != " "), "{text:?}");
}

thread_local! {
    static DEAD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn the_icons_are_the_first_of_a_program_in_the_sizes_of_the_monitor() {
    use super::icon::Icons;
    use windows_sys::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_AS_DATAFILE, LoadLibraryExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    fn width(icon: isize) -> i32 {
        // SAFETY: plain data that the calls fill in, and the bitmaps are deleted.
        unsafe {
            let (mut info, mut bitmap): (ICONINFO, BITMAP) = std::mem::zeroed();
            assert_ne!(GetIconInfo(icon as _, &mut info), 0, "not an icon");
            let size = size_of::<BITMAP>() as i32;
            GetObjectW(info.hbmColor, size, (&raw mut bitmap).cast());
            DeleteObject(info.hbmColor);
            DeleteObject(info.hbmMask);
            bitmap.bmWidth
        }
    }

    // SAFETY: read as data, and never let go.
    let program = unsafe {
        let name = super::wide(r"C:\Windows\explorer.exe");
        LoadLibraryExW(
            name.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_AS_DATAFILE,
        )
    };
    assert!(!program.is_null());
    for (dpi, small, big) in [(96, 16, 32), (144, 24, 48), (192, 32, 64)] {
        let icons = Icons::of(program, dpi);
        assert_eq!(
            (width(icons.small), width(icons.big)),
            (small, big),
            "{dpi}"
        );
        icons.free();
    }
    // This test program has none.
    assert!(Icons::of_program(96) == Icons::default());
}

#[test]
fn an_icon_of_the_application_is_the_small_and_the_big_one() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, WM_DPICHANGED, WM_GETICON,
    };
    run(|_, _, window| {
        // SAFETY: a window of this thread; the rectangle lives through the call.
        unsafe {
            let of = |which: u32| SendMessageW(window, WM_GETICON, which as WPARAM, 0);
            let before = (of(ICON_SMALL), of(ICON_BIG));
            assert!(before.0 != 0 && before.1 != 0);
            let place = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: 300,
                bottom: 200,
            };
            let dpi = 144 | 144 << 16;
            SendMessageW(window, WM_DPICHANGED, dpi, &raw const place as LPARAM);
            assert_eq!((of(ICON_SMALL), of(ICON_BIG)), before);
        }
        true
    });
}
