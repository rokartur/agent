//! A window snap shot for the draft: a picture of one window from `screencapture`, and its elements read through the
//! accessibility API.

#[cfg(target_os = "macos")]
mod accessibility;
#[cfg(any(test, target_os = "macos"))]
mod elements;
#[cfg(target_os = "macos")]
mod flash;
#[cfg(target_os = "macos")]
pub use flash::flash;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
#[cfg(target_os = "macos")]
use std::time::Instant;

/// How long a window may take to tell its elements, as in T3 Code. No question to the app outlasts `READING`, and the
/// elements read until then are the note's; an app that told none gives the picture alone. `ANSWERING` ends the wait for
/// a read that is stuck elsewhere.
#[cfg(target_os = "macos")]
const READING: Duration = Duration::from_millis(2_500);
const ANSWERING: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub id: u32,
    pub pid: i32,
    pub owner: String,
    pub title: String,
}

impl Window {
    pub fn label(&self) -> String {
        if self.title.is_empty() { self.owner.clone() } else { format!("{}: {}", self.owner, self.title) }
    }
}

/// A place on the screen in points, from the top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    /// The accessibility API and Core Graphics may round the same window differently.
    pub fn near(self, other: Frame) -> bool {
        [self.x - other.x, self.y - other.y, self.width - other.width, self.height - other.height].iter().all(|off| off.abs() <= 2.)
    }
}

/// The picture of a window that stood at `window`, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub window: Frame,
    pub width: u32,
    pub height: u32,
}

impl Picture {
    /// Where `frame` is in the picture, as x, y, width and height; None when no part of it is.
    pub fn place(self, frame: Frame) -> Option<(u32, u32, u32, u32)> {
        if self.window.width <= 0. || self.window.height <= 0. {
            return None;
        }
        let across = f64::from(self.width) / self.window.width;
        let down = f64::from(self.height) / self.window.height;
        // A place that is not a number becomes 0 here, and so an empty one.
        let pixel = |at: f64, scale: f64, most: u32| (at * scale).round().clamp(0., f64::from(most)) as u32;
        let (left, right) = (pixel(frame.x - self.window.x, across, self.width), pixel(frame.x + frame.width - self.window.x, across, self.width));
        let (top, bottom) = (pixel(frame.y - self.window.y, down, self.height), pixel(frame.y + frame.height - self.window.y, down, self.height));
        (right > left && bottom > top).then(|| (left, top, right - left, bottom - top))
    }
}

/// Writes `<stem>.png` and `<stem>.md` in `dir`: the window's picture and its elements. Returns the files to attach; the
/// note goes alone when the picture fails, as it does without the Screen Recording permission.
pub fn take(window: &Window, dir: &Path, stem: &str) -> Result<Vec<PathBuf>, String> {
    take_with_accessibility(window, dir, stem, true)
}

/// When accessibility is off, do not query another process or ask for permission.
pub fn take_with_accessibility(window: &Window, dir: &Path, stem: &str, include: bool) -> Result<Vec<PathBuf>, String> {
    let shoot = |shot: &Path| Ok(Command::new("screencapture").args(["-x", "-o", &format!("-l{}", window.id)]).arg(shot).status().is_ok_and(|status| status.success()));
    take_from(window, dir, stem, include, shoot, windows)
}

