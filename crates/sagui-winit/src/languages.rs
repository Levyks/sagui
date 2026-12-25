//! The languages the user chose in the system.

/// As BCP 47 tags, the preferred one first. Empty where the system does not say.
pub fn languages() -> Vec<String> {
    read()
}

#[cfg(windows)]
fn read() -> Vec<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut length) = (0, 0);
    // SAFETY: a null buffer asks for the length, in UTF-16 units.
    let asked = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut length,
        )
    };
    let mut names = vec![0u16; length as usize];
    // SAFETY: the buffer has the length told, and a list that grew since fails.
    if asked == 0
        || unsafe {
            GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut count,
                names.as_mut_ptr(),
                &mut length,
            )
        } == 0
    {
        return Vec::new();
    }
    names
        .split(|&unit| unit == 0)
        .filter(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(target_os = "macos")]
fn read() -> Vec<String> {
    // SAFETY: no arguments, and it can be called from any thread.
    let languages = unsafe { objc2_foundation::NSLocale::preferredLanguages() };
    languages.iter().map(|tag| tag.to_string()).collect()
}

#[cfg(target_arch = "wasm32")]
fn read() -> Vec<String> {
    let Some(window) = web_sys::window() else {
        return Vec::new();
    };
    let languages = window.navigator().languages();
    languages.iter().filter_map(|tag| tag.as_string()).collect()
}

#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
fn read() -> Vec<String> {
    from_environment(|name| std::env::var(name).ok())
}

/// The variables of gettext: `LANGUAGE` is a list, but counts only if a language is
/// set at all.
#[cfg(any(test, not(any(windows, target_os = "macos", target_arch = "wasm32"))))]
fn from_environment(get: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let set = |name: &str| get(name).filter(|value| !value.is_empty());
    let Some(main) = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set) else {
        return Vec::new();
    };
    let Some(main) = tag(&main) else {
        return Vec::new();
    };
    let list = set("LANGUAGE").unwrap_or_default();
    let mut all: Vec<String> = Vec::new();
    for tag in list.split(':').filter_map(tag).chain([main]) {
        if !all.contains(&tag) {
            all.push(tag);
        }
    }
    all
}

/// `pt_BR.UTF-8` is `pt-BR`, `sr_RS@latin` is `sr-Latn-RS`. `C` and `POSIX` are no language.
#[cfg(any(test, not(any(windows, target_os = "macos", target_arch = "wasm32"))))]
fn tag(name: &str) -> Option<String> {
    let (name, variant) = name.split_once('@').unwrap_or((name, ""));
    let name = name.split('.').next().unwrap_or_default();
    if matches!(name, "" | "C" | "POSIX") {
        return None;
    }
    let script = match variant {
        "latin" => "-Latn",
        "cyrillic" => "-Cyrl",
        _ => "",
    };
    Some(match name.split_once('_') {
        Some((language, country)) => format!("{language}{script}-{country}"),
        None => format!("{name}{script}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_names_the_languages() {
        let read = |all: &[(&str, &str)]| {
            from_environment(|name| {
                let found = all.iter().find(|(known, _)| *known == name);
                found.map(|(_, value)| (*value).to_owned())
            })
        };
        assert_eq!(read(&[("LANG", "pt_BR.UTF-8")]), ["pt-BR"]);
        assert_eq!(
            read(&[("LANG", "en_US.UTF-8"), ("LANGUAGE", "pt_PT:fr:en_US")]),
            ["pt-PT", "fr", "en-US"]
        );
        assert_eq!(read(&[("LC_ALL", "de_DE"), ("LANG", "fr_FR")]), ["de-DE"]);
        assert_eq!(
            read(&[("LC_ALL", ""), ("LANG", "sr_RS@latin")]),
            ["sr-Latn-RS"]
        );
        let none: [String; 0] = [];
        assert_eq!(read(&[("LANG", "C.UTF-8"), ("LANGUAGE", "fr")]), none);
        assert_eq!(read(&[("LANG", "POSIX")]), none);
        assert_eq!(read(&[]), none);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn this_system_says_something() {
        let all = languages();
        assert!(!all.is_empty());
        assert!(
            all.iter().all(|tag| !tag.is_empty() && !tag.contains('\0')),
            "{all:?}"
        );
    }
}
