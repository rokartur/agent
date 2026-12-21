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
/// The page's own repeats follow it (`ade/web/src/background-probe.ts`): a pause holds the re-reads of the pull request
/// pages, and the fetch of automatic pull waits `git_fetch_seconds`. What the user starts and what serves running work
/// do not: the local Git status, a push, and the pull request watch (`forge::watch::Timing`) keep their own pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Schedule {
    /// Seconds between the fetches of automatic pull; 0 while the profile turns the repeat off or a pause holds.
    pub git_fetch_seconds: u32,
    /// Seconds between health checks of the agent providers; 0 while they are off or a pause holds. No check is paced
    /// by it yet.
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

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::super::activity::{Profile, preset};
    use super::*;

    /// Fake `pmset` and `ioreg` that answer from files beside them and log each call, and a scratch sysfs.
    struct Scratch(tempfile::TempDir);

    impl Scratch {
        fn new() -> Scratch {
            let scratch = Scratch(tempfile::tempdir().unwrap());
            scratch.tool("pmset", "#!/bin/sh\ndir=${0%/*}\necho \"pmset $*\" >> \"$dir/calls.log\"\nif [ \"$2\" = batt ]; then /bin/cat \"$dir/batt\"; else /bin/cat \"$dir/settings\"; fi\n");
            scratch.tool("ioreg", "#!/bin/sh\ndir=${0%/*}\necho \"ioreg $*\" >> \"$dir/calls.log\"\n/bin/cat \"$dir/console\"\n");
            scratch.set("batt", "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n");
            scratch.set("settings", "System-wide power settings:\nCurrently in use:\n lowpowermode         0\n sleep                10\n");
            scratch.set("console", "+-o Root  <class IORegistryEntry>\n    {\n      \"IOConsoleUsers\" = ({\"kCGSSessionOnConsoleKey\"=Yes,\"kCGSSessionUserNameKey\"=\"ada\"})\n    }\n");
            scratch
        }

        fn tool(&self, name: &str, script: &str) {
            let path = self.0.path().join(name);
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        fn set(&self, name: &str, text: &str) {
            let path = self.0.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn sources(&self, platform: Platform) -> Sources {
            let dir = self.0.path();
            Sources { platform, pmset: dir.join("pmset"), ioreg: dir.join("ioreg"), power_supply: dir.join("power_supply"), platform_profile: dir.join("platform_profile") }
        }

        fn calls(&self) -> String {
            std::fs::read_to_string(self.0.path().join("calls.log")).unwrap_or_default()
        }
    }

    const EVERY: Values = Values { git_fetch_seconds: 30, health_check_seconds: 300, power_check_seconds: 30, pause_when_locked: true, pause_on_low_power: true, pause_on_battery: true };

    #[test]
    fn the_pauses_follow_the_lock_the_battery_and_low_power_of_a_mac() {
        let scratch = Scratch::new();
        let mac = scratch.sources(Platform::Mac);
        assert_eq!(read(&mac, &EVERY), Power::default());
        assert_eq!(pause(&EVERY, &read(&mac, &EVERY)), Pause::No);

        scratch.set("batt", "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t71%; discharging; 4:10 remaining present: true\n");
        assert_eq!(read(&mac, &EVERY), Power { on_battery: true, ..Power::default() });
        assert_eq!(pause(&EVERY, &read(&mac, &EVERY)), Pause::Battery);
        assert_eq!(pause(&preset(Profile::Balanced), &read(&mac, &EVERY)), Pause::No, "Balanced goes on when on battery");
        assert_eq!(pause(&preset(Profile::BatterySaver), &read(&mac, &EVERY)), Pause::Battery);

        scratch.set("settings", "Currently in use:\n lowpowermode         1\n sleep                10\n");
        assert_eq!(pause(&preset(Profile::Balanced), &read(&mac, &EVERY)), Pause::LowPower);
        assert_eq!(pause(&preset(Profile::Performance), &read(&mac, &EVERY)), Pause::No);

        scratch.set("console", "+-o Root\n    {\n      \"IOConsoleUsers\" = ({\"CGSSessionScreenIsLocked\"=Yes,\"kCGSSessionOnConsoleKey\"=Yes})\n    }\n");
        assert_eq!(read(&mac, &EVERY), Power { locked: true, low_power: true, on_battery: true });
        for profile in [Profile::Balanced, Profile::Performance, Profile::BatterySaver] {
            assert_eq!(pause(&preset(profile), &read(&mac, &EVERY)), Pause::Locked, "{profile:?}");
        }
        assert_eq!(serde_json::to_value(Pause::LowPower).unwrap(), "low-power");
    }

    #[test]
    fn a_pause_holds_every_probe_off_and_the_schedule_says_when_to_ask_again() {
        let balanced = preset(Profile::Balanced);
        let running = schedule(&balanced, &Power::default());
        assert_eq!((running.git_fetch_seconds, running.health_check_seconds, running.power_check_seconds, running.paused), (30, 300, 30, Pause::No));
        // A pause the profile honors holds both probes off; the interval to ask again stays, or the pause would never end.
        let low = Power { low_power: true, ..Power::default() };
        let held = schedule(&balanced, &low);
        assert_eq!((held.git_fetch_seconds, held.health_check_seconds, held.power_check_seconds, held.paused, held.power), (0, 0, 30, Pause::LowPower, low));
        // One it does not honor changes nothing.
        let on_battery = Power { on_battery: true, ..Power::default() };
        assert_eq!(schedule(&balanced, &on_battery).git_fetch_seconds, 30);
        assert_eq!(schedule(&preset(Profile::BatterySaver), &on_battery).paused, Pause::Battery);
        // A fetch the profile turns off stays off without a pause, and a profile that pauses for nothing never asks again.
        let saver = schedule(&preset(Profile::BatterySaver), &Power::default());
        assert_eq!((saver.git_fetch_seconds, saver.health_check_seconds, saver.paused), (0, 900, Pause::No));
        let quiet = Values { pause_when_locked: false, pause_on_low_power: false, pause_on_battery: false, ..EVERY };
        let never = schedule(&quiet, &Power { locked: true, low_power: true, on_battery: true });
        assert_eq!((never.git_fetch_seconds, never.power_check_seconds, never.paused), (30, 0, Pause::No));
    }

    #[test]
    fn an_unknown_state_never_pauses_and_a_profile_without_pauses_runs_no_tool() {
        let scratch = Scratch::new();
        let mac = scratch.sources(Platform::Mac);
        let quiet = Values { pause_when_locked: false, pause_on_low_power: false, pause_on_battery: false, ..EVERY };
        let monitor = Monitor::default();
        assert_eq!(monitor.current(&mac, &quiet), Power::default());
        assert_eq!(scratch.calls(), "", "nothing to pause for, nothing to read");

        // Only what the profile pauses for is asked.
        let performance = preset(Profile::Performance);
        assert_eq!(monitor.current(&mac, &performance), Power::default());
        assert_eq!(scratch.calls(), "ioreg -n Root -d1\n");
        // A reading is good for the profile's interval; another profile reads anew.
        monitor.current(&mac, &performance);
        assert_eq!(scratch.calls(), "ioreg -n Root -d1\n");
        monitor.current(&mac, &EVERY);
        assert_eq!(scratch.calls(), "ioreg -n Root -d1\nioreg -n Root -d1\npmset -g\npmset -g batt\n");

        // Tools that fail or are missing, and a platform nothing is read on.
        scratch.tool("pmset", "#!/bin/sh\necho \"Now drawing from 'Battery Power'\"\nexit 1\n");
        std::fs::remove_file(mac.ioreg.clone()).unwrap();
        assert_eq!(read(&mac, &EVERY), Power::default());
        scratch.set("batt", "Now drawing from 'Battery Power'\n");
        assert_eq!(read(&scratch.sources(Platform::Other), &EVERY), Power::default());
    }

    #[test]
    fn linux_reads_the_battery_and_the_platform_profile_from_sysfs() {
        let scratch = Scratch::new();
        let linux = scratch.sources(Platform::Linux);
        assert_eq!(read(&linux, &EVERY), Power::default(), "a desktop has no battery and no profile file");
        scratch.set("power_supply/AC/type", "Mains\n");
        scratch.set("power_supply/AC/online", "0\n");
        scratch.set("power_supply/BAT0/type", "Battery\n");
        scratch.set("power_supply/BAT0/status", "Charging\n");
        scratch.set("platform_profile", "balanced\n");
        assert_eq!(read(&linux, &EVERY), Power::default());
        scratch.set("power_supply/BAT0/status", "Discharging\n");
        scratch.set("platform_profile", "low-power\n");
        assert_eq!(read(&linux, &EVERY), Power { locked: false, low_power: true, on_battery: true });
        assert_eq!(scratch.calls(), "", "no tool runs on Linux");
    }
}
