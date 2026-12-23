//! Reads the elements of another app's window through the accessibility API.

use std::ptr::NonNull;
use std::time::Instant;

use objc2_application_services::{AXCopyMultipleAttributeOptions, AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGSize};

use super::elements::{Element, Reading, TEXT_LIMIT, matching_window, role_name, walk};
use super::{Frame, Window};

/// Why a window gave no elements at all.
pub(super) enum Refusal {
    Permission,
    Silence,
}

/// One question for all of them: each question is a round trip to the other app.
const ATTRIBUTES: [&str; 12] = ["AXRole", "AXSubrole", "AXTitle", "AXValue", "AXDescription", "AXPosition", "AXSize", "AXEnabled", "AXFocused", "AXSelected", "AXExpanded", "AXChildren"];

/// The elements of `window`, which stands at `at`. No elements when none of the app's windows is surely this one. Asks
/// the user for the Accessibility permission when it is missing.
pub(super) fn read(window: &Window, at: Frame, deadline: Instant) -> Result<Reading, Refusal> {
    // SAFETY: plain calls with a dictionary of the documented key and a boolean.
    if !unsafe { AXIsProcessTrusted() } {
        let options = CFDictionary::from_slices(&[unsafe { kAXTrustedCheckOptionPrompt }], &[CFBoolean::new(true)]);
        unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
        return Err(Refusal::Permission);
    }
    // SAFETY: any pid makes an element; a gone process answers every attribute with an error.
    let app = unsafe { AXUIElement::new_application(window.pid) };
    // A busy app is not one without windows: its question ends without an answer.
    let ask = |element: &AXUIElement, name| {
        limit(element, deadline);
        match attribute(element, name) {
            Err(AXError::CannotComplete) => Err(Refusal::Silence),
            answer => Ok(answer.ok()),
        }
    };
    let mut windows = elements(ask(&app, "AXWindows")?.as_deref());
    let mut listed = Vec::new();
    for element in &windows {
        listed.push((ask(element, "AXTitle")?.as_deref().and_then(string), frame(ask(element, "AXPosition")?.as_deref(), ask(element, "AXSize")?.as_deref())));
    }
    let Some(index) = matching_window(&window.title, &window.owner, at, &listed) else { return Ok(Reading::default()) };
    let names = CFArray::from_retained_objects(&ATTRIBUTES.map(CFString::from_str));
    let reading = walk(windows.swap_remove(index), deadline, |element| describe(element, &names, deadline));
    if reading.elements.is_empty() { Err(Refusal::Silence) } else { Ok(reading) }
}

/// Ends the next questions to `element` at `deadline`: by itself macOS waits for an answer longer than a read may take,
/// and what was read before would be lost.
fn limit(element: &AXUIElement, deadline: Instant) {
    // SAFETY: a plain call. It fails for a gone element alone, whose questions fail as well.
    unsafe { element.set_messaging_timeout(seconds_left(deadline, Instant::now())) };
}

/// Never 0, which stands for the system's own limit.
fn seconds_left(deadline: Instant, now: Instant) -> f32 {
    deadline.saturating_duration_since(now).as_secs_f32().max(0.001)
}