/// `take_with_accessibility` with the picture from `shoot`, which says whether it wrote one, and the windows on screen
/// from `listed`: the app's tests bring both, and read a real window's elements all the same.
pub fn take_from(window: &Window, dir: &Path, stem: &str, include: bool, shoot: impl FnOnce(&Path) -> Result<bool, String>, listed: impl Fn() -> Vec<Window>) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    let (shot, note) = (dir.join(format!("{stem}.png")), dir.join(format!("{stem}.md")));
    let at = frame(window.id);
    let captured = shoot(&shot)?;
    // The size stands at the start of the file.
    let header = if captured { head(&shot) } else { Vec::new() };
    let captured = header.starts_with(b"\x89PNG\r\n\x1a\n");
    let picture = at.zip(png_size(&header)).map(|(window, (width, height))| Picture { window, width, height });
    let body = if !include {
        label_only(window)
    } else if window.pid <= 0 {
        // No process to ask.
        note_text(window, Some(String::new()))
    } else {
        // Check the window again after the walk. Do not mix elements and a picture across a tab switch or a move.
        match bounded_note(window, at, picture).filter(|_| !cfg!(target_os = "macos") || (listed().contains(window) && frame(window.id) == at)) {
            Some(body) => body,
            None if captured => return Ok(vec![shot]),
            None => return Err("The window did not respond and Screen Recording did not return a picture.".into()),
        }
    };
    std::fs::write(&note, body).map_err(|error| format!("Cannot write {}: {error}", note.display()))?;
    Ok(if captured { vec![shot, note] } else { vec![note] })
}

fn head(path: &Path) -> Vec<u8> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    let _ = std::fs::File::open(path).and_then(|file| file.take(24).read_to_end(&mut bytes));
    bytes
}

/// The width and height in the first 24 bytes of a PNG.
fn png_size(head: &[u8]) -> Option<(u32, u32)> {
    let number = |at: usize| head.get(at..at + 4).and_then(|bytes| bytes.try_into().ok()).map(u32::from_be_bytes).filter(|size| *size > 0);
    number(16).zip(number(20))
}

/// Avoid accumulating workers when an application stops answering accessibility requests.
fn bounded_note(window: &Window, at: Option<Frame>, picture: Option<Picture>) -> Option<String> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let source = window.clone();
    bounded_read(&BUSY, ANSWERING, move || content(&source, at, picture).map(|content| note_text(&source, content))).flatten()
}

/// What the note says of the window's elements: nothing in it without the Accessibility permission, and no note at all
/// from an app that does not answer.
#[cfg(target_os = "macos")]
fn content(window: &Window, at: Option<Frame>, picture: Option<Picture>) -> Option<Option<String>> {
    let Some(at) = at else { return Some(Some(String::new())) };
    match accessibility::read(window, at, Instant::now() + READING) {
        Ok(reading) => Some(Some(elements::content(reading, picture))),
        Err(accessibility::Refusal::Permission) => Some(None),
        Err(accessibility::Refusal::Silence) => None,
    }
}

#[cfg(not(target_os = "macos"))]
fn content(_: &Window, _: Option<Frame>, _: Option<Picture>) -> Option<Option<String>> {
    Some(None)
}

/// Where the window `id` stands.
#[cfg(target_os = "macos")]
fn frame(id: u32) -> Option<Frame> {
    flash::bounds(id).map(|rect| Frame { x: rect.origin.x, y: rect.origin.y, width: rect.size.width, height: rect.size.height })
}

#[cfg(not(target_os = "macos"))]
fn frame(_: u32) -> Option<Frame> {
    None
}

