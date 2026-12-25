//! Applications on Android devices and emulators. They listen on a socket that only adb
//! may connect to. Each inspector has adb open a port there while it is connected, and
//! shows the application a token, which adb first writes into its private folder.

use sagui_inspect::adb;
use sagui_inspect::client::{Client, apps};
use sagui_inspect::listen::{free_number, secret, write_private};
use sagui_inspect::protocol::{Card, DEVICE_TOKENS, Device, VERSION, cards_dir};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What was connected before, to be found again after a build.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Known {
    serial: String,
    package: String,
    /// Where it was connected from, for its source lines.
    dir: String,
}

fn known_file() -> PathBuf {
    cards_dir().join("android")
}

fn known() -> Vec<Known> {
    std::fs::read_to_string(known_file())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The last one first, and not too many.
fn remember(it: Known) {
    let mut all = known();
    all.retain(|k| k.serial != it.serial || k.package != it.package);
    all.insert(0, it);
    all.truncate(20);
    if let Ok(text) = serde_json::to_string(&all) {
        let _ = write_private(&known_file(), &text);
    }
}

/// One device, named in every call, so that nothing happens on another.
struct Phone {
    serial: String,
}

/// Serial number and model of each device that is ready.
fn devices(listed: &str) -> Vec<(String, String)> {
    listed
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let serial = words.next()?;
            // Or `offline` or `unauthorized`.
            if words.next()? != "device" {
                return None;
            }
            let model = words.find_map(|w| w.strip_prefix("model:")).unwrap_or("");
            Some((serial.to_owned(), model.replace('_', " ")))
        })
        .collect()
}

fn choose(all: &[(String, String)], wanted: Option<&str>) -> Result<String, String> {
    let list = || {
        all.iter()
            .map(|(serial, model)| format!("  {serial}  {model}\n"))
            .collect::<String>()
    };
    match (wanted, all) {
        (_, []) => Err("No Android device or emulator is connected. See `adb devices`.".into()),
        (Some(wanted), _) if all.iter().any(|(s, _)| s == wanted) => Ok(wanted.to_owned()),
        (Some(wanted), _) => Err(format!("There is no device {wanted}:\n{}", list())),
        (None, [(serial, _)]) => Ok(serial.clone()),
        // Never a guess: one of them may be somebody's own phone.
        (None, _) => Err(format!(
            "Several devices are connected. Choose with --device:\n{}",
            list()
        )),
    }
}

