//! `open_path` and `reveal_path`.

use super::paths::{self, refused};
use sagui_core::system::SystemError;
use std::path::Path;

#[cfg(windows)]
mod os {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::{
        AssocIsDangerous, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
        text.encode_wide().chain([0]).collect()
    }

    /// Why the file or folder at `path` is not opened.
    fn check(path: &Path) -> Result<bool, SystemError> {
        let file = std::fs::metadata(path)
            .map_err(|error| refused(format_args!("{}: {error}", path.display())))?;
        if file.is_dir() {
            return Ok(true);
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if let Some(why) = paths::windows_refusal(&name) {
            return Err(refused(why));
        }
        let extension = path.extension().unwrap_or_default();
        let mut dotted = std::ffi::OsString::from(".");
        dotted.push(extension);
        // SAFETY: a string that ends in a zero and lives through the call.
        if unsafe { AssocIsDangerous(wide(&dotted).as_ptr()) } != 0 {
            return Err(refused("the system calls this kind of file dangerous"));
        }
        Ok(false)
    }

    /// The shell may wait for other programs, so it is called on a thread of its
    /// own, with COM as it wants it.
    fn shell(
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) -> Result<(), SystemError> {
        std::thread::Builder::new()
            .name("sagui-shell".into())
            .spawn(move || {
                // SAFETY: COM for this thread, taken down when the work is done.
                unsafe {
                    let flags = COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE;
                    let com = CoInitializeEx(std::ptr::null(), flags as u32);
                    if let Err(why) = work() {
                        eprintln!("sagui: {why}");
                    }
                    if com >= 0 {
                        CoUninitialize();
                    }
                }
            })
            .map(drop)
            .map_err(refused)
    }

    fn run(path: PathBuf, folder: bool) -> Result<(), String> {
        let mut whole = path.into_os_string();
        // Without it a folder `tool` would start a `tool.exe` beside it.
        if folder && !whole.to_string_lossy().ends_with('\\') {
            whole.push("\\");
        }
        let text = wide(&whole);
        // SAFETY: a string that ends in a zero and lives through the call; every
        // other argument may be null. No verb is what a double click does.
        let done = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                text.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        match done as usize {
            33.. => Ok(()),
            code => Err(format!("{whole:?} was not opened (ShellExecute {code})")),
        }
    }

    pub(super) fn open(path: &Path) -> Result<(), SystemError> {
        let path = paths::absolute(path)?;
        if path.to_string_lossy().starts_with(r"\\.\") {
            return Err(refused("a device is not a file"));
        }
        // What needs a look at a network share waits for the thread, after what the
        // name alone tells.
        if paths::on_network(&path) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if let Some(why) = paths::windows_refusal(&name)
                && path.extension().is_some()
            {
                return Err(refused(why));
            }
            shell(move || {
                let folder = check(&path).map_err(|error| error.to_string())?;
                run(path, folder)
            })
        } else {
            let folder = check(&path)?;
            shell(move || run(path, folder))
        }
    }

    pub(super) fn reveal(path: &Path) -> Result<(), SystemError> {
        let path = paths::absolute(path)?;
        if !paths::on_network(&path) {
            std::fs::symlink_metadata(&path)
                .map_err(|error| refused(format_args!("{}: {error}", path.display())))?;
        }
        shell(move || {
            let text = wide(path.as_os_str());
            let mut item = std::ptr::null_mut();
            // SAFETY: a string ending in a zero, a place for the result and no
            // binding context.
            let found = unsafe {
                SHParseDisplayName(
                    text.as_ptr(),
                    std::ptr::null_mut(),
                    &mut item,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if found < 0 {
                return Err(format!(
                    "{} could not be shown ({found:#x})",
                    path.display()
                ));
            }
            // SAFETY: the list just made, freed after its only use. Without a
            // selection the list names the item itself.
            let shown = unsafe {
                let shown = SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0);
                CoTaskMemFree(item.cast());
                shown
            };
            if shown < 0 {
                return Err(format!(
                    "{} could not be shown ({shown:#x})",
                    path.display()
                ));
            }
            Ok(())
        })
    }
}

#[cfg(unix)]
mod os {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const MACOS: bool = cfg!(target_os = "macos");

    fn look(path: &Path) -> Result<std::fs::Metadata, SystemError> {
        std::fs::metadata(path)
            .map_err(|error| refused(format_args!("{}: {error}", path.display())))
    }

    pub(super) fn open(path: &Path) -> Result<(), SystemError> {
        let path = paths::absolute(path)?;
        let file = look(&path)?;
        // A link is opened as what it leads to, so both names count.
        let real = std::fs::canonicalize(&path).map_err(refused)?;
        let executable = file.is_file() && file.permissions().mode() & 0o111 != 0;
        // On macOS a program is a folder.
        if file.is_file() || MACOS {
            for one in [&path, &real] {
                let name = one.file_name().unwrap_or_default().to_string_lossy();
                if let Some(why) = paths::unix_refusal(&name, executable, MACOS) {
                    return Err(refused(why));
                }
            }
        } else if !file.is_dir() {
            return Err(refused("not a file or a folder"));
        }
        super::super::start(path.as_os_str())
    }

    #[cfg(target_os = "macos")]
    pub(super) fn reveal(path: &Path) -> Result<(), SystemError> {
        let path = paths::absolute(path)?;
        look(&path)?;
        let mut child = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map_err(refused)?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn reveal(path: &Path) -> Result<(), SystemError> {
        let path = paths::absolute(path)?;
        look(&path)?;
        std::thread::Builder::new()
            .name("sagui-reveal".into())
            .spawn(move || {
                if super::super::linux::show_item(&path).is_some() {
                    return;
                }
                // No file manager answers: its folder, with nothing selected.
                let folder = path.parent().unwrap_or(&path);
                if let Err(error) = super::super::start(folder.as_os_str()) {
                    eprintln!("sagui: {error}");
                }
            })
            .map(drop)
            .map_err(refused)
    }

    #[cfg(test)]
    #[test]
    fn what_runs_is_refused_before_anything_is_started() {
        let folder = std::env::temp_dir().join(format!("sagui-open-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let script = folder.join("notes.txt");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(open(&script).is_err(), "executable");
        // A link with a harmless name to a launcher.
        let launcher = folder.join("x.desktop");
        std::fs::write(&launcher, "[Desktop Entry]\n").unwrap();
        let link = folder.join("readme.txt");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&launcher, &link).unwrap();
        assert!(open(&link).is_err(), "a link to a launcher");
        assert!(open(&launcher).is_err(), "a launcher");
        assert!(open(&folder.join("missing.txt")).is_err(), "missing");
        std::fs::remove_dir_all(folder).unwrap();
    }
}

pub(super) fn open(path: &Path) -> Result<(), SystemError> {
    os::open(path)
}

pub(super) fn reveal(path: &Path) -> Result<(), SystemError> {
    os::reveal(path)
}
