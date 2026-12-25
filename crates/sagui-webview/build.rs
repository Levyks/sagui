// `x11` is a Unix that is not Apple's or Android, where the engine is WebKitGTK
// in a child of an X window. Named so that the sources do not repeat the list.
fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(x11)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if std::env::var_os("CARGO_CFG_UNIX").is_some()
        && !matches!(os.as_str(), "macos" | "ios" | "android" | "emscripten")
    {
        println!("cargo::rustc-cfg=x11");
    }
}