/// Whether it can be part of a command on the device.
fn is_package(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

impl Phone {
    fn adb(&self, args: &[&str]) -> Result<String, String> {
        adb::on(&self.serial, args)
    }

    /// Applications that can be inspected, with their process ids.
    fn apps(&self) -> Result<Vec<(u32, String)>, String> {
        let pids = adb::listening(&self.serial)?;
        Ok(pids
            .into_iter()
            .filter_map(|pid| {
                let line = self
                    .adb(&["shell", &format!("cat /proc/{pid}/cmdline")])
                    .ok()?;
                let name = line.split('\0').next()?.trim().to_owned();
                is_package(&name).then_some((pid, name))
            })
            .collect())
    }

    /// Gives an application a token and a card here, unless it has a good one.
    fn connect(&self, pid: u32, package: &str, dir: &str) -> Result<Card, String> {
        let device = Device {
            serial: self.serial.clone(),
            pid,
        };
        let all = apps();
        if let Some(card) = all.iter().find(|c| c.device.as_ref() == Some(&device))
            && Client::connect(card).is_ok()
        {
            return Ok(card.clone());
        }
        let token = secret().map_err(|e| e.to_string())?;
        // A file of its own, so that inspectors do not take the application from each other.
        let file = secret().map_err(|e| e.to_string())?;
        let write = format!(
            "run-as {package} sh -c 'umask 077 && mkdir -p {DEVICE_TOKENS} && cat > {DEVICE_TOKENS}/{file}'"
        );
        adb::run(&["-s", &self.serial, "shell", &write], Some(&token)).map_err(|e| {
            format!("{package} cannot be given a token. Is it a debuggable build? {e}")
        })?;
        let number = match all.iter().find(|c| c.device.as_ref() == Some(&device)) {
            Some(card) => card.pid,
            None => free_number().map_err(|e| e.to_string())?,
        };
        let card = Card {
            version: VERSION,
            app: package.to_owned(),
            pid: number,
            port: 0,
            token,
            started: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            dir: dir.to_owned(),
            device: Some(device),
        };
        let text = serde_json::to_string(&card).map_err(|e| e.to_string())?;
        write_private(&cards_dir().join(format!("{number}.json")), &text)
            .map_err(|e| e.to_string())?;
        remember(Known {
            serial: self.serial.clone(),
            package: package.to_owned(),
            dir: dir.to_owned(),
        });
        Ok(card)
    }

    /// Takes back ports to applications that ended.
    fn tidy(&self, running: &[(u32, String)]) {
        let pids: Vec<u32> = running.iter().map(|(pid, _)| *pid).collect();
        adb::tidy(&self.serial, &pids);
    }

    /// Starts an application, or brings it to the front.
    fn start(&self, package: &str) -> Result<(), String> {
        let shown = self.adb(&[
            "shell",
            &format!(
                "cmd package resolve-activity --brief -c android.intent.category.LAUNCHER {package}"
            ),
        ])?;
        let activity = shown
            .lines()
            .last()
            .map(str::trim)
            .filter(|a| a.contains('/'))
            .ok_or_else(|| {
                format!(
                    "{package} is not installed on {}, or has no activity to start.",
                    self.serial
                )
            })?;
        self.adb(&["shell", &format!("am start -n '{activity}'")])
            .map(|_| ())
    }
}

/// Connects the applications of a device that can be inspected, or `package` alone, which
/// is started if it does not run.
pub fn open(package: Option<&str>, device: Option<&str>) -> Result<String, String> {
    if let Some(name) = package.filter(|name| !is_package(name)) {
        return Err(format!("{name:?} is not the name of a package."));
    }
    let wanted = device.map(str::to_owned).or_else(|| {
        std::env::var("ANDROID_SERIAL")
            .ok()
            .filter(|s| !s.is_empty())
    });
    let all = devices(&adb::run(&["devices", "-l"], None)?);
    let phone = Phone {
        serial: choose(&all, wanted.as_deref())?,
    };
    let dir = std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().into_owned());
    let mut running = phone.apps()?;
    phone.tidy(&running);
    if let Some(package) = package {
        let is = |(_, name): &(u32, String)| name == package;
        // Also if it runs: Android stops an application that nobody sees.
        phone.start(package)?;
        let until = Instant::now() + Duration::from_secs(20);
        while !running.iter().any(is) {
            if Instant::now() > until {
                return Err(format!(
                    "{package} runs but cannot be inspected. Is it a debug build with the feature \
                     `inspect` of sagui? Its log: adb -s {} logcat -s sagui",
                    phone.serial
                ));
            }
            std::thread::sleep(Duration::from_millis(300));
            running = phone.apps()?;
        }
        running.retain(is);
    }
    if running.is_empty() {
        return Err(format!(
            "No sagui application on {} can be inspected. Give the name of its package to start it.",
            phone.serial
        ));
    }
    running
        .iter()
        .map(|(pid, name)| {
            let card = phone.connect(*pid, name, &dir)?;
            Ok(format!(
                "{} is running on {}, pid {} here\n",
                card.app, phone.serial, card.pid
            ))
        })
        .collect()
}

/// Looks for an application again that was connected before, since it has another process
/// after a build. Only on the device it was on.
pub fn again(app: &str) -> Option<Card> {
    let known = known().into_iter().find(|k| k.package == app)?;
    let phone = Phone {
        serial: known.serial,
    };
    let running = phone.apps().ok()?;
    let (pid, name) = running.iter().find(|(_, name)| name == app)?;
    phone.tidy(&running);
    phone.connect(*pid, name, &known.dir).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_never_guessed() {
        let listed = "List of devices attached\n\
            192.168.0.3:41 device product:a model:My_Phone device:a transport_id:6\n\
            emulator-5560          device product:sdk model:sdk_gphone64 device:emu transport_id:5\n\
            abc unauthorized transport_id:2\n\n";
        let all = devices(listed);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].1, "My Phone");
        let asked = choose(&all, None).unwrap_err();
        assert!(
            asked.contains("--device") && asked.contains("My Phone"),
            "{asked}"
        );
        assert_eq!(
            choose(&all, Some("emulator-5560")).unwrap(),
            "emulator-5560"
        );
        // Not some other one instead.
        assert!(choose(&all, Some("emulator-5554")).is_err());
        assert!(choose(&all, Some("abc")).is_err());
        assert_eq!(choose(&all[1..], None).unwrap(), "emulator-5560");
        assert!(choose(&[], None).is_err());
    }

    #[test]
    fn only_the_name_of_a_package_gets_into_a_command() {
        assert!(is_package("com.example.my_app2"));
        assert!(!is_package("a.b; id"));
        assert!(!is_package(""));
    }
}
