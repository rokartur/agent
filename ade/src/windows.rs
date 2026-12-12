//! The Win32 calls behind ADE's Windows branches.

use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::process::Child;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, SYSTEMTIME, SysAllocString, SysFreeString, WAIT_TIMEOUT, WPARAM};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, SetStdHandle};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::UI::Accessibility::{NotificationKind_Other, NotificationProcessing_ImportantMostRecent, UiaHostProviderFromHwnd, UiaRaiseNotificationEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW, SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW, WM_SETTINGCHANGE, WNDCLASSW,
};

/// FILETIME counts 100 ns ticks from 1601; the Unix epoch is this many seconds later.
const EPOCH_GAP: u64 = 11_644_473_600;

/// A job object: the processes assigned to it and every process they start, which a kill of one pid would miss.
pub struct Job(OwnedHandle);

impl Job {
    /// Puts `child` in a new job. With `kill_on_close` the job's processes end when its last handle closes, so with
    /// ADE itself, a crash included.
    pub fn for_child(child: &Child, kill_on_close: bool) -> io::Result<Job> {
        // SAFETY: null attributes and name make an anonymous job; a non-null handle is owned below.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: CreateJobObjectW returned a new handle that nothing else owns.
        let job = Job(unsafe { OwnedHandle::from_raw_handle(handle) });
        if kill_on_close {
            // SAFETY: an all-zero JOBOBJECT_EXTENDED_LIMIT_INFORMATION is a valid one with no limits.
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `limits` is the struct the class names, and its size is passed with it.
            let set = unsafe { SetInformationJobObject(job.handle(), JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32) };
            if set == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        // SAFETY: both handles are open; a child that already exited fails here with an error, not undefined behavior.
        if unsafe { AssignProcessToJobObject(job.handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Ends every process in the job.
    pub fn terminate(&self) {
        // SAFETY: the handle is open for the life of `self`.
        unsafe { TerminateJobObject(self.handle(), 1) };
    }

    fn handle(&self) -> HANDLE {
        self.0.as_raw_handle()
    }
}

/// Whether process `pid` still runs. A pid that `OpenProcess` refuses is taken as gone.
pub fn alive(pid: u32) -> bool {
    // SAFETY: plain integers; a non-null handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if process.is_null() {
        return false;
    }
    // SAFETY: `process` is open with SYNCHRONIZE access, and closed right after.
    unsafe {
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        running
    }
}

/// Ends process `pid`; Windows has no signal to ask it first.
pub fn terminate(pid: u32) {
    // SAFETY: plain integers; a non-null handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if !process.is_null() {
        // SAFETY: `process` is open with terminate access, and closed right after.
        unsafe {
            TerminateProcess(process, 1);
            CloseHandle(process);
        }
    }
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// This process's start, user and kernel times.
fn process_times() -> (FILETIME, FILETIME, FILETIME) {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: the pseudo handle of this process needs no closing, and every out pointer is a live FILETIME.
    let read = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    assert_ne!(read, 0, "GetProcessTimes failed: {}", io::Error::last_os_error());
    (created, user, kernel)
}

pub fn ms_since_process_start() -> f64 {
    let (created, _, _) = process_times();
    let started = UNIX_EPOCH + Duration::from_nanos(ticks(created) * 100) - Duration::from_secs(EPOCH_GAP);
    SystemTime::now().duration_since(started).expect("process started in the future").as_secs_f64() * 1000.0
}

/// The process's CPU seconds so far and its peak working set in bytes.
pub fn usage() -> (f64, u64) {
    let (_, user, kernel) = process_times();
    // SAFETY: an all-zero PROCESS_MEMORY_COUNTERS is valid, and its size is passed with it.
    let mut memory: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: as above, on this process's pseudo handle.
    assert_ne!(unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut memory, size) }, 0, "K32GetProcessMemoryInfo failed");
    ((ticks(user) + ticks(kernel)) as f64 / 1e7, memory.PeakWorkingSetSize as u64)
}

/// `seconds` since the Unix epoch in the system's time zone, with that zone's daylight saving rules, and the zone's
/// offset east of UTC in seconds at that time.
pub fn local(seconds: u64) -> (SYSTEMTIME, i64) {
    let filetime = |ticks: u64| FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let utc_ticks = (seconds + EPOCH_GAP) * 10_000_000;
    // SAFETY: all-zero SYSTEMTIMEs are plain out structs, and every pointer is to a live local.
    let (local, local_ticks) = unsafe {
        let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        let mut local_time = filetime(0);
        let converted =
            FileTimeToSystemTime(&filetime(utc_ticks), &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0 && SystemTimeToFileTime(&local, &mut local_time) != 0;
        assert!(converted, "cannot convert {seconds} to local time: {}", io::Error::last_os_error());
        (local, ticks(local_time))
    };
    (local, (local_ticks as i64 - utc_ticks as i64) / 10_000_000)
}

/// Whether "Show animations in Windows" is off.
pub fn reduces_motion() -> bool {
    let mut animates: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animates).cast(), 0) };
    animates == 0
}

