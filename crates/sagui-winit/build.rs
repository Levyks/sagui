// Which renderers this build has, from the features and the target, so that the
// sources ask one question instead of repeating the conditions: `has_canvas`,
// `has_d2d`, `has_gdi`, `has_wgpu`, `has_sw`, and `has_renderer` for any of them.
// A unit test includes this file, so comments here are not doc comments.

/// Whether the build has each renderer, in the order a window tries them.
fn renderers(
    windows: bool,
    web: bool,
    feature: impl Fn(&str) -> bool,
) -> [(&'static str, bool); 5] {
    let native = feature("native");
    [
        ("canvas", web && (native || feature("canvas"))),
        ("d2d", windows && (native || feature("d2d"))),
        ("gdi", windows && (native || feature("gdi"))),
        // It waits for its device, which a page cannot.
        ("wgpu", !web && feature("wgpu")),
        ("sw", feature("sw") || (native && !windows && !web)),
    ]
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let windows = std::env::var_os("CARGO_CFG_WINDOWS").is_some();
    let web = std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "wasm32");
    let renderers = renderers(windows, web, |name| {
        std::env::var_os(format!("CARGO_FEATURE_{}", name.to_uppercase())).is_some()
    });
    // An X server may be there to talk to: a Unix that is not Apple's or Android.
    println!("cargo::rustc-check-cfg=cfg(x11)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if std::env::var_os("CARGO_CFG_UNIX").is_some()
        && !matches!(os.as_str(), "macos" | "ios" | "android" | "emscripten")
    {
        println!("cargo::rustc-cfg=x11");
    }
    let any = renderers.iter().any(|(_, has)| *has);
    for (name, has) in renderers.into_iter().chain([("renderer", any)]) {
        println!("cargo::rustc-check-cfg=cfg(has_{name})");
        if has {
            println!("cargo::rustc-cfg=has_{name}");
        }
    }
}
