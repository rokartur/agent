//! What a window needs of the settings before their page is opened (`settings-start.ts`): the shared language, and the
//! move of what only a window reads out of `settings.json` into this device's preferences (ADR 0010).

use std::rc::Rc;

use ade_core::store::Language;
use ade_host::settings::{SettingField, SettingsView, set_setting};
use gpui_kit::{App, Global};
use serde_json::Value;

use crate::query::Held;
use crate::{host, i18n, prefs};

fn field<'a>(view: &'a SettingsView, key: &str) -> Option<&'a SettingField> {
    view.pages.iter().flat_map(|page| &page.fields).find(|field| field.path == [key])
}

/// What `settings.json` or an organization says of the language.
fn shared(view: Option<&SettingsView>) -> Language {
    let value = view.and_then(|view| field(view, "language")).map(|field| field.value.clone());
    value.and_then(|value| serde_json::from_value(value).ok()).unwrap_or(Language::English)
}

/// Speaks the language the device chose, else the shared one.
pub(super) fn apply_language(cx: &mut App) {
    let view = super::view(None, cx).data(cx).cloned();
    i18n::install(shared(view.as_deref()), cx);
    i18n::tell_host(cx);
}

/// The preference `key` of `settings.json` moves to, as the device keeps it.
fn moved(key: &str, value: &Value) -> Option<Value> {
    match key {
        "language" => match value.as_str()? {
            "polish" => Some("pl".into()),
            "english" => Some("en".into()),
            _ => None,
        },
        _ => value.as_bool().map(Into::into),
    }
}

/// Keeps the settings read while the app runs: a query nobody holds is forgotten.
struct Followed(#[allow(dead_code)] Held<SettingsView>);

impl Global for Followed {}

/// Follows the settings from the app's start: the shared language speaks at once and after each change, and a window's
/// own settings that earlier versions kept in `settings.json`, where a linked computer or another user of it would have
/// shared them, move to this device once. A choice this device made wins; what a policy sets stays the policy's.
pub fn install(cx: &mut App) {
    let held = super::view(None, cx);
    let mut done = false;
    let mut heard = move |view: Rc<SettingsView>, cx: &mut App| {
        apply_language(cx);
        if std::mem::replace(&mut done, true) {
            return;
        }
        for key in ["language", "thread_details"] {
            let Some(field) = field(&view, key).filter(|field| field.set_here && !field.locked) else { continue };
            let Some(value) = moved(key, &field.value) else { continue };
            prefs::change(cx, |prefs| match key {
                "language" => drop(prefs.language.get_or_insert_with(|| value.as_str().unwrap_or_default().into())),
                _ => drop(prefs.thread_details.get_or_insert(value == true)),
            });
            let path = field.path.clone();
            host::blocking(move |app| set_setting(app.state(), app.state(), None, path, None), cx).detach();
        }
    };
    if let Some(view) = held.data(cx).cloned() {
        heard(view, cx);
    }
    cx.observe(&*held, move |held, cx| {
        if let Some(view) = held.read(cx).data.clone() {
            heard(view, cx);
        }
    })
    .detach();
    cx.set_global(Followed(held));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_language_moves_under_its_code_and_other_values_stay() {
        assert_eq!(moved("language", &"polish".into()), Some("pl".into()));
        assert_eq!(moved("language", &"klingon".into()), None);
        assert_eq!(moved("thread_details", &false.into()), Some(false.into()));
        assert_eq!(moved("thread_details", &"no".into()), None);
    }
}
