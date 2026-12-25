//! The calls between `Sagui.java` and [`Host`].
// Clippy does not see the `const` that is there when the target is Android.
#![allow(clippy::missing_const_for_thread_local)]

use crate::encode::FORMAT;
use crate::host::{Host, Pointer, System};
use crate::text::Fonts;
use jni::objects::{JByteBuffer, JClass, JObject, JString};
use jni::refs::Global;
use jni::sys::{jboolean, jfloat, jint, jlong};
use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};
use sagui_core::event::{Key, Modifiers, MouseButton};
use sagui_core::fonts::{self, FaceInfo};
use sagui_core::geometry::Point;
use sagui_core::platform::{AppConfig, Clipboard, PlatformHost, RootBuilder, UiDispatcher};
use sagui_core::style::FontSpec;
use sagui_core::touch::TouchPhase;
use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_char, c_int};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

type Task = Box<dyn FnOnce() + Send>;

/// `dev.sagui.android.Sagui`. Kept because a thread of Rust's own cannot look up
/// classes of the application.
static JAVA: OnceLock<Global<JClass<'static>>> = OnceLock::new();
static TASKS: Mutex<Option<mpsc::Receiver<Task>>> = Mutex::new(None);

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static STARTED: RefCell<Option<(AppConfig, Option<RootBuilder>)>> = const { RefCell::new(None) };
    /// The view was asked to look at the state and has not yet.
    static WOKEN: Rc<Cell<bool>> = Rc::default();
    #[cfg(feature = "a11y")]
    static A11Y: RefCell<Option<accesskit_android::InjectingAdapter>> = const { RefCell::new(None) };
}

