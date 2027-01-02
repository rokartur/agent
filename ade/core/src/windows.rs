//! The Win32 calls behind ADE's Windows branches.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Read as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, IntoRawHandle as _, OwnedHandle};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SHARING_VIOLATION, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, SYSTEMTIME, WAIT_TIMEOUT, WPARAM};
use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType, LockFile, UnlockFile};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT, GetConsoleCP, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler, SetStdHandle,
};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW, SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW, WM_SETTINGCHANGE, WNDCLASSW,
};

pub mod private_dir;

/// Keeps `ssh`, which git and the forges' programs start, from asking on the console `share_console` made, where nobody
/// would see the question: Windows' own ssh waits there without end, while Git's finds no terminal in it. It asks the
/// user's `SSH_ASKPASS` program instead and refuses without one. git passes over an empty name.
pub fn ask_on_no_console(command: &mut Command) {
    let own = command.get_envs().find(|(name, _)| name.eq_ignore_ascii_case("SSH_ASKPASS")).map(|(_, value)| value.is_some());
    if !own.unwrap_or_else(|| std::env::var_os("SSH_ASKPASS").is_some()) {
        command.env("SSH_ASKPASS", "");
    }
    command.env("SSH_ASKPASS_REQUIRE", "force");
}

/// FILETIME counts 100 ns ticks from 1601; the Unix epoch is this many seconds later.
const EPOCH_GAP: u64 = 11_644_473_600;

/// Adds to the app's `PATH` the folders the user's and the computer's saved one gained since the app started, as a new
/// terminal would see them. What the app already has stays first.
pub fn refresh_path() {
    let saved = [saved_path(windows_registry::CURRENT_USER, "Environment"), saved_path(windows_registry::LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")];
    let path = saved.into_iter().flatten().fold(crate::agents::path(), |path, saved| joined(&path, &saved));
    // SAFETY: Windows takes a lock of its own around every read and write of the environment.
    unsafe { std::env::set_var("PATH", path) };
}

/// The `Path` under `key`, with its `%VARS%` filled in.
fn saved_path(root: &windows_registry::Key, key: &str) -> Option<OsString> {
    let text = root.open(key).ok()?.get_string("Path").ok()?;
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: a null buffer of length 0 asks for the length, the terminator included.
    let length = unsafe { ExpandEnvironmentStringsW(text.as_ptr(), std::ptr::null_mut(), 0) };
    let mut expanded = vec![0u16; length as usize];
    // SAFETY: the buffer has `length` units, and `text` ends with a zero.
    let written = unsafe { ExpandEnvironmentStringsW(text.as_ptr(), expanded.as_mut_ptr(), length) } as usize;
    expanded.get(..written.checked_sub(1)?).map(std::os::windows::ffi::OsStringExt::from_wide)
}

/// `path` with the folders of `more` it lacks at its end. Windows compares names without case.
fn joined(path: &OsStr, more: &OsStr) -> OsString {
    let same = |folder: &PathBuf| folder.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let mut folders: Vec<PathBuf> = std::env::split_paths(path).collect();
    for folder in std::env::split_paths(more) {
        if !folder.as_os_str().is_empty() && !folders.iter().any(|known| same(known) == same(&folder)) {
            folders.push(folder);
        }
    }
    std::env::join_paths(folders).unwrap_or_else(|_| path.into())
}

/// The byte that stands for the right to write a log, by the halves of its offset. Windows refuses every other handle a
/// read of a locked byte, so it lies past any content. `File::try_lock` locks it with the rest of the file.
const WRITERS_BYTE: (u32, u32) = (0, 1 << 30);

/// Keeps other writers out of `file` without waiting, and lets readers in.
pub(crate) fn lock_writers(file: &File) -> io::Result<()> {
    // SAFETY: the handle is open for the life of `file`.
    if unsafe { LockFile(file.as_raw_handle(), WRITERS_BYTE.0, WRITERS_BYTE.1, 1, 0) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Gives up the lock of `lock_writers`; without one it changes nothing.
pub(crate) fn unlock_writers(file: &File) {
    // SAFETY: the handle is open for the life of `file`.
    unsafe { UnlockFile(file.as_raw_handle(), WRITERS_BYTE.0, WRITERS_BYTE.1, 1, 0) };
}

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

/// Waits until no program holds the folder `root` or one inside it, as a program holds its working directory. Windows
/// does not delete such a folder, and git finds that out only after it deleted everything in it.
pub fn wait_unused(root: &Path, limit: Duration) -> Result<(), String> {
    let deadline = Instant::now() + limit;
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        // A link is opened itself, never what it leads to.
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
        let held = || OpenOptions::new().access_mode(DELETE).custom_flags(flags).open(&folder).is_err_and(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32));
        while held() {
            if Instant::now() >= deadline {
                let folder = crate::workspace::plain_path(folder.clone());
                return Err(format!("Another program uses {}, so Windows cannot delete it. Nothing was removed. Close the terminals and editors open there and try again.", folder.display()));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        folders.extend(std::fs::read_dir(&folder).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()));
    }
    Ok(())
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

/// Sends `()` on each change of a system setting, the animation one among them. A hidden
/// top-level window of ADE's own, on a thread of its own, takes the broadcast.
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

/// Prints a command's answer in the terminal it was typed in. Windows starts a release build, which is a windowed
/// program, without that console. Output sent to a pipe or a file keeps going there.
pub fn attach_console() {
    // SAFETY: plain integers. It fails, and nothing changes, without a parent console or with one attached already.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
        return;
    }
    for stream in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: both calls only read; a handle that is not this process's own has no type.
        if matches!(unsafe { GetFileType(GetStdHandle(stream)) }, FILE_TYPE_DISK | FILE_TYPE_PIPE) {
            continue;
        }
        if let Ok(console) = File::options().read(true).write(true).open("CONOUT$") {
            // SAFETY: the handle stays open as the stream for the life of the process.
            unsafe { SetStdHandle(stream, console.into_raw_handle()) };
        }
    }
}

/// Gives this process a console without a window, which the programs it starts then share. Windows starts a release
/// build, a windowed program, without a console, and would open one for each git or agent: a window that flashes up, and
/// ten times the wait for a short command.
pub fn share_console() -> io::Result<()> {
    // SAFETY: reads this process's console, 0 without one.
    if unsafe { GetConsoleCP() } != 0 {
        return Ok(());
    }
    // Windows 10 makes a console without a window only with a new process. This one holds it until this process has it too.
    let mut holder = Command::new("cmd").args(["/d", "/c", "echo ready& set /p done="]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn()?;
    let ready = holder.stdout.take().expect("stdout is piped").read_exact(&mut [0]);
    // SAFETY: a plain integer; the holder runs until its stdin closes, so the pid is still its own.
    let attached = ready.and_then(|()| if unsafe { AttachConsole(holder.id()) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) });
    drop(holder.stdin.take());
    holder.wait()?;
    attached?;
    // SAFETY: the handler is a function of this program. Children do not inherit it, unlike the state a null handler sets.
    if unsafe { SetConsoleCtrlHandler(Some(outlive_interrupt), 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A program that interrupts its whole console must not end the app that shares it.
unsafe extern "system" fn outlive_interrupt(event: u32) -> i32 {
    i32::from(matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT))
}
