//! Notification sounds: a system sound's name (`Glass` on macOS) or a sound file's path.

use std::path::PathBuf;

/// Plays through systemsoundserverd, not NSSound: NSSound opens an audio queue in ADE itself, and on an output device
/// that also has inputs (a USB audio interface) coreaudiod then asks for the microphone ADE declares for dictation.
#[cfg(target_os = "macos")]
pub fn play(sound: &str) {
    use std::collections::HashMap;
    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn AudioServicesCreateSystemSoundID(url: *const std::ffi::c_void, id: *mut u32) -> i32;
        fn AudioServicesPlayAlertSound(id: u32);
    }
    thread_local! {
        static IDS: std::cell::RefCell<HashMap<PathBuf, u32>> = Default::default();
    }
    let Some(file) = sound_file(sound, &sound_dirs()) else { return };
    let id = IDS.with_borrow_mut(|ids| {
        if let Some(id) = ids.get(&file) {
            return Some(*id);
        }
        let url = objc2_foundation::NSURL::fileURLWithPath(&objc2_foundation::NSString::from_str(&file.to_string_lossy()));
        let mut id = 0;
        // NSURL is toll-free bridged to the CFURLRef this takes.
        let status = unsafe { AudioServicesCreateSystemSoundID(objc2::rc::Retained::as_ptr(&url).cast(), &mut id) };
        (status == 0).then(|| *ids.entry(file.clone()).or_insert(id))
    });
    if let Some(id) = id {
        unsafe { AudioServicesPlayAlertSound(id) };
    }
}

#[cfg(windows)]
pub fn play(sound: &str) {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
    let Some(file) = sound_file(sound, &sound_dirs()) else { return };
    let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // Safe: a NUL-terminated path; SND_ASYNC copies it before returning.
    unsafe { PlaySoundW(wide.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_ASYNC | SND_NODEFAULT) };
}

/// PulseAudio's player, which PipeWire's pulse server also serves; `pw-play` where only PipeWire's tools are installed.
#[cfg(target_os = "linux")]
pub fn play(sound: &str) {
    use std::process::{Command, Stdio};
    let Some(file) = sound_file(sound, &sound_dirs()) else { return };
    for player in ["paplay", "pw-play"] {
        if Command::new(player).arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok() {
            return;
        }
    }
    eprintln!("ade: no paplay or pw-play to play {}", file.display());
}

/// Where NSSound's `soundNamed` looks for a system sound's name, in its order.
#[cfg(target_os = "macos")]
fn sound_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join("Library/Sounds")).into_iter().collect();
    dirs.extend(["/Library/Sounds", "/System/Library/Sounds"].map(PathBuf::from));
    dirs
}

#[cfg(windows)]
fn sound_dirs() -> Vec<PathBuf> {
    vec![PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("Media")]
}

/// The freedesktop sound theme, which every desktop's notification sounds come from.
#[cfg(target_os = "linux")]
fn sound_dirs() -> Vec<PathBuf> {
    vec![PathBuf::from("/usr/share/sounds/freedesktop/stereo")]
}

/// The file `sound` names: a path as it is, a name as the first file in `dirs` with that stem; none for "".
pub fn sound_file(sound: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    if sound.is_empty() {
        return None;
    }
    if sound.contains(['/', '\\']) {
        return Some(sound.into());
    }
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<_> = entries.filter_map(Result::ok).map(|entry| entry.path()).filter(|path| path.file_stem().is_some_and(|stem| stem == sound)).collect();
        files.sort();
        if let Some(file) = files.into_iter().next() {
            return Some(file);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::sound_file;

    #[test]
    fn a_sound_name_resolves_to_the_first_file_with_that_stem() {
        let dir = std::env::temp_dir().join(format!("ade-notify-sounds-{}", std::process::id()));
        let (user, system) = (dir.join("user"), dir.join("system"));
        for (folder, file) in [(&user, "Ping.wav"), (&system, "Ping.aiff"), (&system, "Glass.aiff")] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join(file), b"").unwrap();
        }
        let dirs = [user.clone(), system.clone()];
        assert_eq!(sound_file("Ping", &dirs), Some(user.join("Ping.wav")));
        assert_eq!(sound_file("Glass", &dirs), Some(system.join("Glass.aiff")));
        assert_eq!(sound_file("Missing", &dirs), None);
        assert_eq!(sound_file("/tmp/done.caf", &dirs), Some(PathBuf::from("/tmp/done.caf")));
        assert_eq!(sound_file("", &dirs), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