unsafe extern "C" {
    /// Defined by `sagui::android_main!` in the application.
    fn sagui_android_main();
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

fn log(priority: c_int, text: &str) {
    let text = CString::new(text.replace('\0', " ")).unwrap_or_default();
    // SAFETY: both strings end in a zero and are only read during the call.
    unsafe { __android_log_write(priority, c"sagui".as_ptr(), text.as_ptr()) };
}

pub(crate) fn warn(text: &str) {
    log(5, text);
}

/// Hands the application to the view that is starting it.
#[derive(Debug, Default, Clone, Copy)]
pub struct AndroidHost;

impl PlatformHost for AndroidHost {
    fn run(self, config: AppConfig, build_root: Option<RootBuilder>) {
        STARTED.set(Some((config, build_root)));
    }
}

fn java<R>(
    call: impl FnOnce(&mut Env<'_>, &JClass<'static>) -> jni::errors::Result<R>,
) -> Option<R> {
    call_on(JAVA.get(), call)
}

/// Calls into Java, from any thread. An exception there is logged and answered
/// with `None`.
pub(crate) fn call_on<R>(
    class: Option<&Global<JClass<'static>>>,
    call: impl FnOnce(&mut Env<'_>, &JClass<'static>) -> jni::errors::Result<R>,
) -> Option<R> {
    let class = class?;
    let result = JavaVM::singleton().and_then(|vm| {
        vm.attach_current_thread(|env| {
            let result = call(env, class);
            if env.exception_check() {
                env.exception_describe();
                env.exception_clear();
            }
            result
        })
    });
    result.map_err(|error| warn(&error.to_string())).ok()
}

/// The languages the user chose for the application or the phone, preferred first.
pub fn languages() -> Vec<String> {
    let tags = java(|env, _| {
        let class = env.find_class(jni_str!("android/os/LocaleList"))?;
        let sig = jni_sig!("()Landroid/os/LocaleList;");
        let list = env
            .call_static_method(class, jni_str!("getDefault"), sig, &[])?
            .l()?;
        let sig = jni_sig!("()Ljava/lang/String;");
        let tags = env
            .call_method(list, jni_str!("toLanguageTags"), sig, &[])?
            .l()?;
        Ok(env.cast_local::<JString>(tags)?.to_string())
    });
    let tags = tags.unwrap_or_default();
    let tags = tags.split(',').filter(|tag| !tag.is_empty());
    tags.map(str::to_owned).collect()
}

fn wake() {
    java(|env, class| {
        env.call_static_method(class, jni_str!("wake"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

/// Draws a frame into memory instead of the view.
#[cfg(all(feature = "inspect", debug_assertions))]
fn picture(words: &[u32], width: u32, height: u32) -> Option<Vec<u8>> {
    java(|env, _| {
        // SAFETY: the words outlive the call, which reads them and keeps nothing.
        let commands =
            unsafe { env.new_direct_byte_buffer(words.as_ptr() as *mut u8, size_of_val(words))? };
        // Not in `Sagui`, which release builds keep whole.
        let painter = env.find_class(jni_str!("dev/sagui/android/Painter"))?;
        let args = [
            (&commands).into(),
            (width as jint).into(),
            (height as jint).into(),
        ];
        let sig = jni_sig!("(Ljava/nio/ByteBuffer;II)[B");
        let bytes = env
            .call_static_method(painter, jni_str!("picture"), sig, &args)?
            .l()?;
        let bytes = env.cast_local::<jni::objects::JByteArray>(bytes)?;
        env.convert_byte_array(&bytes)
    })
}

/// The fonts given to `App::font`: the family, what the face is and the number
/// Java knows its file by.
static BUNDLED: Mutex<Vec<(String, FaceInfo, jint)>> = Mutex::new(Vec::new());

/// Makes the TTF or OTF file in `bytes` a face of the family `name`. What
/// `App::font` of the `sagui` crate calls.
pub fn register_font(name: &str, bytes: &[u8]) {
    let Some(info) = FaceInfo::read(bytes) else {
        return warn(&format!("the font {name:?} is not a TTF or OTF file"));
    };
    let file = java(|env, class| {
        let data = env.byte_array_from_slice(bytes)?;
        env.call_static_method(
            class,
            jni_str!("addFont"),
            jni_sig!("([B)I"),
            &[(&data).into()],
        )?
        .i()
    });
    if let Some(file) = file.filter(|&file| file >= 0) {
        BUNDLED.lock().unwrap().push((name.to_owned(), info, file));
    }
}

/// The file of the face of `family` to draw with, the weight it is drawn at,
/// whether it is italic and whether it is set to that weight.
fn bundled(family: &str, weight: u16, italic: bool) -> (jint, u16, bool, bool) {
    let faces = BUNDLED.lock().unwrap();
    let ours = || faces.iter().filter(|face| face.0 == family);
    let index = fonts::best_face(ours().map(|face| face.1), weight, italic);
    match index.and_then(|index| ours().nth(index)) {
        Some(&(_, info, file)) => match info.weight_range {
            Some((low, high)) => (file, weight.clamp(low, high.max(low)), info.italic, true),
            None => (file, info.weight, info.italic, false),
        },
        None => (-1, 400, false, false),
    }
}

struct SystemFonts {
    family: Option<String>,
}

impl Fonts for SystemFonts {
    fn define(&self, id: u32, family: Option<&str>, monospace: bool, font: &FontSpec) {
        let mono = fonts::mono_family();
        let family = match (family, monospace) {
            (Some(family), _) => family,
            (None, true) => mono.as_deref().unwrap_or("monospace"),
            (None, false) => self.family.as_deref().unwrap_or("sans-serif"),
        };
        let weight = font.weight.value();
        let (file, drawn, slanted, variable) = bundled(family, weight, font.italic);
        java(|env, class| {
            let family = env.new_string(family)?;
            let args = [
                (id as jint).into(),
                (&family).into(),
                jint::from(weight).into(),
                font.italic.into(),
                font.tabular.into(),
                (f32::from(font.spacing) / 1000.0).into(),
                file.into(),
                jint::from(drawn).into(),
                slanted.into(),
                variable.into(),
            ];
            let sig = jni_sig!("(ILjava/lang/String;IZZFIIZZ)V");
            env.call_static_method(class, jni_str!("defineFont"), sig, &args)?;
            Ok(())
        });
    }

    fn metrics(&self, id: u32, size: f32) -> (f32, f32) {
        let packed = java(|env, class| {
            let args = [(id as jint).into(), size.into()];
            env.call_static_method(class, jni_str!("fontMetrics"), jni_sig!("(IF)J"), &args)?
                .j()
        });
        packed.map_or((size, size * 1.2), |packed| {
            (
                f32::from_bits((packed >> 32) as u32),
                f32::from_bits(packed as u32),
            )
        })
    }

    fn width(&self, id: u32, size: f32, text: &str) -> f32 {
        java(|env, class| {
            let text = env.new_string(text)?;
            let args = [(id as jint).into(), size.into(), (&text).into()];
            let sig = jni_sig!("(IFLjava/lang/String;)F");
            env.call_static_method(class, jni_str!("textWidth"), sig, &args)?
                .f()
        })
        .unwrap_or(0.0)
    }
}

struct SystemClipboard;

impl Clipboard for SystemClipboard {
    fn get_text(&mut self) -> Option<String> {
        java(|env, class| {
            let sig = jni_sig!("()Ljava/lang/String;");
            let text = env
                .call_static_method(class, jni_str!("clipboard"), sig, &[])?
                .l()?;
            if text.is_null() {
                return Ok(None);
            }
            Ok(Some(env.cast_local::<JString>(text)?.to_string()))
        })
        .flatten()
    }

    fn set_text(&mut self, text: &str) {
        java(|env, class| {
            let text = env.new_string(text)?;
            let sig = jni_sig!("(Ljava/lang/String;)V");
            env.call_static_method(class, jni_str!("setClipboard"), sig, &[(&text).into()])?;
            Ok(())
        });
    }
}

/// Runs `f` on the host. Java is only called from here for fonts and the clipboard,
/// which never call back.
fn with<R: Default>(f: impl FnOnce(&mut Host) -> R) -> R {
    HOST.with_borrow_mut(|host| host.as_mut().map(f).unwrap_or_default())
}

/// The body of a native method. A panic becomes a Java exception with its message.
pub(crate) fn enter<'a, R: Default>(
    mut env: EnvUnowned<'a>,
    f: impl FnOnce(&mut Env<'a>) -> jni::errors::Result<R>,
) -> R {
    env.with_env(f)
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

fn time(nanos: jlong) -> Duration {
    Duration::from_nanos(nanos.max(0) as u64)
}

fn create(dark: bool, reduced_motion: bool, text_scale: f32) {
    std::panic::set_hook(Box::new(|info| log(6, &info.to_string())));
    // SAFETY: the application defines it with `android_main!`, whose signature this is.
    unsafe { sagui_android_main() };
    crate::host::carry_on();
    let Some((config, build)) = STARTED.take() else {
        panic!("the function given to android_main! did not run an App");
    };
    let (send, receive) = mpsc::channel::<Task>();
    *TASKS.lock().unwrap() = Some(receive);
    let woken = WOKEN.with(Rc::clone);
    let system = System {
        fonts: Box::new(SystemFonts {
            family: config.font_family.clone(),
        }),
        clipboard: Box::new(SystemClipboard),
        dispatcher: UiDispatcher::new(move |task| {
            let _ = send.send(task);
            wake();
        }),
        wake: Box::new(move || {
            if !woken.replace(true) {
                wake();
            }
        }),
        dark,
        reduced_motion,
        text_scale,
    };
    // Before the tree is built, so that views can use the system while mounting.
    crate::system::install(system.dispatcher.clone());
    #[cfg(not(all(feature = "inspect", debug_assertions)))]
    let host = Host::new(config, build, system);
    #[cfg(all(feature = "inspect", debug_assertions))]
    let host = {
        let mut host = Host::new(config, build, system);
        match sagui_inspect::server::Connector::start(wake) {
            Ok(connector) => {
                host.inspector = Some(crate::inspect::Inspector {
                    connector,
                    swallow: false,
                });
            }
            Err(error) => warn(&format!("this application cannot be inspected: {error}")),
        }
        host
    };
    HOST.set(Some(host));
}

/// Starts the application, or shows the running one in a new view.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_start<'a>(
    env: EnvUnowned<'a>,
    class: JClass<'a>,
    view: JObject<'a>,
    dark: jboolean,
    reduced_motion: jboolean,
    text_scale: jfloat,
    hold: jint,
) -> jint {
    enter(env, |env| {
        if JAVA.get().is_none() {
            let _ = JAVA.set(env.new_global_ref(&class)?);
        }
        crate::system::find(env)?;
        if HOST.with_borrow(Option::is_none) {
            create(dark, reduced_motion, text_scale);
        }
        with(|host| {
            host.set_look(dark, text_scale);
            host.set_hold_time(hold);
            host.attach();
        });
        #[cfg(feature = "a11y")]
        A11Y.set(Some(a11y::adapter(env, &view)));
        #[cfg(not(feature = "a11y"))]
        let _ = view;
        Ok(FORMAT)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_frame<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    nanos: jlong,
    width: jint,
    height: jint,
    scale: jfloat,
) -> JByteBuffer<'a> {
    enter(env, |env| {
        let frame = HOST.with_borrow_mut(|host| {
            host.as_mut().map(|host| {
                let words = host.frame(time(nanos), width.into(), height.into(), scale.into());
                (words.as_ptr() as *mut u8, size_of_val(words))
            })
        });
        #[cfg(feature = "a11y")]
        a11y::update();
        let Some((data, len)) = frame else {
            return Ok(Default::default());
        };
        // SAFETY: the words live until the next call of `frame`. The view reads the
        // buffer at once, on this thread, and does not keep it.
        unsafe { env.new_direct_byte_buffer(data, len) }
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_state<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    nanos: jlong,
) -> jlong {
    enter(env, |_| {
        // Taken out first: a task may post another.
        let tasks: Vec<Task> = TASKS
            .lock()
            .unwrap()
            .as_ref()
            .map_or_else(Vec::new, |tasks| tasks.try_iter().collect());
        tasks.into_iter().for_each(|task| task());
        #[cfg(feature = "a11y")]
        a11y::act();
        #[cfg(all(feature = "inspect", debug_assertions))]
        with(|host| host.serve(&picture));
        let state = with(|host| host.state(time(nanos)));
        WOKEN.with(|woken| woken.set(false));
        Ok(state.0 as jlong)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_clearColor<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
) -> jint {
    enter(env, |_| {
        Ok(with(|host| {
            let c = host.clear_color();
            i32::from_be_bytes([255, c.r, c.g, c.b])
        }))
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_edgeColor<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
) -> jint {
    enter(env, |_| {
        Ok(with(|host| {
            let c = host.edge_color();
            i32::from_be_bytes([255, c.r, c.g, c.b])
        }))
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_setLook<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    dark: jboolean,
    text_scale: jfloat,
    hold: jint,
) {
    enter(env, |_| {
        with(|host| {
            host.set_look(dark, text_scale);
            host.set_hold_time(hold);
        });
        Ok(())
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_hidden<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    hidden: jboolean,
) {
    enter(env, |_| {
        with(|host| host.set_hidden(hidden));
        Ok(())
    })
}

/// Both halves are floats, in DIPs.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_magnified<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
) -> jlong {
    enter(env, |_| {
        let at = with(|host| host.magnified());
        let bits = |v: f64| u64::from((v as f32).to_bits());
        Ok((bits(at.x) << 32 | bits(at.y)) as jlong)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_back<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
) -> jboolean {
    enter(env, |_| Ok(with(Host::back)))
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_touch<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    phase: jint,
    finger: jint,
    x: jfloat,
    y: jfloat,
    nanos: jlong,
) {
    enter(env, |_| {
        let phase = match phase {
            0 => TouchPhase::Started,
            1 => TouchPhase::Moved,
            2 => TouchPhase::Ended,
            _ => TouchPhase::Cancelled,
        };
        let at = Point::new(x.into(), y.into());
        with(|host| host.touch(phase, finger as u64, at, time(nanos)));
        Ok(())
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_pointer<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    what: jint,
    x: jfloat,
    y: jfloat,
    dx: jfloat,
    dy: jfloat,
    modifiers: jint,
    nanos: jlong,
) {
    enter(env, |_| {
        // The button is in the second byte.
        let button = match what >> 8 {
            1 => MouseButton::Right,
            2 => MouseButton::Middle,
            3 => MouseButton::Back,
            4 => MouseButton::Forward,
            _ => MouseButton::Left,
        };
        let event = match what & 0xff {
            0 => Pointer::Move,
            1 => Pointer::Leave,
            2 => Pointer::Down(button),
            3 => Pointer::Up(button),
            _ => Pointer::Wheel(dx.into(), dy.into()),
        };
        let at = Point::new(x.into(), y.into());
        with(|host| host.pointer(event, at, mods(modifiers), time(nanos)));
        Ok(())
    })
}

fn mods(bits: jint) -> Modifiers {
    Modifiers::from_bits_truncate(bits as u8)
}

/// The numbers are in `Keyboard.java`: a key by name, `100 + n` for a function key,
/// and `1000 +` the code point for a character.
fn key(code: jint) -> Option<Key> {
    const NAMED: [Key; 16] = [
        Key::Tab,
        Key::Enter,
        Key::Space,
        Key::Escape,
        Key::Backspace,
        Key::Delete,
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::Insert,
        Key::ContextMenu,
    ];
    match code {
        0..16 => Some(NAMED[code as usize]),
        101..=124 => Some(Key::F((code - 100) as u8)),
        1000.. => char::from_u32((code - 1000) as u32).map(Key::Char),
        _ => None,
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_key<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    code: jint,
    modifiers: jint,
    down: jboolean,
) {
    enter(env, |_| {
        if let Some(key) = key(code) {
            with(|host| host.key(key, mods(modifiers), down));
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_type<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    text: JString<'a>,
) {
    enter(env, |_| {
        let text = text.to_string();
        with(|host| host.type_text(text));
        Ok(())
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_changedText<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
) -> JString<'a> {
    enter(env, |env| match with(Host::changed_text) {
        Some(text) => env.new_string(text),
        None => Ok(Default::default()),
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_selection<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
) -> jlong {
    enter(env, |_| {
        let (anchor, caret) = with(|host| host.selection());
        Ok((anchor as jlong) << 32 | caret as jlong)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_sagui_android_Sagui_replace<'a>(
    env: EnvUnowned<'a>,
    _: JClass<'a>,
    start: jint,
    end: jint,
    text: JString<'a>,
    anchor: jint,
    caret: jint,
    composing_start: jint,
    composing_end: jint,
) {
    enter(env, |_| {
        let at = |units: jint| units.max(0) as usize;
        let composing = (composing_start >= 0 && composing_end > composing_start)
            .then(|| at(composing_start)..at(composing_end));
        let text = text.to_string();
        with(|host| {
            let selection = (at(anchor), at(caret));
            host.replace(at(start)..at(end), text, selection, composing)
        });
        Ok(())
    })
}

#[cfg(feature = "a11y")]
mod a11y {
    use super::{A11Y, HOST, wake};
    use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
    use accesskit_android::InjectingAdapter;
    use jni::Env;
    use jni::objects::JObject;
    use std::sync::Mutex;

    static ACTIONS: Mutex<Vec<ActionRequest>> = Mutex::new(Vec::new());

    /// Called when a screen reader first asks, on the UI thread.
    struct Activated;

    impl ActivationHandler for Activated {
        fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
            HOST.with(|host| {
                let host = host.try_borrow().ok()?;
                let host = host.as_ref()?;
                let title = host.tree.window_title();
                let title = title.as_deref().unwrap_or(&host.title);
                Some(host.tree.build_accessibility_update(title))
            })
        }
    }

    struct Acted;

    impl ActionHandler for Acted {
        fn do_action(&mut self, request: ActionRequest) {
            ACTIONS.lock().unwrap().push(request);
            wake();
        }
    }

    pub fn adapter(env: &mut Env<'_>, view: &JObject<'_>) -> InjectingAdapter {
        InjectingAdapter::new(env, view, Activated, Acted)
    }

    pub fn act() {
        let requests = std::mem::take(&mut *ACTIONS.lock().unwrap());
        super::with(|host| {
            for request in &requests {
                host.tree.handle_accessibility_action(request);
            }
        });
    }

    pub fn update() {
        HOST.with_borrow(|host| {
            let Some(host) = host else { return };
            A11Y.with_borrow_mut(|adapter| {
                if let Some(adapter) = adapter {
                    let title = host.tree.window_title();
                    let title = title.as_deref().unwrap_or(&host.title);
                    adapter.update_if_active(|| host.tree.build_accessibility_update(title));
                }
            });
        });
    }
}
