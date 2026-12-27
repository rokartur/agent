//! How this device shows the bots' panel: as faces or rows, folded groups and filters (`bots-prefs.ts`). The bots,
//! their work and the sessions are the host's, so nothing here can lose them.

use gpui_kit::App;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::model::{PanelFilter, WorkFilter};
use crate::storage;

pub const KEY: &str = "ade.bots.panel.v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// The bots without a project stand side by side.
    #[default]
    Faces,
    /// They stand under each other with what they said.
    Rows,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct BotPrefs {
    pub layout: Layout,
    pub collapsed: Vec<String>,
    pub filter: PanelFilter,
    pub work: WorkFilter,
    /// The zone the calendar shows; empty for this computer's.
    pub zone: String,
    /// Whether there were bots when they were last read, so the list opens in its order before they are read again.
    pub any: bool,
}

/// What is stored; a value that is damaged falls back alone.
pub fn parse(text: Option<&str>) -> BotPrefs {
    fn part<T: serde::de::DeserializeOwned + Default>(stored: &Value, name: &str) -> T {
        serde_json::from_value(stored[name].clone()).unwrap_or_default()
    }
    let stored: Value = text.and_then(|text| serde_json::from_str(text).ok()).unwrap_or_default();
    let collapsed = stored["collapsed"].as_array().map(|names| names.iter().filter_map(Value::as_str).map(str::to_string).collect());
    BotPrefs {
        layout: part(&stored, "layout"),
        collapsed: collapsed.unwrap_or_default(),
        filter: part(&stored, "filter"),
        work: part(&stored, "work"),
        zone: part(&stored, "zone"),
        any: part(&stored, "any"),
    }
}

pub fn get(cx: &App) -> BotPrefs {
    parse(storage::get(KEY, cx).as_deref())
}

pub fn change(change: impl FnOnce(&mut BotPrefs), cx: &mut App) {
    let mut prefs = get(cx);
    change(&mut prefs);
    storage::save(KEY, &prefs, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_preferences_fall_back_and_the_others_stay() {
        assert_eq!(parse(None), BotPrefs::default());
        assert_eq!(parse(Some("{")), BotPrefs::default());
        assert_eq!(parse(Some("7")), BotPrefs::default());
        let stored = r#"{"layout":"tiles","collapsed":["Ops",3],"filter":{"role":"captain"},"work":null,"zone":5,"any":true}"#;
        let expected = BotPrefs { collapsed: vec!["Ops".into()], filter: PanelFilter { role: "captain".into(), ..Default::default() }, any: true, ..Default::default() };
        assert_eq!(parse(Some(stored)), expected);
        let kept = BotPrefs { layout: Layout::Rows, zone: "Asia/Tokyo".into(), ..expected };
        assert_eq!(parse(Some(&serde_json::to_string(&kept).unwrap())), kept);
        assert!(serde_json::to_string(&kept).unwrap().contains(r#""layout":"rows""#));
    }
}
