//! A window snap shot for the draft: a picture of one window from `screencapture`, and its text read through the
//! accessibility API.

use std::path::{Path, PathBuf};
use std::process::Command;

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
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    let (shot, note) = (dir.join(format!("{stem}.png")), dir.join(format!("{stem}.md")));
    let lines = text(window);
    std::fs::write(&note, note_text(window, &lines)).map_err(|error| format!("Cannot write {}: {error}", note.display()))?;
    let captured = Command::new("screencapture").args(["-x", "-o", &format!("-l{}", window.id)]).arg(&shot).status().is_ok_and(|status| status.success());
    Ok(if captured && shot.exists() { vec![shot, note] } else { vec![note] })
}

fn note_text(window: &Window, lines: &Option<Vec<String>>) -> String {
    let body = match lines {
        Some(lines) if !lines.is_empty() => lines.join("\n"),
        Some(_) => "The window has no text the accessibility API can read.".into(),
        None => "No text: allow ADE in System Settings, Privacy & Security, Accessibility.".into(),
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
    // Without Screen Recording, CoreGraphics may omit every window title. Never attach text from a different window.
    let shown = if window.title.is_empty() {
        match windows.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    } else {
        let mut matches = windows.iter().filter(|element| string(element, "AXTitle").is_some_and(|title| title == window.title));
        let first = matches.next();
        first.filter(|_| matches.next().is_none())
    };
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
    fn a_note_names_the_window_and_says_why_it_has_no_text() {
        let window = Window { id: 7, pid: 1, owner: "TextEdit".into(), title: "notes.txt".into() };
        assert_eq!(note_text(&window, &Some(vec!["Hello".into(), "World".into()])), "Snap shot of the window TextEdit: notes.txt.\n\nHello\nWorld\n");
        assert!(note_text(&window, &None).contains("Accessibility"));
        assert_eq!(Window { title: String::new(), ..window }.label(), "TextEdit");
    }

    /// Needs a GUI session where the test's terminal has the Accessibility and Screen Recording permissions:
    /// `cargo test -- --ignored a_snap_shot_of_a_textedit_window`.
    #[test]
    #[ignore]
    fn a_snap_shot_of_a_textedit_window_holds_its_picture_and_text() {
        let dir = std::env::temp_dir().join(format!("ade-snap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fixture = dir.join("fixture.txt");
        std::fs::write(&fixture, "The quick snap shot fixture").unwrap();
        std::process::Command::new("open").args(["-a", "TextEdit"]).arg(&fixture).status().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(3));
        let window = super::windows().into_iter().find(|window| window.owner == "TextEdit").expect("a TextEdit window");
        let files = super::take(&window, &dir, "snap").unwrap();
        assert_eq!(files.len(), 2, "a picture and a note: {files:?}");
        assert!(std::fs::read_to_string(&files[1]).unwrap().contains("The quick snap shot fixture"));
        let _ = std::process::Command::new("osascript").args(["-e", "tell application \"TextEdit\" to quit saving no"]).status();
    }
}
