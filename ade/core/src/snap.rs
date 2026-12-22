//! A window snap shot for the draft: a picture of one window from `screencapture`, and its text read through the
//! accessibility API.

#[cfg(target_os = "macos")]
mod flash;
#[cfg(target_os = "macos")]
pub use flash::flash;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Accessibility nodes read from one window at most, so a huge web page or table cannot stall the snap shot.
#[cfg(target_os = "macos")]
const NODE_LIMIT: usize = 4000;
#[cfg(target_os = "macos")]
const TEXT_LIMIT: usize = 20_000;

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

/// Writes `<stem>.png` and `<stem>.md` in `dir`: the window's picture and its text. Returns the files to attach; the
/// note goes alone when the picture fails, as it does without the Screen Recording permission.
pub fn take(window: &Window, dir: &Path, stem: &str) -> Result<Vec<PathBuf>, String> {
    take_with_accessibility(window, dir, stem, true)
}

/// When accessibility is off, do not query another process or ask for permission.
pub fn take_with_accessibility(window: &Window, dir: &Path, stem: &str, include: bool) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    let (shot, note) = (dir.join(format!("{stem}.png")), dir.join(format!("{stem}.md")));
    let captured = Command::new("screencapture").args(["-x", "-o", &format!("-l{}", window.id)]).arg(&shot).status().is_ok_and(|status| status.success()) && shot.exists();
    let body = if include {
        let Some(body) = bounded_text(window) else {
            if captured {
                return Ok(vec![shot]);
            }
            return Err("The window did not respond and Screen Recording did not return a picture.".into());
        };
        body
    } else {
        label_only(window)
    };
    std::fs::write(&note, body).map_err(|error| format!("Cannot write {}: {error}", note.display()))?;
    Ok(if captured { vec![shot, note] } else { vec![note] })
}

/// Avoid accumulating workers when an application stops answering accessibility requests.
fn bounded_text(window: &Window) -> Option<String> {
    static READING: AtomicBool = AtomicBool::new(false);
    let source = window.clone();
    let note = bounded_read(&READING, Duration::from_millis(650), move || note_text(&source, &text(&source)))?;
    // Recheck identity after the AX traversal. Do not mix text and a picture across a tab switch.
    if cfg!(target_os = "macos") && !windows().contains(window) {
        return None;
    }
    Some(note)
}

