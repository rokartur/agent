//! What Settings keeps on this device alone, as T3 Code's ClientSettings does. One versioned document in `storage`, read
//! tolerantly: a field of the wrong type takes its default, and what this build does not know survives it. A key goes
//! here when only a window reads it (ADR 0010); what the computer itself reads, or a project can override, stays in
//! settings.json, written through the host.

use gpui_kit::{App, BorrowAppContext as _, Global};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::storage;

pub const KEY: &str = "agent.settings.device.v1";
const VERSION: u64 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimestampFormat {
    #[default]
    #[serde(rename = "locale")]
    Locale,
    #[serde(rename = "12-hour")]
    TwelveHour,
    #[serde(rename = "24-hour")]
    TwentyFourHour,
}

/// How a reply shows while its turn runs. `Turn` and `Paragraph` are T3 Code's; `Live` is every chunk as it arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Streaming {
    Turn,
    Paragraph,
    #[default]
    Live,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Announcements {
    #[default]
    Status,
    Messages,
    Everything,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SendShortcut {
    Enter,
    ModEnter,
    ModEnterMultiline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EffortDisplay {
    #[default]
    Label,
    Bars,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FollowUp {
    #[default]
    Steer,
    Queue,
}

/// Where a click on a file in the chat opens it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileLinks {
    #[default]
    Dialog,
    Panel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConfirmQuit {
    Direct,
    /// Asking is the safe side: only a stored choice turns it off.
    #[default]
    Hold,
    DoubleClick,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffLayout {
    #[default]
    Stacked,
    Split,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffColors {
    #[default]
    RedGreen,
    BlueOrange,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub screen_reader_announcements: Announcements,
    pub screen_reader_window_title: bool,
    /// None follows the active project's `enter_sends` until a device shortcut is chosen.
    pub send_shortcut: Option<SendShortcut>,
    pub effort_display: EffortDisplay,
    pub show_skills_in_slash_menu: bool,
    pub composer_rich_text_enabled: bool,
    pub resize_image_attachments: bool,
    pub follow_up_behavior: FollowUp,
    /// Without an explicit device preference Enter follows the CLI session's `mid_turn`.
    pub follow_up_override: bool,
    pub file_link_open_target: FileLinks,
    /// "system", a locale code, or None while this device has not chosen and `Settings.language` decides.
    pub language: Option<String>,
    /// Whether the thread details card shows beside a chat, or None while this device has not chosen.
    pub thread_details: Option<bool>,
    pub timestamp_format: TimestampFormat,
    pub proactive_panels_enabled: bool,
    pub broadcast_mode: bool,
    pub thread_popout_windows_enabled: bool,
    pub labs_warning_accepted: bool,
    pub confirm_quit: ConfirmQuit,
    /// Closing a terminal stops its running process and clears its history.
    pub confirm_terminal_close: bool,
    pub diff_layout: DiffLayout,
    pub diff_color_scheme: DiffColors,
    pub diff_ignore_whitespace: bool,
    pub diff_files_collapsed: bool,
    pub usage_limits_show_used: bool,
    pub ade_navigation_keys: bool,
    /// The transcript pins it when a turn starts.
    pub response_streaming_mode: Streaming,
    /// Whether code blocks open wrapped; each block's own toggle overrides it.
    pub word_wrap: bool,
    /// Whether TeX in a message draws as a formula.
    pub math: bool,
    /// Whether a thread opens with its last prompt at the top.
    pub open_at_last_prompt: bool,
    /// Whether the sidebar shows the bots' panel over the sessions. The bots work on either way. While bots were in
    /// Labs this was `bots`, off until turned on; that field stays unread, since its false was mostly nobody's choice.
    pub show_bots: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            screen_reader_announcements: Default::default(),
            screen_reader_window_title: false,
            send_shortcut: None,
            effort_display: Default::default(),
            show_skills_in_slash_menu: true,
            composer_rich_text_enabled: true,
            resize_image_attachments: true,
            follow_up_behavior: Default::default(),
            follow_up_override: false,
            file_link_open_target: Default::default(),
            language: None,
            thread_details: None,
            timestamp_format: Default::default(),
            proactive_panels_enabled: false,
            broadcast_mode: false,
            thread_popout_windows_enabled: false,
            labs_warning_accepted: false,
            confirm_quit: Default::default(),
            confirm_terminal_close: true,
            diff_layout: Default::default(),
            diff_color_scheme: Default::default(),
            diff_ignore_whitespace: false,
            diff_files_collapsed: false,
            usage_limits_show_used: false,
            ade_navigation_keys: false,
            response_streaming_mode: Default::default(),
            word_wrap: true,
            math: false,
            open_at_last_prompt: false,
            show_bots: true,
        }
    }
}

struct Current(Preferences, Map<String, Value>);

impl Global for Current {}

/// The stored document as preferences, and the fields of it this build does not know.
fn parse(text: Option<&str>) -> (Preferences, Map<String, Value>) {
    let Some(Value::Object(stored)) = text.and_then(|text| serde_json::from_str(text).ok()) else { return Default::default() };
    let Ok(Value::Object(mut fields)) = serde_json::to_value(Preferences::default()) else { unreachable!("the preferences are an object") };
    let mut rest = Map::new();
    for (name, value) in stored {
        let Some(default) = fields.get(&name).cloned() else {
            if name != "version" {
                rest.insert(name, value);
            }
            continue;
        };
        // One field at a time: another build's value for it is no reason to lose the others.
        fields.insert(name.clone(), value);
        if serde_json::from_value::<Preferences>(Value::Object(fields.clone())).is_err() {
            fields.insert(name, default);
        }
    }
    let mut preferences: Preferences = serde_json::from_value(Value::Object(fields)).unwrap_or_default();
    // A code of another build is kept as written: the language falls back, and the build that wrote it reads it again.
    preferences.language = preferences.language.map(|code| code.trim().to_string()).filter(|code| !code.is_empty());
    preferences.follow_up_override |= preferences.follow_up_behavior == FollowUp::Queue;
    (preferences, rest)
}

/// Reads the preferences; `storage::install` comes first.
pub fn install(cx: &mut App) {
    let (preferences, rest) = parse(storage::get(KEY, cx).as_deref());
    crate::broadcast::set(preferences.broadcast_mode, cx);
    cx.set_global(Current(preferences, rest));
    // The end to end tests write here from outside, as another window did in the web interface.
    #[cfg(feature = "driver")]
    cx.subscribe(&storage::storage(cx), |_, changed, cx| {
        if changed.0 == KEY {
            let (preferences, rest) = parse(storage::get(KEY, cx).as_deref());
            crate::broadcast::set(preferences.broadcast_mode, cx);
            cx.set_global(Current(preferences, rest));
        }
    })
    .detach();
}

pub fn get(cx: &App) -> &Preferences {
    &cx.global::<Current>().0
}

/// Changes the preferences and draws every window again.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Preferences)) {
    let text = cx.update_global(|current: &mut Current, _| {
        change(&mut current.0);
        let mut stored = current.1.clone();
        stored.insert("version".into(), VERSION.into());
        if let Ok(Value::Object(fields)) = serde_json::to_value(&current.0) {
            stored.extend(fields);
        }
        Value::Object(stored).to_string()
    });
    storage::set(KEY, text, cx);
    crate::broadcast::set(get(cx).broadcast_mode, cx);
    cx.refresh_windows();
}

/// What "Restore device defaults" puts back: each preference by the name its row has, in the order the question lists
/// them, and its field from one document into another. The Labs consent is not a setting and stays.
type Restored = (&'static str, fn(&Preferences, &Preferences) -> bool, fn(&mut Preferences, &Preferences));

macro_rules! restored {
    ($($field:ident: $name:literal,)*) => {
        &[$(($name, |left, right| left.$field == right.$field, |to, from| to.$field = from.$field.clone())),*]
    };
}

const RESTORED: &[Restored] = restored! {
    screen_reader_announcements: "Screen reader announcements",
    screen_reader_window_title: "Turn status in window title",
    language: "Language",
    thread_details: "Thread details",
    timestamp_format: "Time format",
    proactive_panels_enabled: "Open the Subagents panel automatically",
    broadcast_mode: "Broadcast mode",
    thread_popout_windows_enabled: "Thread pop-out windows",
    confirm_quit: "Quit shortcut",
    show_bots: "Bots",
    confirm_terminal_close: "Terminal close confirmation",
    diff_layout: "Diff layout",
    diff_color_scheme: "Diff colors",
    diff_ignore_whitespace: "Hide whitespace changes",
    diff_files_collapsed: "Collapse files by default",
    usage_limits_show_used: "Show usage consumed",
    ade_navigation_keys: "Use ADE navigation shortcuts",
    effort_display: "Effort display",
    math: "Render math",
    word_wrap: "Word wrap",
    show_skills_in_slash_menu: "Show skills in the slash menu",
    composer_rich_text_enabled: "Rich text composer",
    resize_image_attachments: "Resize image attachments",
    send_shortcut: "Send shortcut",
    // A behavior the user chose is a change even when it is the default's.
    follow_up_override: "Follow-up behavior",
    file_link_open_target: "Open file links in",
    open_at_last_prompt: "Open threads at your last message",
    response_streaming_mode: "Response streaming",
};

/// The names of the preferences that differ from their defaults.
pub fn changed(preferences: &Preferences) -> Vec<&'static str> {
    let defaults = Preferences::default();
    RESTORED.iter().filter(|(_, same, _)| !same(preferences, &defaults)).map(|(name, ..)| *name).collect()
}

/// Puts every preference the settings edit back to its default.
pub fn restore(preferences: &mut Preferences) {
    let defaults = Preferences::default();
    RESTORED.iter().for_each(|(_, _, copy)| copy(preferences, &defaults));
    preferences.follow_up_behavior = defaults.follow_up_behavior;
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[test]
    fn restoring_puts_everything_back_but_the_consent() {
        let mut preferences = Preferences { word_wrap: false, language: Some("pl".into()), follow_up_override: true, labs_warning_accepted: true, ..Default::default() };
        assert_eq!(changed(&preferences), ["Language", "Word wrap", "Follow-up behavior"]);
        restore(&mut preferences);
        assert_eq!(preferences, Preferences { labs_warning_accepted: true, ..Default::default() });
    }

    #[test]
    fn a_field_of_the_wrong_type_takes_its_default_and_an_unknown_one_stays() {
        let (preferences, rest) = parse(Some(r#"{"version":1,"wordWrap":false,"confirmQuit":"never","language":" pl ","followUpBehavior":"queue","bots":false,"later":[1]}"#));
        assert_eq!((preferences.word_wrap, preferences.confirm_quit, preferences.language.as_deref()), (false, ConfirmQuit::Hold, Some("pl")));
        assert!(preferences.follow_up_override && preferences.show_bots);
        assert_eq!(Value::Object(rest), serde_json::json!({ "bots": false, "later": [1] }));
        assert_eq!(parse(Some("[]")).0, Preferences::default());
        assert_eq!(parse(None).0, Preferences::default());
    }

    #[gpui_kit::test]
    fn a_change_is_stored_in_the_form_it_always_had(cx: &mut TestAppContext) {
        cx.update(|cx| {
            storage::install(None, cx);
            storage::set(KEY, r#"{"later":1,"sendShortcut":"mod-enter"}"#, cx);
            install(cx);
            assert_eq!(get(cx).send_shortcut, Some(SendShortcut::ModEnter));
            change(cx, |preferences| preferences.timestamp_format = TimestampFormat::TwentyFourHour);
            let stored: Value = storage::load(KEY, cx).unwrap();
            assert_eq!((&stored["later"], &stored["version"], &stored["timestampFormat"], &stored["sendShortcut"]), (&1.into(), &1.into(), &"24-hour".into(), &"mod-enter".into()));
            assert_eq!(stored["language"], Value::Null);
        });
    }
}
