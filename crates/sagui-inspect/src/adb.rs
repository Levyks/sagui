//! The way to applications on Android devices, for the side of the inspector.

use crate::protocol::DEVICE_SOCKET;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

fn program() -> PathBuf {
    let name = if cfg!(windows) { "adb.exe" } else { "adb" };
    if let Some(own) = std::env::var_os("ADB") {
        return own.into();
    }
    let sdk = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let usual = if cfg!(windows) {
        sdk("LOCALAPPDATA").map(|p| p.join("Android/Sdk"))
    } else if cfg!(target_os = "macos") {
        sdk("HOME").map(|p| p.join("Library/Android/sdk"))
    } else {
        sdk("HOME").map(|p| p.join("Android/Sdk"))
    };
    [sdk("ANDROID_HOME"), sdk("ANDROID_SDK_ROOT"), usual]
        .into_iter()
        .flatten()
        .map(|sdk| sdk.join("platform-tools").join(name))
        .find(|p| p.is_file())
        // Then the one of the PATH.
        .unwrap_or_else(|| name.into())
}

/// Runs adb, with `input` for the program on the device.
pub fn run(args: &[&str], input: Option<&str>) -> Result<String, String> {
    let fail = |e: std::io::Error| {
        format!(
            "cannot start adb: {e}. Install the Android SDK platform tools, or set ANDROID_HOME."
        )
    };
    let mut command = Command::new(program());
    command
        .args(args)
        .stdin(input.map_or_else(Stdio::null, |_| Stdio::piped()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(fail)?;
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        let _ = pipe.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().map_err(fail)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let said = String::from_utf8_lossy(if out.stderr.is_empty() {
            &out.stdout
        } else {
            &out.stderr
        });
        Err(format!("adb: {}", said.trim().trim_start_matches("adb: ")))
    }
}

/// Runs adb for one device, named in every call, so that nothing happens on another.
pub fn on(serial: &str, args: &[&str]) -> Result<String, String> {
    let mut all = vec!["-s", serial];
    all.extend(args);
    run(&all, None)
}

/// Process ids in the list of sockets of a device.
fn pids(sockets: &str) -> Vec<u32> {
    let start = format!("@{DEVICE_SOCKET}");
    let mut pids: Vec<u32> = sockets
        .lines()
        .filter_map(|line| line.split_whitespace().last()?.strip_prefix(&start))
        .filter_map(|pid| pid.parse().ok())
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// The processes of a device that can be inspected.
pub fn listening(serial: &str) -> Result<Vec<u32>, String> {
    Ok(pids(&on(serial, &["shell", "cat /proc/net/unix"])?))
}

/// The ports that are open now, to close them also when the program ends in another way
/// than by dropping them.
static OPEN: Mutex<Vec<(String, u16)>> = Mutex::new(Vec::new());

/// A port of this computer that leads to an application, for as long as this lives.
pub struct Forward {
    serial: String,
    pub port: u16,
}

impl Forward {
    pub fn open(serial: &str, pid: u32) -> Result<Self, String> {
        let socket = format!("localabstract:{DEVICE_SOCKET}{pid}");
        let port = on(serial, &["forward", "tcp:0", &socket])?;
        let port = port
            .trim()
            .parse()
            .map_err(|_| format!("adb gave no port but {port:?}"))?;
        OPEN.lock().unwrap().push((serial.to_owned(), port));
        Ok(Self {
            serial: serial.to_owned(),
            port,
        })
    }
}

fn close(serial: &str, port: u16) {
    let _ = on(serial, &["forward", "--remove", &format!("tcp:{port}")]);
}

impl Drop for Forward {
    fn drop(&mut self) {
        let mut open = OPEN.lock().unwrap();
        if let Some(at) = open
            .iter()
            .position(|(s, p)| *s == self.serial && *p == self.port)
        {
            open.remove(at);
            drop(open);
            close(&self.serial, self.port);
        }
    }
}

/// Closes what is still open. To be called before the program ends.
pub fn close_all() {
    let open = std::mem::take(&mut *OPEN.lock().unwrap());
    for (serial, port) in open {
        close(&serial, port);
    }
}

/// Closes ports to applications that ended, which a killed inspector left.
pub fn tidy(serial: &str, running: &[u32]) {
    let Ok(list) = on(serial, &["forward", "--list"]) else {
        return;
    };
    for line in list.lines() {
        let mut words = line.split_whitespace();
        let (Some(of), Some(port), Some(socket)) = (words.next(), words.next(), words.next())
        else {
            continue;
        };
        let pid = socket
            .strip_prefix("localabstract:")
            .and_then(|s| s.strip_prefix(DEVICE_SOCKET))
            .and_then(|pid| pid.parse::<u32>().ok());
        if of == serial && pid.is_some_and(|pid| !running.contains(&pid)) {
            let _ = on(serial, &["forward", "--remove", port]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sockets_of_applications_are_found() {
        let sockets = "Num RefCount Protocol Flags Type St Inode Path\n\
            0000: 00000002 00000000 00010000 0001 01 99 @sagui-inspect-4711\n\
            0000: 00000003 00000000 00000000 0001 03 98 @sagui-inspect-4711\n\
            0000: 00000002 00000000 00010000 0001 01 97 @chrome_devtools_remote\n\
            0000: 00000002 00000000 00010000 0001 01 96\n";
        assert_eq!(pids(sockets), [4711]);
    }
}