fn bounded_read(reading: &'static AtomicBool, timeout: Duration, read: impl FnOnce() -> String + Send + 'static) -> Option<String> {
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

fn note_text(window: &Window, lines: &Option<Vec<String>>) -> String {
    let body = match lines {
        Some(lines) if !lines.is_empty() => lines.join("\n"),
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

/// The text of `window` in reading order; None without the Accessibility permission, which this asks for.
/// AX and Core Graphics may list the same application's windows in different
/// orders. A redacted or ambiguous title never identifies a document.
#[cfg(any(test, target_os = "macos"))]
fn matching_window(target: &str, titles: impl IntoIterator<Item = Option<String>>) -> Option<usize> {
    if target.trim().is_empty() {
        return None;
    }
    let mut matched = titles.into_iter().enumerate().filter(|(_, title)| title.as_deref() == Some(target));
    let (index, _) = matched.next()?;
    matched.next().is_none().then_some(index)
}

#[cfg(target_os = "macos")]
fn text(window: &Window) -> Option<Vec<String>> {
    use objc2_application_services::{AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement, kAXTrustedCheckOptionPrompt};
    use objc2_core_foundation::{CFBoolean, CFDictionary};

    // SAFETY: plain calls with a dictionary of the documented key and a boolean.
    if !unsafe { AXIsProcessTrusted() } {
        let options = CFDictionary::from_slices(&[unsafe { kAXTrustedCheckOptionPrompt }], &[CFBoolean::new(true)]);
        unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
        return None;
    }
    // SAFETY: any pid makes an element; a gone process answers every attribute with an error.
    let app = unsafe { AXUIElement::new_application(window.pid) };
    let windows = children(&app, "AXWindows");
    let shown = matching_window(&window.title, windows.iter().map(|element| string(element, "AXTitle"))).and_then(|index| windows.get(index));
    let mut lines = Vec::new();
    let (mut nodes, mut size) = (0, 0);
    let mut stack: Vec<_> = shown.into_iter().cloned().collect();
    while let Some(element) = stack.pop() {
        nodes += 1;
        if nodes > NODE_LIMIT || size > TEXT_LIMIT {
            break;
        }
        for attribute in ["AXTitle", "AXValue", "AXDescription"] {
            let Some(text) = string(&element, attribute).map(|text| text.trim().to_string()).filter(|text| !text.is_empty()) else { continue };
            if lines.last() != Some(&text) {
                size += text.len();
                lines.push(text);
            }
        }
        stack.extend(children(&element, "AXChildren").into_iter().rev());
    }
    Some(lines)
}

#[cfg(not(target_os = "macos"))]
fn text(_: &Window) -> Option<Vec<String>> {
    None
}

#[cfg(target_os = "macos")]
fn attribute(element: &objc2_application_services::AXUIElement, name: &str) -> Option<objc2_core_foundation::CFRetained<objc2_core_foundation::CFType>> {
    use objc2_application_services::AXError;
    use objc2_core_foundation::{CFRetained, CFString, CFType};

    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` receives a +1 reference on success, owned by the CFRetained below.
    let error = unsafe { element.copy_attribute_value(&CFString::from_str(name), std::ptr::NonNull::from(&mut value)) };
    let value = std::ptr::NonNull::new(value.cast_mut()).filter(|_| error == AXError::Success)?;
    Some(unsafe { CFRetained::from_raw(value) })
}

#[cfg(target_os = "macos")]
fn string(element: &objc2_application_services::AXUIElement, name: &str) -> Option<String> {
    attribute(element, name)?.downcast::<objc2_core_foundation::CFString>().ok().map(|text| text.to_string())
}

#[cfg(target_os = "macos")]
fn children(element: &objc2_application_services::AXUIElement, name: &str) -> Vec<objc2_core_foundation::CFRetained<objc2_application_services::AXUIElement>> {
    let Some(array) = attribute(element, name).and_then(|value| value.downcast::<objc2_core_foundation::CFArray>().ok()) else { return Vec::new() };
    // SAFETY: AXChildren and AXWindows hold accessibility elements.
    unsafe { array.cast_unchecked::<objc2_application_services::AXUIElement>() }.to_vec()
}

#[cfg(test)]
mod tests {
    use super::{Window, note_text};

    #[test]
    fn slow_accessibility_does_not_queue_another_read_or_use_a_late_note() {
        use super::{AtomicBool, Duration, Ordering, bounded_read};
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
        assert_eq!(note_text(&window, &Some(vec!["Hello".into(), "World".into()])), "Snap shot of the window TextEdit: notes.txt.\n\nHello\nWorld\n");
        assert!(note_text(&window, &None).contains("Accessibility"));
        assert_eq!(Window { title: String::new(), ..window }.label(), "TextEdit");
    }

    #[test]
    fn a_snap_shot_uses_only_the_chosen_documents_unambiguous_text() {
        let find = |name| super::matching_window(name, [Some("private".to_owned()), None, Some("fixture".to_owned())]);
        assert_eq!(find("fixture"), Some(2));
        assert_eq!(find("renamed"), None);
        assert_eq!(find(""), None);
        assert_eq!(super::matching_window("note", [Some("note".to_owned()), Some("note".to_owned())]), None);
    }

    /// Run explicitly in a GUI session with Accessibility and Screen Recording access.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a macOS GUI session with Accessibility and Screen Recording access"]
    fn a_snap_shot_of_a_textedit_window_holds_its_picture_and_text() {
        use objc2_application_services::{AXError, AXIsProcessTrusted, AXUIElement};
        use objc2_core_foundation::CFString;
        use std::time::{Duration, Instant};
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
        let existing = super::windows();
        let opened = std::process::Command::new("/usr/bin/open").args(["-n", "-F", "-a", "TextEdit"]).arg(&fixture).status().unwrap();
        assert!(opened.success());
        let started = Instant::now();
        let (window, close) = loop {
            let found = super::windows().into_iter().find(|window| window.owner == "TextEdit" && (window.title == stem || window.title == name) && !existing.iter().any(|old| old.pid == window.pid));
            if let Some(window) = found {
                // SAFETY: A process which has since quit returns a failed AX query.
                let app = unsafe { AXUIElement::new_application(window.pid) };
                let windows = super::children(&app, "AXWindows");
                let target = super::matching_window(&window.title, windows.iter().map(|element| super::string(element, "AXTitle")));
                if let Some(button) = target.and_then(|index| super::attribute(&windows[index], "AXCloseButton")).and_then(|value| value.downcast::<AXUIElement>().ok()) {
                    break (window, button);
                }
            }
            assert!(started.elapsed() < Duration::from_secs(10), "Could not identify the isolated TextEdit fixture window");
            std::thread::sleep(Duration::from_millis(100));
        };
        let captured = super::take(&window, &dir, "snap");
        // SAFETY: This is the close button of the new test document. Do not send a quit command to the application.
        assert_eq!(unsafe { close.perform_action(&CFString::from_str("AXPress")) }, AXError::Success);
        let files = captured.unwrap();
        assert_eq!(files.len(), 2, "a picture and a note: {files:?}");
        assert!(std::fs::read_to_string(&files[1]).unwrap().contains("The quick snap shot fixture"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