fn bounded_read<T: Send + 'static>(reading: &'static AtomicBool, timeout: Duration, read: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    // The worker, not the waiting caller, owns the slot until the request really ends.
    struct Slot(&'static AtomicBool);
    impl Drop for Slot {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    if reading.swap(true, Ordering::AcqRel) {
        return None;
    }
    let slot = Slot(reading);
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("snapshot-accessibility".into())
        .spawn(move || {
            let result = read();
            drop(slot);
            let _ = send.send(result);
        })
        .ok()?;
    recv.recv_timeout(timeout).ok()
}

pub fn label_only(window: &Window) -> String {
    format!("Snap shot of the window {}.\n", window.label())
}

fn note_text(window: &Window, content: Option<String>) -> String {
    let body = match content {
        Some(content) if !content.is_empty() => content,
        Some(_) => "The window has no text the accessibility API can read.".into(),
        None => "No text: allow Agent in System Settings, Privacy & Security, Accessibility.".into(),
    };
    format!("Snap shot of the window {}.\n\n{body}\n", window.label())
}

/// The windows on screen at the normal level, front to back, without ADE's own. Their titles stay empty without the
/// Screen Recording permission.
#[cfg(target_os = "macos")]
pub fn windows() -> Vec<Window> {
    use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType};
    use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption, kCGNullWindowID, kCGWindowLayer, kCGWindowName, kCGWindowNumber, kCGWindowOwnerName, kCGWindowOwnerPID};

    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, kCGNullWindowID) else { return Vec::new() };
    // SAFETY: the list holds one dictionary of string keys per window.
    let list = unsafe { list.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    // SAFETY: the keys are constant strings CoreGraphics exports.
    let keys = unsafe { (kCGWindowNumber, kCGWindowOwnerPID, kCGWindowLayer, kCGWindowOwnerName, kCGWindowName) };
    let own = std::process::id() as i64;
    let mut found = Vec::new();
    for info in list.iter() {
        let number = |key: &CFString| info.get(key).and_then(|value| value.downcast::<CFNumber>().ok()).and_then(|number| number.as_i64());
        let text = |key: &CFString| info.get(key).and_then(|value| value.downcast::<CFString>().ok()).map(|text| text.to_string()).unwrap_or_default();
        let (Some(id), Some(pid), Some(0)) = (number(keys.0), number(keys.1), number(keys.2)) else { continue };
        if pid == own {
            continue;
        }
        found.push(Window { id: id as u32, pid: pid as i32, owner: text(keys.3), title: text(keys.4) });
    }
    found
}