static ANIMATION_CHANGED: OnceLock<async_channel::Sender<()>> = OnceLock::new();

/// Sends `()` on each change of a system setting, the animation one among them. gpui's windows pass WM_SETTINGCHANGE on only for the theme, so
/// a hidden top-level window of ADE's own, on a thread of its own, takes the broadcast.
pub fn observe_animation_setting(changed: async_channel::Sender<()>) {
    if ANIMATION_CHANGED.set(changed).is_err() {
        return;
    }
    std::thread::spawn(|| {
        let class: Vec<u16> = "ade-settings\0".encode_utf16().collect();
        // SAFETY: the class name outlives the window, which lives as long as this thread; the out MSG is a live local.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let mut window_class: WNDCLASSW = std::mem::zeroed();
            window_class.lpfnWndProc = Some(on_message);
            window_class.hInstance = instance;
            window_class.lpszClassName = class.as_ptr();
            RegisterClassW(&window_class);
            let window = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), instance, std::ptr::null());
            if window.is_null() {
                return eprintln!("ade: cannot watch the animation setting: {}", io::Error::last_os_error());
            }
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    });
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Any setting: a re-read costs one call, and the wparam a change carries is not documented per setting.
    if message == WM_SETTINGCHANGE
        && let Some(changed) = ANIMATION_CHANGED.get()
    {
        let _ = changed.try_send(());
    }
    // SAFETY: the arguments are the ones Windows passed in.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Has UI Automation readers (Narrator, NVDA) say `text` for `window` without moving their focus; a newer status
/// replaces one not yet read.
pub fn announce(window: HWND, text: &str) -> io::Result<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let activity: Vec<u16> = "ade-status\0".encode_utf16().collect();
    let mut provider = std::ptr::null_mut();
    // SAFETY: both strings are NUL-terminated and live through the call; the provider is released once, after it.
    unsafe {
        hresult(UiaHostProviderFromHwnd(window, &mut provider))?;
        let (display, activity) = (SysAllocString(text.as_ptr()), SysAllocString(activity.as_ptr()));
        let raised = UiaRaiseNotificationEvent(provider, NotificationKind_Other, NotificationProcessing_ImportantMostRecent, display, activity);
        SysFreeString(display);
        SysFreeString(activity);
        // IUnknown::Release, the third entry of any COM object's vtable.
        let vtable = *(provider as *const *const [unsafe extern "system" fn(*mut std::ffi::c_void) -> u32; 3]);
        ((*vtable)[2])(provider);
        hresult(raised)
    }
}

fn hresult(code: windows_sys::core::HRESULT) -> io::Result<()> {
    if code < 0 { Err(io::Error::from_raw_os_error(code)) } else { Ok(()) }
}

