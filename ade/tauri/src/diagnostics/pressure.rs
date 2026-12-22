//! Sidebar pressure signals (BAR-68..70). Severe thresholds and hysteresis follow T3 Code
//! resourceTelemetry/HostResources.ts, 3f4e5a218 (MIT, public/licenses/t3-code-MIT.txt).
//! The sampler is shared by all windows. A linked computer can read notices, never process or session data.
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use super::{Diagnostics, locked};

const GIB: u64 = 1 << 30;
const GAP: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum PressureKind {
    Memory,
    Disk,
    Cpu,
    Io,
}

#[derive(Clone, Debug, Deserialize, Serialize, specta::Type)]
pub struct PressureNotice {
    pub kind: PressureKind,
    /// Absent on hosts that report conditions without distinguishing episodes.
    #[serde(default)]
    pub since: Option<u64>,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct PressureAgent {
    pub session: String,
    pub bytes: u64,
    pub cpu: f64,
    pub turn: String,
}
#[derive(Clone, Default, Debug, Serialize, specta::Type)]
pub struct HostPressure {
    pub notices: Vec<PressureNotice>,
    pub agents: Vec<PressureAgent>,
}

#[derive(Default)]
struct Episode {
    since: Option<u64>,
    missed: u8,
}
impl Episode {
    #[cfg(any(target_os = "linux", test))]
    fn threshold(&self, high: f64) -> f64 {
        if self.since.is_some() { high * 0.4 } else { high }
    }
    fn update(&mut self, now: u64, condition: Option<bool>) {
        match condition {
            None => {
                self.missed = self.missed.saturating_add(1);
                if self.missed >= 6 {
                    self.since = None;
                }
            }
            Some(active) => {
                self.missed = 0;
                self.since = active.then(|| self.since.unwrap_or(now));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Monitor {
    changed: Option<Instant>,
    episodes: [Episode; 4],
    cpu: sysinfo::System,
}
const KINDS: [PressureKind; 4] = [PressureKind::Memory, PressureKind::Disk, PressureKind::Cpu, PressureKind::Io];

fn disk_low(free: u64, total: u64, holding: bool) -> Option<bool> {
    (total > 0).then(|| (free as f64) < (5.0 * GIB as f64).min(total as f64 * 0.05) * if holding { 1.25 } else { 1.0 })
}

#[cfg(unix)]
fn volume(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut result = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: path is a NUL-terminated string; statvfs initializes the full output on success.
    let info = unsafe {
        if libc::statvfs(path.as_ptr(), result.as_mut_ptr()) != 0 {
            return None;
        };
        result.assume_init()
    };
    #[allow(clippy::unnecessary_cast)]
    let sizes = ((info.f_bavail as u64).saturating_mul(info.f_frsize as u64), (info.f_blocks as u64).saturating_mul(info.f_frsize as u64));
    Some(sizes)
}
#[cfg(not(unix))]
fn volume(path: &Path) -> Option<(u64, u64)> {
    sysinfo::Disks::new_with_refreshed_list()
        .list()
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count())
        .map(|disk| (disk.available_space(), disk.total_space()))
}

#[cfg(any(test, target_os = "linux"))]
fn psi(text: &str, line: &str, field: &str) -> Option<f64> {
    let mut row = text.lines().map(str::split_ascii_whitespace).find(|row| row.clone().next() == Some(line))?;
    row.find_map(|pair| pair.split_once('=').filter(|(k, _)| *k == field)?.1.parse().ok()).filter(|n| (0.0..=100.0).contains(n))
}

#[cfg(target_os = "linux")]
fn linux_pressure(name: &str, window: &str, kind: &str) -> Option<f64> {
    let proc = |path: &str| std::fs::read_to_string(path).ok();
    if name != "cpu"
        && let Some(groups) = proc("/proc/self/cgroup")
        && let Some(group) = groups.lines().find_map(|s| s.strip_prefix("0::/"))
        && !group.is_empty()
        && Path::new(group).components().all(|c| matches!(c, std::path::Component::Normal(_)))
        && let Some(value) = proc(&format!("/sys/fs/cgroup/{group}/{name}.pressure")).and_then(|s| psi(&s, kind, window))
    {
        return Some(value);
    }
    let value = psi(&proc(&format!("/proc/pressure/{name}"))?, kind, window)?;
    if name == "memory"
        && let Some(text) = proc("/proc/meminfo")
    {
        let bytes = |key: &str| text.lines().find_map(|s| s.strip_prefix(key)?.split_ascii_whitespace().next()?.parse::<u64>().ok());
        if let (Some(available), Some(total)) = (bytes("MemAvailable:"), bytes("MemTotal:"))
            && total > 0
            && available >= total / 10
        {
            return Some(0.0);
        }
    }
    Some(value)
}

#[cfg(target_os = "macos")]
fn mac_memory(diagnostics: &Diagnostics) -> Option<bool> {
    let mut level = 0_i32;
    let mut size = std::mem::size_of_val(&level);
    // SAFETY: read-only sysctl, with a writable i32 and its exact buffer length.
    let rc = unsafe { libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), (&raw mut level).cast(), &mut size, std::ptr::null_mut(), 0) };
    if rc != 0 || size != std::mem::size_of_val(&level) {
        return None;
    }
    if level < 2 {
        return Some(false);
    }
    let bytes = diagnostics.resources().processes.iter().filter_map(|row| super::process::footprint(row.pid)).fold(0_u64, u64::saturating_add);
    Some(bytes > 8 * GIB)
}

fn overloaded(previous: bool, idle: f64, load: f64, threshold: f64) -> bool {
    idle < if previous { 0.25 } else { 0.10 } && load >= if previous { threshold * 0.4 } else { threshold }
}

impl Monitor {
    fn sample(&mut self, diagnostics: &Diagnostics) -> Vec<PressureNotice> {
        let now = Instant::now();
        let elapsed = self.changed.map(|at| now.saturating_duration_since(at));
        if elapsed.is_none_or(|d| d >= Duration::from_secs(4)) {
            if elapsed.is_some_and(|d| d > GAP) {
                self.episodes = Default::default();
            }
            let at = ade_core::store::now_ms();
            let [memory, disk, cpu, io] = &mut self.episodes;
            self.cpu.refresh_cpu_usage();
            let count = self.cpu.cpus().len();
            let idle = 1.0 - f64::from(self.cpu.global_cpu_usage()) / 100.0;
            #[cfg(target_os = "linux")]
            let cpu_wait = linux_pressure("cpu", "avg60", "some").map(|v| (v, 60.0));
            #[cfg(not(target_os = "linux"))]
            let cpu_wait: Option<(f64, f64)> = None;
            let load = cpu_wait.or_else(|| (count > 0 && !cfg!(windows)).then(|| (sysinfo::System::load_average().one / count as f64, 3.0)));
            if elapsed.is_some_and(|d| d <= GAP) {
                cpu.update(at, load.map(|(value, threshold)| overloaded(cpu.since.is_some(), idle, value, threshold)));
            }
            #[cfg(target_os = "linux")]
            {
                memory.update(at, linux_pressure("memory", "avg10", "full").map(|v| v >= memory.threshold(10.0)));
                io.update(at, linux_pressure("io", "avg60", "full").map(|v| v >= io.threshold(30.0)));
            }
            #[cfg(target_os = "macos")]
            memory.update(at, mac_memory(diagnostics));
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            {
                self.cpu.refresh_memory();
                let total = self.cpu.total_memory();
                memory.update(at, (total > 0).then(|| self.cpu.available_memory() < total / if memory.since.is_some() { 10 } else { 20 }));
            }
            #[cfg(not(target_os = "linux"))]
            io.update(at, None);
            let root = &diagnostics.0.env.root;
            let tree = ade_core::workspace::worktrees_of(root, Path::new(""));
            let volumes = [volume(root), volume(&tree)];
            let mut levels = volumes.into_iter().flatten().filter_map(|(free, total)| disk_low(free, total, disk.since.is_some()));
            let low = levels.next().map(|one| one || levels.any(|v| v));
            disk.update(at, low);
            self.changed = Some(now);
        }
        KINDS.into_iter().zip(&self.episodes).filter_map(|(kind, e)| e.since.map(|since| PressureNotice { kind, since: Some(since) })).collect()
    }
}

pub(crate) fn notices(app: &AppHandle) -> Vec<PressureNotice> {
    let diagnostics = app.state::<Diagnostics>();
    locked(&diagnostics.0.pressure).sample(&diagnostics)
}

#[tauri::command]
pub async fn host_pressure(app: AppHandle, link: Option<String>) -> Result<HostPressure, String> {
    super::blocking(move || {
        if let Some(link) = link {
            return crate::linked_hosts::pressure(&app, &link);
        }
        let notices = notices(&app);
        #[cfg(target_os = "linux")]
        let agents = if notices.iter().any(|n| matches!(n.kind, PressureKind::Cpu | PressureKind::Memory)) {
            let roots = crate::ipc::pressure_agents(&app);
            let rows = app.state::<Diagnostics>().resources().processes;
            rank(roots, rows.iter().map(|r| (r.pid, r.ppid, r.resident_bytes, r.cpu_percent)), notices.iter().any(|n| n.kind == PressureKind::Memory))
        } else {
            Vec::new()
        };
        #[cfg(not(target_os = "linux"))]
        let agents = Vec::new();
        Ok(HostPressure { notices, agents })
    })
    .await
}

#[cfg(any(target_os = "linux", test))]
fn rank(roots: Vec<(u32, String, String)>, rows: impl Iterator<Item = (u32, u32, u64, f64)>, memory: bool) -> Vec<PressureAgent> {
    use std::collections::HashMap;
    let mut agents = HashMap::<u32, PressureAgent>::new();
    for (pid, session, turn) in roots {
        agents.insert(pid, PressureAgent { session, bytes: 0, cpu: 0.0, turn });
    }
    // The diagnostics snapshot is parent first. A nested agent owns its own subtree.
    let mut owners = HashMap::<u32, u32>::new();
    for (pid, parent, bytes, cpu) in rows {
        let Some(owner) = agents.contains_key(&pid).then_some(pid).or_else(|| owners.get(&parent).copied()) else { continue };
        owners.insert(pid, owner);
        if let Some(agent) = agents.get_mut(&owner) {
            agent.bytes = agent.bytes.saturating_add(bytes);
            agent.cpu += cpu.max(0.0);
        }
    }
    let mut out: Vec<_> = agents.into_values().filter(|a| if memory { a.bytes > 0 } else { a.cpu >= 25.0 }).collect();
    out.sort_by(|a, b| if memory { b.bytes.cmp(&a.bytes) } else { b.cpu.total_cmp(&a.cpu) }.then_with(|| a.session.cmp(&b.session)));
    out.truncate(3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pressure_requires_waiting_and_saturation_and_clears_after_lost_samples() {
        assert!(!overloaded(false, 0.5, 91.0, 60.0));
        assert!(!overloaded(false, 0.01, 2.0, 3.0));
        assert!(overloaded(false, 0.03, 3.0, 3.0));
        assert!(overloaded(true, 0.2, 25.0, 60.0));
        assert_eq!(disk_low(4 * GIB, 100 * GIB, false), Some(true));
        assert_eq!(disk_low(GIB, 10 * GIB, false), Some(false));
        assert_eq!(disk_low(6 * GIB, 200 * GIB, true), Some(true));
        assert_eq!(disk_low(0, 0, false), None);
        let mut e = Episode::default();
        e.update(1, Some(true));
        e.update(2, Some(true));
        assert_eq!(e.since, Some(1));
        assert_eq!(e.threshold(30.0), 12.0);
        for _ in 0..5 {
            e.update(3, None)
        }
        assert_eq!(e.since, Some(1));
        e.update(4, None);
        assert_eq!(e.since, None);
        e.update(5, Some(true));
        assert_eq!(e.since, Some(5));
        e.update(6, Some(false));
        assert_eq!(e.since, None);
    }
    #[test]
    fn linux_psi_reads_only_the_requested_measurement() {
        let s = "some avg10=1.25 avg60=67.36 total=43\nfull avg10=10.14 avg60=32.4 total=120\n";
        assert_eq!(psi(s, "some", "avg60"), Some(67.36));
        assert_eq!(psi(s, "full", "avg10"), Some(10.14));
        assert_eq!(psi(s, "full", "avg60"), Some(32.4));
        for raw in ["", "full avg60=NaN", "full avg60=-1", "full avg60=110", "full avg600=1"] {
            assert_eq!(psi(raw, "full", "avg60"), None);
        }
    }
    #[test]
    fn linux_agents_own_only_their_own_children_and_tiny_cpu_use_is_not_ranked() {
        let rows = [(1, 0, 100, 80.0), (2, 1, 100, 1.0), (3, 2, 400, 2.0), (4, 2, 200, 30.0), (5, 4, 50, 45.0), (6, 1, 350, 18.0)];
        let roots = || vec![(2, "a".into(), "first".into()), (4, "b".into(), "second".into()), (6, "c".into(), "third".into())];
        let memory = rank(roots(), rows.into_iter(), true);
        assert_eq!(memory.iter().map(|a| (&*a.session, a.bytes)).collect::<Vec<_>>(), [("a", 500), ("c", 350), ("b", 250)]);
        let cpu = rank(roots(), rows.into_iter(), false);
        assert_eq!(cpu.len(), 1);
        assert_eq!((&*cpu[0].session, cpu[0].cpu, &*cpu[0].turn), ("b", 75.0, "second"));
    }
    #[test]
    fn ranking_is_stable_at_the_cutoff_and_drops_absent_processes() {
        let roots = || ["d", "c", "b", "a", "missing"].iter().enumerate().map(|(i, id)| (i as u32 + 1, id.to_string(), format!("turn-{id}"))).collect();
        let rows = [(1, 0, 100, 25.0), (2, 0, 100, 25.0), (3, 0, 100, 25.0), (4, 0, 100, 25.0), (10, 0, u64::MAX, 900.0)];
        for memory in [true, false] {
            let ranked = rank(roots(), rows.into_iter(), memory);
            assert_eq!(ranked.iter().map(|agent| agent.session.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
            assert_eq!(ranked[0].turn, "turn-a");
        }
    }

    #[test]
    fn remote_episodes_without_a_start_time_are_accepted() {
        let notice: PressureNotice = serde_json::from_str(r#"{"kind":"io"}"#).unwrap();
        assert_eq!(notice.since, None);
        assert_eq!(notice.kind, PressureKind::Io);
        assert!(serde_json::from_str::<PressureNotice>(r#"{"kind":"other"}"#).is_err());
    }
}
