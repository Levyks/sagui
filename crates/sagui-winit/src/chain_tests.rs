use crate::backend::RenderBackend;

/// The build script's own rules.
#[allow(dead_code)]
mod rules {
    include!("../build.rs");

    pub(super) fn chain(windows: bool, web: bool, features: &[&str]) -> Vec<&'static str> {
        renderers(windows, web, |name| features.contains(&name))
            .into_iter()
            .filter_map(|(name, has)| has.then_some(name))
            .collect()
    }
}

#[test]
fn each_target_gets_its_renderers_in_order() {
    const WINDOWS: (bool, bool) = (true, false);
    const WEB: (bool, bool) = (false, true);
    const UNIX: (bool, bool) = (false, false);
    type Row = (
        (bool, bool),
        &'static [&'static str],
        &'static [&'static str],
    );
    let table: &[Row] = &[
        // A plain `cargo add sagui`.
        (WINDOWS, &["native"], &["d2d", "gdi"]),
        (WEB, &["native"], &["canvas"]),
        (UNIX, &["native"], &["sw"]),
        // With `sw` as well, as `pixels` has it in tests, it comes last.
        (WINDOWS, &["native", "sw"], &["d2d", "gdi", "sw"]),
        (WEB, &["native", "sw"], &["canvas", "sw"]),
        (UNIX, &["native", "sw"], &["sw"]),
        (WEB, &["native", "wgpu"], &["canvas"]),
        (WINDOWS, &["native", "wgpu"], &["d2d", "gdi", "wgpu"]),
        (UNIX, &["native", "wgpu"], &["wgpu", "sw"]),
        // One renderer and nothing else.
        (WINDOWS, &["sw"], &["sw"]),
        (WINDOWS, &["gdi"], &["gdi"]),
        (WINDOWS, &["d2d"], &["d2d"]),
        (WINDOWS, &["wgpu"], &["wgpu"]),
        (WEB, &["canvas"], &["canvas"]),
        (WEB, &["sw"], &["sw"]),
        (UNIX, &["sw"], &["sw"]),
        // Naming a renderer of another target does nothing.
        (UNIX, &["gdi", "d2d", "canvas"], &[]),
        (WINDOWS, &["canvas"], &[]),
    ];
    for ((windows, web), features, expected) in table {
        assert_eq!(
            &rules::chain(*windows, *web, features),
            expected,
            "windows: {windows}, web: {web}, {features:?}"
        );
    }
}

#[test]
fn this_build_follows_the_rules() {
    let features: Vec<&str> = [
        ("native", cfg!(feature = "native")),
        ("sw", cfg!(feature = "sw")),
        ("gdi", cfg!(feature = "gdi")),
        ("d2d", cfg!(feature = "d2d")),
        ("canvas", cfg!(feature = "canvas")),
        ("wgpu", cfg!(feature = "wgpu")),
    ]
    .into_iter()
    .filter_map(|(name, on)| on.then_some(name))
    .collect();
    let chain: Vec<_> = RenderBackend::fallback_chain()
        .into_iter()
        .map(RenderBackend::name)
        .collect();
    let web = cfg!(target_arch = "wasm32");
    assert_eq!(chain, rules::chain(cfg!(windows), web, &features));
    assert_eq!(
        RenderBackend::default_backend().map(RenderBackend::name),
        chain.first().copied()
    );
}
