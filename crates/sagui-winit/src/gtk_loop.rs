//! GTK's event loop beside winit's, for what only GTK can draw: the tray icon's
//! menu and web views. Not part of sagui's API: `sagui-webview` uses it.
//!
//! GTK stays on winit's thread. After each turn of winit's loop it runs what it
//! has ready and says which file descriptors and which time it waits for; a
//! helper thread waits for those, without ever calling GTK, and wakes winit. So
//! nothing here takes processor time while GTK has nothing to do.

use crate::TrayUserEvent;
use crate::sys::event_loop::EventLoopProxy;
use gtk::{gdk, glib};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::mpsc;
use x11_dl::xlib;

/// What the window's event loop gave to run GTK beside it.
struct Host {
    proxy: EventLoopProxy<TrayUserEvent>,
    /// winit's connection to an X server, unless it is on Wayland.
    x11: Option<*mut xlib::Display>,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static PUMP: RefCell<Weak<Pump>> = const { RefCell::new(Weak::new()) };
}

pub(crate) fn set_host(proxy: EventLoopProxy<TrayUserEvent>, x11: Option<*mut std::ffi::c_void>) {
    let x11 = x11.map(|display| display.cast());
    HOST.set(Some(Host { proxy, x11 }));
}

/// Keeps GTK's events running. The helper thread ends with the last of these.
#[derive(Clone)]
pub struct GtkLoop(#[allow(dead_code)] Rc<Pump>);

/// Starts GTK on this thread, which must be the one of the window's event loop,
/// or joins the loop already running.
///
/// # Errors
///
/// Says why GTK cannot be used: no window is running, or GTK does not start.
pub fn start() -> Result<GtkLoop, String> {
    if let Some(pump) = PUMP.with_borrow(Weak::upgrade) {
        return Ok(GtkLoop(pump));
    }
    let pump = HOST.with_borrow(|host| {
        let host = host.as_ref().ok_or("no window is running on this thread")?;
        init(host.x11)?;
        Pump::new(host.proxy.clone()).map_err(|error| error.to_string())
    })?;
    let pump = Rc::new(pump);
    PUMP.set(Rc::downgrade(&pump));
    // The first turn says what to wait for.
    let _ = pump.proxy.send_event(wake_event());
    Ok(GtkLoop(pump))
}

fn wake_event() -> TrayUserEvent {
    TrayUserEvent::Dispatch(Box::new(|| {}))
}

type Handler = unsafe extern "C" fn(*mut xlib::Display, *mut xlib::XErrorEvent) -> i32;

static WINIT_DISPLAY: AtomicPtr<xlib::Display> = AtomicPtr::new(std::ptr::null_mut());
static WINIT_HANDLER: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static GDK_HANDLER: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

fn stored(handler: Option<Handler>) -> *mut () {
    handler.map_or(std::ptr::null_mut(), |handler| handler as *mut ())
}

/// Xlib has one error handler for the whole process, and winit and GDK each
/// have their own connection: each gets the errors of its own.
unsafe extern "C" fn route_error(
    display: *mut xlib::Display,
    event: *mut xlib::XErrorEvent,
) -> i32 {
    let kept = if display == WINIT_DISPLAY.load(Ordering::Acquire) {
        &WINIT_HANDLER
    } else {
        &GDK_HANDLER
    };
    let handler = kept.load(Ordering::Acquire);
    if handler.is_null() {
        return 0;
    }
    // SAFETY: only `stored` puts anything here, from a `Handler`.
    let handler = unsafe { std::mem::transmute::<*mut (), Handler>(handler) };
    // SAFETY: the arguments are those Xlib gave this handler.
    unsafe { handler(display, event) }
}

fn init(x11: Option<*mut xlib::Display>) -> Result<(), String> {
    thread_local! {
        static STARTED: RefCell<Option<Result<(), String>>> = const { RefCell::new(None) };
    }
    STARTED.with_borrow_mut(|started| {
        started
            .get_or_insert_with(|| match x11 {
                Some(display) => init_on_x11(display),
                None => gtk::init().map_err(|error| error.to_string()),
            })
            .clone()
    })
}

/// GTK on the same X server as the window. GDK replaces the process's X error
/// handler with one that ends the process, so the handlers are put side by side
/// and GDK's is told to ignore what it did not expect.
fn init_on_x11(winit: *mut xlib::Display) -> Result<(), String> {
    let x = xlib::Xlib::open().map_err(|error| error.to_string())?;
    gdk::set_allowed_backends("x11");
    // SAFETY: Xlib is loaded; this reads the handler by replacing it.
    let ours = unsafe { (x.XSetErrorHandler)(None) };
    if let Err(error) = gtk::init() {
        // SAFETY: puts back what was there.
        unsafe { (x.XSetErrorHandler)(ours) };
        return Err(error.to_string());
    }
    WINIT_DISPLAY.store(winit, Ordering::Release);
    WINIT_HANDLER.store(stored(ours), Ordering::Release);
    // SAFETY: `route_error` has the signature Xlib calls.
    let gdks = unsafe { (x.XSetErrorHandler)(Some(route_error)) };
    GDK_HANDLER.store(stored(gdks), Ordering::Release);
    // Never popped: a window or a resource gone before GTK heard of it is not a
    // reason to end an application.
    gdk::error_trap_push();
    Ok(())
}

/// What GTK waits for.
struct Wait {
    fds: Vec<libc::pollfd>,
    /// In milliseconds, and `-1` for no limit.
    timeout: i32,
}

struct Pump {
    proxy: EventLoopProxy<TrayUserEvent>,
    waits: Option<mpsc::Sender<Wait>>,
    /// Written to make the helper thread look at `waits` again.
    nudge: UnixStream,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Pump {
    fn new(proxy: EventLoopProxy<TrayUserEvent>) -> std::io::Result<Self> {
        let (nudge, nudged) = UnixStream::pair()?;
        nudge.set_nonblocking(true)?;
        nudged.set_nonblocking(true)?;
        let (waits, asked) = mpsc::channel();
        let woken = proxy.clone();
        let thread = std::thread::Builder::new()
            .name("sagui-gtk-poll".to_owned())
            .spawn(move || poll_for(&asked, nudged, &woken))?;
        Ok(Self {
            proxy,
            waits: Some(waits),
            nudge,
            thread: Some(thread),
        })
    }

    fn wait_for(&self, wait: Wait) {
        if let Some(waits) = &self.waits {
            // The order matters: what is asked is there once the nudge is seen.
            let _ = waits.send(wait);
            let _ = (&self.nudge).write(&[0]);
        }
    }
}

impl Drop for Pump {
    fn drop(&mut self) {
        self.waits = None;
        let _ = (&self.nudge).write(&[0]);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn poll_for(
    asked: &mpsc::Receiver<Wait>,
    mut nudged: UnixStream,
    proxy: &EventLoopProxy<TrayUserEvent>,
) {
    let mut current: Option<Wait> = None;
    loop {
        loop {
            match asked.try_recv() {
                Ok(newer) => current = Some(newer),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }
        let Some(wait) = current.as_mut() else {
            match asked.recv() {
                Ok(wait) => current = Some(wait),
                Err(_) => return,
            }
            continue;
        };
        wait.fds.push(libc::pollfd {
            fd: nudged.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
        // SAFETY: the pointer and the length are of one vector, which lives
        // through the call. A descriptor closed meanwhile is reported, not used.
        unsafe { libc::poll(wait.fds.as_mut_ptr(), wait.fds.len() as _, wait.timeout) };
        let asked_again = wait.fds.pop().is_some_and(|nudge| nudge.revents != 0);
        if asked_again {
            let mut drain = [0; 64];
            while matches!(nudged.read(&mut drain), Ok(1..)) {}
        } else {
            current = None;
            if proxy.send_event(wake_event()).is_err() {
                return;
            }
        }
    }
}

/// Runs what GTK has ready and hands its next wait to the helper thread. Says
/// whether anything ran.
pub(crate) fn turn() -> bool {
    let Some(pump) = PUMP.with_borrow(Weak::upgrade) else {
        return false;
    };
    let context = glib::MainContext::default();
    // Bounded, so that the window's own events are not starved.
    let mut ran = 0;
    while ran < 64 && context.iteration(false) {
        ran += 1;
    }
    let Ok(_owned) = context.acquire() else {
        return ran > 0;
    };
    let (ready, priority) = context.prepare();
    let mut fds: Vec<glib::ffi::GPollFD> = Vec::new();
    let mut timeout = -1;
    loop {
        // SAFETY: this thread owns the context, and `fds` holds as many entries
        // as its length says.
        let wanted = unsafe {
            glib::ffi::g_main_context_query(
                context.as_ptr(),
                priority,
                &mut timeout,
                fds.as_mut_ptr(),
                fds.len() as i32,
            )
        };
        let wanted = usize::try_from(wanted).unwrap_or(0);
        if wanted <= fds.len() {
            fds.truncate(wanted);
            break;
        }
        fds.resize(
            wanted,
            glib::ffi::GPollFD {
                fd: -1,
                events: 0,
                revents: 0,
            },
        );
    }
    pump.wait_for(Wait {
        fds: fds
            .iter()
            .map(|wanted| libc::pollfd {
                fd: wanted.fd as _,
                // GLib's conditions are poll's.
                events: wanted.events as _,
                revents: 0,
            })
            .collect(),
        timeout: if ready || ran == 64 { 0 } else { timeout },
    });
    ran > 0
}