/// None when the element is gone or the app does not answer before `deadline`.
fn describe(element: &AXUIElement, names: &CFArray<CFString>, deadline: Instant) -> Option<(Element, Vec<CFRetained<AXUIElement>>)> {
    limit(element, deadline);
    let mut values: *const CFArray = std::ptr::null();
    // SAFETY: `values` receives a +1 reference on success, owned by the CFRetained below.
    let error = unsafe { element.copy_multiple_attribute_values(names.as_opaque(), AXCopyMultipleAttributeOptions(0), NonNull::from(&mut values)) };
    let values = NonNull::new(values.cast_mut()).filter(|_| error == AXError::Success)?;
    // SAFETY: the array holds one CoreFoundation object per name; an attribute the element lacks holds an error value.
    let values = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(CFRetained::from_raw(values)) };
    let value = |name: &str| values.get(ATTRIBUTES.iter().position(|attribute| *attribute == name)?);
    let text = |name: &str| value(name).as_deref().and_then(string).map(|text| kept(&text)).unwrap_or_default();
    let flag = |name: &str| value(name).as_deref().and_then(|value| value.downcast_ref::<CFBoolean>()).map(CFBoolean::as_bool);

    let general = text("AXRole");
    // For these the subrole is what a person sees: a close button, a switch, a password field.
    let special = matches!(general.as_str(), "AXButton" | "AXCheckBox" | "AXRadioButton" | "AXTextField").then(|| text("AXSubrole")).filter(|subrole| !subrole.is_empty() && subrole != "AXUnknown");
    let role = role_name(&special.unwrap_or(general.clone()));
    let mut state = Vec::new();
    let number = value("AXValue").as_deref().and_then(|value| value.downcast_ref::<CFNumber>()).and_then(CFNumber::as_f64);
    let toggle = matches!(general.as_str(), "AXCheckBox" | "AXRadioButton");
    let mut shown = text("AXValue");
    if let Some(number) = number.or_else(|| flag("AXValue").map(|on| f64::from(u8::from(on)))) {
        if toggle {
            state.push(if number == 0. {
                "unchecked"
            } else if number == 1. {
                "checked"
            } else {
                "mixed"
            });
        } else {
            shown = number.to_string();
        }
    }
    if role == "secure_text_field" {
        shown.clear();
    }
    for (name, on, word) in [("AXEnabled", false, "disabled"), ("AXFocused", true, "focused"), ("AXSelected", true, "selected"), ("AXExpanded", true, "expanded"), ("AXExpanded", false, "collapsed")] {
        if flag(name) == Some(on) {
            state.push(word);
        }
    }
    let frame = frame(value("AXPosition").as_deref(), value("AXSize").as_deref());
    Some((Element { depth: 0, role, name: text("AXTitle"), value: shown, description: text("AXDescription"), state, frame }, elements(value("AXChildren").as_deref())))
}

/// What of a string a note can use. One past the limit, so a clipped string still reads as too long.
fn kept(text: &str) -> String {
    text.trim().chars().filter(|letter| *letter != '\0').take(TEXT_LIMIT + 1).collect()
}

pub(super) fn attribute(element: &AXUIElement, name: &str) -> Result<CFRetained<CFType>, AXError> {
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` receives a +1 reference on success, owned by the CFRetained below.
    let error = unsafe { element.copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut value)) };
    let value = NonNull::new(value.cast_mut()).filter(|_| error == AXError::Success).ok_or(error)?;
    Ok(unsafe { CFRetained::from_raw(value) })
}

fn string(value: &CFType) -> Option<String> {
    value.downcast_ref::<CFString>().map(|text| text.to_string())
}

fn elements(value: Option<&CFType>) -> Vec<CFRetained<AXUIElement>> {
    let Some(array) = value.and_then(|value| value.downcast_ref::<CFArray>()) else { return Vec::new() };
    // SAFETY: AXChildren and AXWindows hold accessibility elements.
    unsafe { array.cast_unchecked::<AXUIElement>() }.to_vec()
}

fn frame(position: Option<&CFType>, size: Option<&CFType>) -> Option<Frame> {
    let (mut origin, mut extent) = (CGPoint::default(), CGSize::default());
    // SAFETY: each pointer is a writable place of the type named beside it; a value of another type is refused.
    let read = unsafe {
        position?.downcast_ref::<AXValue>()?.value(AXValueType::CGPoint, NonNull::from(&mut origin).cast())
            && size?.downcast_ref::<AXValue>()?.value(AXValueType::CGSize, NonNull::from(&mut extent).cast())
    };
    read.then_some(Frame { x: origin.x, y: origin.y, width: extent.width, height: extent.height })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_question_ends_with_the_read_and_never_falls_back_to_the_systems_limit() {
        let now = Instant::now();
        assert_eq!(seconds_left(now + Duration::from_millis(1_500), now), 1.5);
        assert_eq!(seconds_left(now, now), 0.001);
        assert_eq!(seconds_left(now, now + Duration::from_secs(1)), 0.001);
    }
}
