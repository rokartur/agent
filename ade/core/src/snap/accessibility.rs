//! Reads the elements of another app's window through the accessibility API.

use std::ptr::NonNull;
use std::time::Instant;

use objc2_application_services::{AXCopyMultipleAttributeOptions, AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGSize};

use super::elements::{Element, Reading, TEXT_LIMIT, matching_window, role_name, walk};
use super::{Frame, Window};

/// One question for all of them: each question is a round trip to the other app.
const ATTRIBUTES: [&str; 12] = ["AXRole", "AXSubrole", "AXTitle", "AXValue", "AXDescription", "AXPosition", "AXSize", "AXEnabled", "AXFocused", "AXSelected", "AXExpanded", "AXChildren"];

/// The elements of `window`, which stands at `at`; None without the Accessibility permission, which this asks for. No
/// elements when none of the app's windows is surely this one.
pub(super) fn read(window: &Window, at: Frame, deadline: Instant) -> Option<Reading> {
    // SAFETY: plain calls with a dictionary of the documented key and a boolean.
    if !unsafe { AXIsProcessTrusted() } {
        let options = CFDictionary::from_slices(&[unsafe { kAXTrustedCheckOptionPrompt }], &[CFBoolean::new(true)]);
        unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
        return None;
    }
    // SAFETY: any pid makes an element; a gone process answers every attribute with an error.
    let app = unsafe { AXUIElement::new_application(window.pid) };
    let mut windows = elements(attribute(&app, "AXWindows").as_deref());
    let listed: Vec<_> = windows
        .iter()
        .map(|element| (attribute(element, "AXTitle").as_deref().and_then(string), frame(attribute(element, "AXPosition").as_deref(), attribute(element, "AXSize").as_deref())))
        .collect();
    let Some(index) = matching_window(&window.title, &window.owner, at, &listed) else { return Some(Reading::default()) };
    let names = CFArray::from_retained_objects(&ATTRIBUTES.map(CFString::from_str));
    Some(walk(windows.swap_remove(index), deadline, |element| describe(element, &names)))
}

fn describe(element: &AXUIElement, names: &CFArray<CFString>) -> (Element, Vec<CFRetained<AXUIElement>>) {
    let mut values: *const CFArray = std::ptr::null();
    // SAFETY: `values` receives a +1 reference on success, owned by the CFRetained below.
    let error = unsafe { element.copy_multiple_attribute_values(names.as_opaque(), AXCopyMultipleAttributeOptions(0), NonNull::from(&mut values)) };
    let Some(values) = NonNull::new(values.cast_mut()).filter(|_| error == AXError::Success) else {
        return (Element { role: role_name(""), ..Element::default() }, Vec::new());
    };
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
    (Element { depth: 0, role, name: text("AXTitle"), value: shown, description: text("AXDescription"), state, frame }, elements(value("AXChildren").as_deref()))
}

/// What of a string a note can use. One past the limit, so a clipped string still reads as too long.
fn kept(text: &str) -> String {
    text.trim().chars().filter(|letter| *letter != '\0').take(TEXT_LIMIT + 1).collect()
}

pub(super) fn attribute(element: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` receives a +1 reference on success, owned by the CFRetained below.
    let error = unsafe { element.copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut value)) };
    let value = NonNull::new(value.cast_mut()).filter(|_| error == AXError::Success)?;
    Some(unsafe { CFRetained::from_raw(value) })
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
