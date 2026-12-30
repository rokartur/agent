//! The computer's lock, battery and low power state, which a background activity profile may pause for. It is read
//! with the system's own tools (`pmset` and `ioreg` on macOS, sysfs on Linux) and never changed; a state that cannot
//! be read counts as "no", so a missing tool never pauses anything. Only what the profile pauses for is read at all.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::activity::Values;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
pub struct Power {
    pub locked: bool,
    pub low_power: bool,
    pub on_battery: bool,
}

/// Why the background probes hold off now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Pause {
    /// They run.
    #[default]
    No,
    Locked,
    LowPower,
    Battery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Linux,
    /// Windows and the rest: nothing is read, nothing pauses.
    Other,
}

/// Where the readings come from; the tests point these at fakes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sources {
    pub platform: Platform,
    pub pmset: PathBuf,
    pub ioreg: PathBuf,
    /// `/sys/class/power_supply`.
    pub power_supply: PathBuf,
    /// `/sys/firmware/acpi/platform_profile`.
    pub platform_profile: PathBuf,
}

impl Sources {
    pub fn system() -> Sources {
        let platform = if cfg!(target_os = "macos") {
            Platform::Mac
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Other
        };
        Sources {
            platform,
            pmset: "/usr/bin/pmset".into(),
            ioreg: "/usr/sbin/ioreg".into(),
            power_supply: "/sys/class/power_supply".into(),
            platform_profile: "/sys/firmware/acpi/platform_profile".into(),
        }
    }
}

/// The first reason in `values` that holds for `power`.
pub fn pause(values: &Values, power: &Power) -> Pause {
    if values.pause_when_locked && power.locked {
        Pause::Locked
    } else if values.pause_on_low_power && power.low_power {
        Pause::LowPower
    } else if values.pause_on_battery && power.on_battery {
        Pause::Battery
    } else {
        Pause::No
    }
}

/// How the background probes run now: the profile's intervals, held off while a pause holds. A probe asks before each
/// run, and again after `power_check_seconds` to learn that a pause began or ended.
///
/// The window's own repeats follow it (`ade/src/ui/repeat.rs`): a pause holds the re-reads of the pull request
/// pages, and the fetch of automatic pull waits `git_fetch_seconds`. What the user starts and what serves running work
/// do not: the local Git status, a push, and the pull request watch (`forge::watch::Timing`) keep their own pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Schedule {
    /// Seconds between the fetches of automatic pull; 0 while the profile turns the repeat off or a pause holds.
    pub git_fetch_seconds: u32,
    /// Seconds between health checks of the agent providers; 0 while they are off or a pause holds.
    pub health_check_seconds: u32,
    /// Seconds this answer is good for; 0 when the profile pauses for nothing, so no reading can change it.
    pub power_check_seconds: u32,
    /// The reading the pause follows; all off when the profile pauses for nothing.
    pub power: Power,
    pub paused: Pause,
}

pub fn schedule(values: &Values, power: &Power) -> Schedule {
    let paused = pause(values, power);
    let run = |seconds: u32| if paused == Pause::No { seconds } else { 0 };
    Schedule {
        git_fetch_seconds: run(values.git_fetch_seconds),
        health_check_seconds: run(values.health_check_seconds),
        power_check_seconds: if watched(values) { values.power_check_seconds } else { 0 },
        power: *power,
        paused,
    }
}

/// The profile pauses for something, so the power state is worth a reading.
fn watched(values: &Values) -> bool {
    values.pause_when_locked || values.pause_on_low_power || values.pause_on_battery
}

/// Reads what `values` pauses for and nothing else.
pub fn read(sources: &Sources, values: &Values) -> Power {
    let mut power = Power::default();
    match sources.platform {
        Platform::Mac => {
            if values.pause_when_locked {
                power.locked = said(&sources.ioreg, &["-n", "Root", "-d1"]).is_some_and(|text| mac_locked(&text));
            }
            if values.pause_on_low_power {
                power.low_power = said(&sources.pmset, &["-g"]).is_some_and(|text| mac_low_power(&text));
            }
            if values.pause_on_battery {
                power.on_battery = said(&sources.pmset, &["-g", "batt"]).is_some_and(|text| text.contains("'Battery Power'"));
            }
        }
        Platform::Linux => {
            // A lock is a matter of each desktop there: it is left unread.
            if values.pause_on_low_power {
                power.low_power = std::fs::read_to_string(&sources.platform_profile).is_ok_and(|profile| profile.trim() == "low-power");
            }
            if values.pause_on_battery {
                power.on_battery = linux_on_battery(&sources.power_supply);
            }
        }
        Platform::Other => {}
    }
    power
}

/// The tool's output, or None when it is missing or fails.
fn said(tool: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new(tool).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `ioreg -n Root -d1` lists the console session with `"CGSSessionScreenIsLocked"=Yes` while the screen is locked.
fn mac_locked(text: &str) -> bool {
    let text: String = text.chars().filter(|letter| !letter.is_whitespace()).collect();
    text.contains("\"CGSSessionScreenIsLocked\"=Yes") || text.contains("\"IOConsoleLocked\"=Yes")
}

/// `pmset -g` has a line ` lowpowermode 1` under the active profile.
fn mac_low_power(text: &str) -> bool {
    text.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("lowpowermode") && words.next() == Some("1")
    })
}

/// A battery that discharges; a desktop has none.
fn linux_on_battery(power_supply: &Path) -> bool {
    let Ok(supplies) = std::fs::read_dir(power_supply) else { return false };
    supplies.flatten().any(|supply| {
        let field = |name: &str| std::fs::read_to_string(supply.path().join(name)).unwrap_or_default();
        field("type").trim() == "Battery" && field("status").trim() == "Discharging"
    })
}

/// The last reading, kept for as long as the profile says it is good for.
#[derive(Default)]
pub struct Monitor {
    last: Mutex<Option<(Instant, Values, Power)>>,
}

impl Monitor {
    pub fn current(&self, sources: &Sources, values: &Values) -> Power {
        if !watched(values) {
            return Power::default();
        }
        let mut last = self.last.lock().unwrap();
        // A changed profile reads other things: its first reading is never an older one.
        if let Some((at, read_for, power)) = *last
            && read_for == *values
            && at.elapsed() < Duration::from_secs(u64::from(values.power_check_seconds))
        {
            return power;
        }
        let power = read(sources, values);
        *last = Some((Instant::now(), *values, power));
        power
    }
}