/// Points this process's stderr at a new pipe. Returns the stderr it had, None when it had none (a window started from
/// Explorer), and the pipe's read end. std looks the handle up on each write, and a child takes it at spawn.
pub fn redirect_stderr() -> io::Result<(Option<File>, File)> {
    let (mut reader, mut writer) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: both out pointers are live locals.
    if unsafe { CreatePipe(&mut reader, &mut writer, std::ptr::null(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetStdHandle only reads; the write end stays open as stderr for the life of the process.
    let terminal = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    if unsafe { SetStdHandle(STD_ERROR_HANDLE, writer) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let terminal = (!terminal.is_null() && terminal != INVALID_HANDLE_VALUE).then(|| {
        // SAFETY: the handle stderr had, which nothing else uses since SetStdHandle replaced it.
        unsafe { File::from_raw_handle(terminal) }
    });
    // SAFETY: CreatePipe returned a new read handle that nothing else owns.
    Ok((terminal, unsafe { File::from_raw_handle(reader) }))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, SPI_SETCLIENTAREAANIMATION, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE};

    use super::*;

    fn until(what: &str, done: impl Fn() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn size(path: &Path) -> u64 {
        std::fs::metadata(path).map_or(0, |meta| meta.len())
    }

    #[test]
    fn a_stopped_agent_ends_with_the_processes_it_started() {
        let out = std::env::temp_dir().join(format!("ade-agent-job-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&out);
        // ping writes a line a second, from cmd's child: a grandchild of this test.
        let command = ["cmd".to_string(), "/c".to_string(), format!("ping -n 30 127.0.0.1 > {}", out.display())];
        let (rpc, _stdout) = crate::agents::rpc::Rpc::spawn(&command, ".", &[]).unwrap();
        until("ping's first line", || size(&out) > 0);
        rpc.kill().join().unwrap();
        let stopped = size(&out);
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(size(&out), stopped, "ping still writes");
    }

    #[test]
    fn a_schedule_runs_at_its_local_time() {
        let zone = Command::new("tzutil").arg("/g").output().unwrap();
        let zone = String::from_utf8(zone.stdout).unwrap();
        let set = |zone: &str| assert!(Command::new("tzutil").args(["/s", zone]).status().unwrap().success(), "tzutil /s {zone}");
        set("Central European Standard Time");
        // 12:00 UTC on 2026-07-01 and on 2026-01-15: summer and winter time in Warsaw.
        let (summer, winter) = (crate::wake::local(1_782_907_200), crate::wake::local(1_768_478_400));
        // 09:00 in Warsaw on 2026-07-01 is 07:00 UTC.
        let nine = crate::wake::Cron::parse("0 9 * * *").unwrap().next_after(1_782_864_000_000);
        set(zone.trim());
        assert_eq!((summer.hour, summer.offset, winter.hour, winter.offset), (14, 7200, 13, 3600));
        assert_eq!(nine, Some(1_782_889_200_000));
    }

    /// UI Automation takes the notification; that Narrator reads it aloud is checked by ear (#486).
    #[test]
    fn an_announcement_is_raised_on_the_window() {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // SAFETY: a plain hidden window of a system class, destroyed below.
        let window = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) };
        assert!(!window.is_null(), "{}", io::Error::last_os_error());
        let announced = announce(window, "Session finished");
        // SAFETY: the window made above.
        unsafe { DestroyWindow(window) };
        announced.unwrap();
    }

    #[test]
    fn turning_animations_off_reaches_the_app() {
        let set = |on: bool| {
            // SAFETY: SPI_SETCLIENTAREAANIMATION takes the BOOL in the pointer argument itself.
            let changed = unsafe { SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, on as usize as *mut std::ffi::c_void, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) };
            assert_ne!(changed, 0, "{}", io::Error::last_os_error());
        };
        let before = reduces_motion();
        let (changed, changes) = async_channel::unbounded();
        observe_animation_setting(changed);
        // The window that takes the broadcast exists once the thread has made it.
        std::thread::sleep(Duration::from_millis(500));
        set(false);
        let started = Instant::now();
        let mut heard = false;
        while !heard && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
            heard = changes.try_recv().is_ok();
        }
        let reduced = reduces_motion();
        set(!before);
        assert!(heard && reduced, "heard the change: {heard}, reads it: {reduced}");
    }

    /// Runs in a child test process: `capture` takes over the process's stderr.
    #[test]
    fn stderr_lands_in_the_log() {
        if let Some(log) = std::env::var_os("ADE_TEST_STDERR_LOG") {
            crate::diagnostics::capture(Path::new(&log)).unwrap();
            eprintln!("from the window");
            Command::new("cmd").args(["/c", "echo from a child 1>&2"]).status().unwrap();
            std::thread::sleep(Duration::from_millis(500));
            return;
        }
        let log = std::env::temp_dir().join(format!("ade-stderr-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&log);
        let exe = std::env::current_exe().unwrap();
        let status = Command::new(exe).args(["windows::tests::stderr_lands_in_the_log", "--exact", "--nocapture"]).env("ADE_TEST_STDERR_LOG", &log).status().unwrap();
        assert!(status.success());
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("from the window") && text.contains("from a child"), "{text}");
    }
}
