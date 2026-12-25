//! What `open_path` and `reveal_path` may be given. A path often comes from
//! elsewhere, such as the name of a received file, and opening it must show it,
//! never run it.

use sagui_core::system::SystemError;
use std::path::{Path, PathBuf};

pub(super) fn refused(why: impl std::fmt::Display) -> SystemError {
    SystemError::Failed(why.to_string())
}

/// From the current folder, and without following links: a network path is only
/// used if the application gave one.
pub(super) fn absolute(path: &Path) -> Result<PathBuf, SystemError> {
    std::path::absolute(path).map_err(refused)
}

/// Whether looking at `path` may wait for another computer, which the UI thread
/// must not.
#[cfg(any(windows, test))]
pub(super) fn on_network(path: &Path) -> bool {
    cfg!(windows) && path.to_string_lossy().starts_with(r"\\")
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map_or_else(String::new, |(_, extension)| extension.to_lowercase())
}

/// What Windows runs, installs or follows somewhere else, instead of showing. The
/// system is asked about its own list too.
#[cfg(any(windows, test))]
const WINDOWS: &[&str] = &[
    "ade",
    "adp",
    "ahk",
    "app",
    "appinstaller",
    "application",
    "appref-ms",
    "appx",
    "appxbundle",
    "au3",
    "bas",
    "bat",
    "cab",
    "chm",
    "cmd",
    "com",
    "cpl",
    "crt",
    "der",
    "diagcab",
    "dll",
    "exe",
    "fxp",
    "gadget",
    "grp",
    "hlp",
    "hta",
    "inf",
    "ins",
    "isp",
    "jar",
    "jnlp",
    "js",
    "jse",
    "ksh",
    "library-ms",
    "lnk",
    "lua",
    "mad",
    "maf",
    "mag",
    "mam",
    "maq",
    "mar",
    "mas",
    "mat",
    "mau",
    "mav",
    "maw",
    "mcf",
    "mda",
    "mdb",
    "mde",
    "mdt",
    "mdw",
    "mdz",
    "msc",
    "msh",
    "msh1",
    "msh2",
    "mshxml",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "mst",
    "ocx",
    "ops",
    "osd",
    "pcd",
    "pif",
    "pl",
    "plg",
    "prf",
    "prg",
    "printerexport",
    "ps1",
    "ps1xml",
    "ps2",
    "ps2xml",
    "psc1",
    "psc2",
    "psd1",
    "psdm1",
    "psm1",
    "pst",
    "py",
    "pyc",
    "pyo",
    "pyw",
    "pyz",
    "pyzw",
    "rb",
    "reg",
    "rdp",
    "scf",
    "scr",
    "sct",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "sh",
    "shb",
    "shs",
    "sys",
    "tcl",
    "theme",
    "themepack",
    "tmp",
    "url",
    "vb",
    "vbe",
    "vbp",
    "vbs",
    "vhd",
    "vhdx",
    "vsmacros",
    "vsw",
    "webpnp",
    "website",
    "ws",
    "wsc",
    "wsf",
    "wsh",
    "xbap",
    "xll",
    "xnk",
];

/// Why a file of this name is not opened on Windows. `name` is the last part of
/// an [`absolute`] path, which has lost the dots and spaces Windows ignores.
#[cfg(any(windows, test))]
pub(super) fn windows_refusal(name: &str) -> Option<&'static str> {
    // `a.txt:b.exe` is a stream hidden in `a.txt`.
    if name.contains(':') || name.chars().any(char::is_control) {
        return Some("the name has a character that no plain file has");
    }
    let name = name.trim_end_matches([' ', '.']);
    let extension = extension(name);
    if extension.is_empty() {
        // `tool` would start `tool.exe` beside it.
        return Some("a file without an extension is not opened");
    }
    if extension.starts_with('{') {
        return Some("the extension names a part of Windows");
    }
    WINDOWS
        .contains(&extension.as_str())
        .then_some("programs, scripts and shortcuts are not opened")
}

/// The same for Linux, where `executable` is the file's mode, and for macOS.
#[cfg(any(unix, test))]
pub(super) fn unix_refusal(name: &str, executable: bool, macos: bool) -> Option<&'static str> {
    // `jar`, `exe` and the like run without the mode, through what is installed.
    const LINUX: &[&str] = &[
        "appimage",
        "bat",
        "cmd",
        "com",
        "desktop",
        "exe",
        "flatpakref",
        "flatpakrepo",
        "jar",
        "msi",
        "run",
    ];
    const MACOS: &[&str] = &[
        "app",
        "applescript",
        "command",
        "fileloc",
        "inetloc",
        "jar",
        "mpkg",
        "pkg",
        "scpt",
        "terminal",
        "tool",
        "webloc",
        "workflow",
    ];
    let list = if macos { MACOS } else { LINUX };
    if list.contains(&extension(name).as_str()) {
        return Some("programs, scripts and shortcuts are not opened");
    }
    executable.then_some("an executable file is not opened")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_runs_none_of_these() {
        for name in [
            "setup.exe",
            "SETUP.EXE",
            "setup.exe.",
            "setup.exe . .",
            "invoice.pdf.exe",
            "invoice\u{202e}fdp.exe",
            "run.bat",
            "run.CMD",
            "a.ps1",
            "a.vbs",
            "a.js",
            "a.py",
            "a.lnk",
            "a.url",
            "a.msi",
            "a.scr",
            "a.hta",
            "a.reg",
            "a.settingcontent-ms",
            "notes.txt:evil.exe",
            "notes.txt\0.exe",
            "tool",
            "",
            "x.{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
        ] {
            assert!(windows_refusal(name).is_some(), "{name:?}");
        }
        for name in [
            "a.txt",
            "a.PDF",
            "photo.jpg",
            "my.exe.txt",
            ".gitignore",
            "a.csv",
        ] {
            assert_eq!(windows_refusal(name), None, "{name:?}");
        }
    }

    #[test]
    fn linux_and_macos_run_none_of_these() {
        assert!(unix_refusal("a.txt", true, false).is_some());
        for name in [
            "x.desktop",
            "X.DESKTOP",
            "x.AppImage",
            "x.jar",
            "x.exe",
            "x.flatpakref",
        ] {
            assert!(unix_refusal(name, false, false).is_some(), "{name}");
        }
        for name in ["x.app", "x.command", "x.terminal", "x.webloc", "x.pkg"] {
            assert!(unix_refusal(name, false, true).is_some(), "{name}");
        }
        for name in ["a.txt", "a.pdf", "README", "script.sh", "-rf"] {
            assert_eq!(unix_refusal(name, false, false), None, "{name}");
        }
    }

    #[test]
    fn a_path_is_made_whole_without_following_links() {
        let whole = absolute(Path::new("notes.txt")).unwrap();
        assert!(whole.is_absolute() && whole.ends_with("notes.txt"));
        if cfg!(windows) {
            let trimmed = absolute(Path::new(r"C:\a\setup.exe. .")).unwrap();
            assert_eq!(trimmed, Path::new(r"C:\a\setup.exe"));
            assert!(on_network(Path::new(r"\\server\share\a.txt")));
        }
        assert!(!on_network(Path::new("notes.txt")));
    }
}