#[cfg(not(target_os = "macos"))]
pub fn windows() -> Vec<Window> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_accessibility_does_not_queue_another_read_or_use_a_late_note() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        let (release, wait) = std::sync::mpsc::channel();
        let first = bounded_read(&BUSY, Duration::from_millis(10), move || {
            let _ = wait.recv();
            "late note".to_string()
        });
        assert!(first.is_none());
        assert!(BUSY.load(Ordering::Acquire));
        assert_eq!(bounded_read(&BUSY, Duration::from_secs(2), || "overlap".to_string()), None);
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while BUSY.load(Ordering::Acquire) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(bounded_read(&BUSY, Duration::from_secs(2), || "fresh".to_string()).as_deref(), Some("fresh"));
    }

    #[test]
    fn a_note_names_the_window_and_says_why_it_has_no_text() {
        let window = Window { id: 7, pid: 1, owner: "TextEdit".into(), title: "notes.txt".into() };
        assert_eq!(note_text(&window, Some("Hello\nWorld".into())), "Snap shot of the window TextEdit: notes.txt.\n\nHello\nWorld\n");
        assert!(note_text(&window, Some(String::new())).contains("no text the accessibility API can read"));
        assert!(note_text(&window, None).contains("Accessibility"));
        assert_eq!(Window { title: String::new(), ..window }.label(), "TextEdit");
    }

    #[test]
    fn places_are_pixels_of_the_picture_and_stay_inside_it() {
        let window = Frame { x: -100., y: 20., width: 400., height: 200. };
        let picture = Picture { window, width: 800, height: 400 };
        assert_eq!(picture.place(window), Some((0, 0, 800, 400)));
        assert_eq!(picture.place(Frame { x: -90., y: 30.2, width: 20., height: 10. }), Some((20, 20, 40, 20)));
        assert_eq!(picture.place(Frame { x: 290., y: 10., width: 50., height: 20. }), Some((780, 0, 20, 20)), "a part of it shows");
        assert_eq!(picture.place(Frame { x: 300., y: 30., width: 50., height: 20. }), None);
        assert_eq!(picture.place(Frame { width: 0., ..window }), None);
        assert_eq!(picture.place(Frame { x: f64::NAN, ..window }), None);
        assert_eq!(Picture { window: Frame { width: 0., ..window }, ..picture }.place(window), None);
    }

    #[test]
    fn a_snap_shot_is_a_picture_a_note_or_a_reason() {
        let dir = tempfile::tempdir().unwrap();
        let window = Window { id: u32::MAX, pid: 0, owner: "App".into(), title: "one".into() };
        let take = |include, picture: &'static [u8]| take_from(&window, dir.path(), "snap", include, |shot| Ok(std::fs::write(shot, picture).is_ok()), Vec::new);
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x03\x20\0\0\x02\x58";
        assert_eq!(png_size(png), Some((800, 600)));
        assert_eq!(png_size(b"\x89PNG"), None);
        assert_eq!(take(true, png).unwrap(), [dir.path().join("snap.png"), dir.path().join("snap.md")]);
        assert!(std::fs::read_to_string(dir.path().join("snap.md")).unwrap().contains("no text"));
        assert_eq!(take(false, b"not a picture").unwrap(), [dir.path().join("snap.md")]);
        assert_eq!(std::fs::read_to_string(dir.path().join("snap.md")).unwrap(), "Snap shot of the window App: one.\n");
        assert_eq!(take_from(&window, dir.path(), "snap", true, |_| Err("no tool".into()), Vec::new), Err("no tool".into()));
    }

    /// Run explicitly in a GUI session with Accessibility and Screen Recording access.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a macOS GUI session with Accessibility and Screen Recording access"]
    fn a_snap_shot_of_a_textedit_window_holds_its_picture_and_text() {
        use objc2_application_services::{AXError, AXIsProcessTrusted, AXUIElement};
        use objc2_core_foundation::CFString;
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGPreflightScreenCaptureAccess() -> bool;
        }
        // SAFETY: Both functions only report existing authorizations, without requesting them.
        let (screen, accessibility) = unsafe { (CGPreflightScreenCaptureAccess(), AXIsProcessTrusted()) };
        assert!(screen && accessibility, "Missing GUI permissions (Screen Recording: {screen}, Accessibility: {accessibility}). No application was opened.");

        let stem = format!("ade-snapshot-textedit-{}-{}", std::process::id(), crate::store::now_ms());
        let dir = std::env::temp_dir().join(&stem);
        std::fs::create_dir(&dir).unwrap();
        let name = format!("{stem}.txt");
        let fixture = dir.join(&name);
        std::fs::write(&fixture, "The quick snap shot fixture").unwrap();
        let existing = windows();
        let opened = std::process::Command::new("/usr/bin/open").args(["-n", "-F", "-a", "TextEdit"]).arg(&fixture).status().unwrap();
        assert!(opened.success());
        let started = Instant::now();
        let (window, close) = loop {
            let found = windows().into_iter().find(|window| window.owner == "TextEdit" && (window.title == stem || window.title == name) && !existing.iter().any(|old| old.pid == window.pid));
            if let Some(window) = found {
                // SAFETY: A process which has since quit returns a failed AX query.
                let app = unsafe { AXUIElement::new_application(window.pid) };
                // The new process has this window alone.
                if let Some(button) = accessibility::attribute(&app, "AXFocusedWindow")
                    .ok()
                    .and_then(|value| value.downcast::<AXUIElement>().ok())
                    .and_then(|focused| accessibility::attribute(&focused, "AXCloseButton").ok())
                    .and_then(|value| value.downcast::<AXUIElement>().ok())
                {
                    break (window, button);
                }
            }
            assert!(started.elapsed() < Duration::from_secs(10), "Could not identify the isolated TextEdit fixture window");
            std::thread::sleep(Duration::from_millis(100));
        };
        let captured = take(&window, &dir, "snap");
        // SAFETY: This is the close button of the new test document. Do not send a quit command to the application.
        assert_eq!(unsafe { close.perform_action(&CFString::from_str("AXPress")) }, AXError::Success);
        let files = captured.unwrap();
        assert_eq!(files.len(), 2, "a picture and a note: {files:?}");
        let note = std::fs::read_to_string(&files[1]).unwrap();
        assert!(note.contains("- text_area value=\"The quick snap shot fixture\"") && note.contains("- close_button"), "{note}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
