//! Runs a sagui application in an Android `View`.
//!
//! The view draws with Android's own Canvas, so text, emoji and every script come
//! from the system, on the GPU. Rust runs on the UI thread and is called for each
//! event and frame; the Java half is in this crate's `java` folder, which the Gradle
//! template of the sagui repository compiles into the application.
//!
//! An application needs a library with one start function:
//!
//! ```ignore
//! sagui::android_main!(run);
//!
//! pub fn run() {
//!     App::new().run(|| text("Hello"));
//! }
//! ```

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

mod codes;
mod encode;
mod host;
#[cfg(all(feature = "inspect", debug_assertions))]
mod inspect;
mod text;
mod today;
#[doc(hidden)]
pub use today::utc_offset;

#[cfg(target_os = "android")]
mod bridge;
#[cfg(target_os = "android")]
mod system;
#[cfg(target_os = "android")]
pub use bridge::{AndroidHost, languages, register_font};
#[cfg(target_os = "android")]
#[doc(hidden)]
pub use host::start;

#[cfg(test)]
mod testing;

#[cfg(not(target_os = "android"))]
pub(crate) fn warn(text: &str) {
    eprintln!("sagui: {text}");
}
#[cfg(target_os = "android")]
pub(crate) use bridge::warn;
