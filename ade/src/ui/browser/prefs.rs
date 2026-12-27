//! What the browser keeps on this device alone: what the address bar searches with, how a new tab starts and the
//! profiles tabs keep their logins in (`browser-prefs.ts`, after T3 Code; license in
//! web/public/licenses/t3-code-MIT.txt). One versioned document, read field by field so that one of another build
//! survives this one.

use gpui_kit::App;
use serde_json::{Map, Value, json};

use super::{address::Engine, keys::ZOOM_LEVELS, viewport::Viewport};
use crate::storage;

pub const KEY: &str = "agent.browser.device.v1";
const VERSION: u32 = 1;
pub const CUSTOM_SEARCH_MAX: usize = 2048;

/// Where a tab keeps its cookies, storage and cache, apart from every other profile's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// What the host names the profile's directory by: made here, never typed.
    pub id: String,
    pub name: String,
}

pub const DEFAULT_PROFILE: &str = "default";
/// Keeps nothing: each of its tabs forgets what it stored when it closes.
pub const INCOGNITO: &str = "incognito";
pub const PROFILE_NAME_MAX: usize = 48;
pub const PROFILES_MAX: usize = 24;

fn built_in() -> [Profile; 2] {
    [(DEFAULT_PROFILE, "Default"), (INCOGNITO, "Incognito")].map(|(id, name)| Profile { id: id.into(), name: name.into() })
}

/// An id as `new_profile_id` makes them, which is all the host takes for a directory's name.
fn is_profile_id(id: &str) -> bool {
    id.len() <= 64 && !id.starts_with('-') && !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase() || byte == b'-')
}

pub fn new_profile_id() -> String {
    format!("profile-{}", super::uuid())
}

/// The colour scheme a tab's pages see.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn id(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn of(id: &str) -> Option<Appearance> {
        Self::ALL.into_iter().find(|appearance| appearance.id() == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    /// 30 or 60.
    pub recording_frame_rate: u32,
    pub recording_cursor: bool,
    pub recording_mouse: bool,
    pub recording_keys: bool,
    pub auto_float: bool,
    /// Whether web links of terminals open in a browser tab of the app rather than in the system's browser.
    pub links_inside: bool,
    /// What the address bar searches with when the input is not an address.
    pub engine: Engine,
    /// The custom engine's address, with `%s` for the query. Kept while another engine is chosen.
    pub custom_search: String,
    pub viewport: Viewport,
    pub zoom: f64,
    pub appearance: Appearance,
    /// The user's own, in the order they were made.
    pub profiles: Vec<Profile>,
    /// The profile a new tab opens in: the default one, or one of `profiles`.
    pub default_profile: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            recording_frame_rate: 30,
            recording_cursor: true,
            recording_mouse: false,
            recording_keys: false,
            auto_float: true,
            links_inside: false,
            engine: Engine::DuckDuckGo,
            custom_search: String::new(),
            viewport: Viewport::Fill,
            zoom: 1.,
            appearance: Appearance::System,
            profiles: Vec::new(),
            default_profile: DEFAULT_PROFILE.into(),
        }
    }
}

const FIELDS: [&str; 14] = [
    "version",
    "browserRecordingFrameRate",
    "browserRecordingShowCursor",
    "browserRecordingShowMousePresses",
    "browserRecordingShowKeyPresses",
    "browserAutoShowFloatingPreview",
    "openLinksIn",
    "searchEngine",
    "customSearchUrl",
    "defaultViewport",
    "defaultZoom",
    "defaultAppearance",
    "profiles",
    "defaultProfileId",
];

/// How long the text is to a web page, which is how the limits count.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The start of `text` that is at most `most` long.
fn cut(text: &str, most: usize) -> &str {
    let mut taken = 0;
    let end = text.char_indices().find(|(_, character)| {
        taken += character.len_utf16();
        taken > most
    });
    &text[..end.map_or(text.len(), |(at, _)| at)]
}

/// The stored document, and the fields of it this build does not know. A field of the wrong type takes its default.
fn parse(text: Option<&str>) -> (Preferences, Map<String, Value>) {
    let Some(Value::Object(mut stored)) = text.and_then(|text| serde_json::from_str(text).ok()) else { return Default::default() };
    let mut known: Map<String, Value> = Map::new();
    for field in FIELDS {
        if let Some(value) = stored.remove(field) {
            known.insert(field.into(), value);
        }
    }
    let text = |name: &str| known.get(name).and_then(Value::as_str);
    let flag = |name: &str, default: bool| known.get(name).and_then(Value::as_bool).unwrap_or(default);
    let default = Preferences::default();
    let profiles = profiles_of(known.get("profiles"));
    let default_profile = text("defaultProfileId").filter(|id| profiles.iter().any(|profile| profile.id == *id)).unwrap_or(DEFAULT_PROFILE).to_string();
    let preferences = Preferences {
        recording_frame_rate: if known.get("browserRecordingFrameRate").and_then(Value::as_f64) == Some(60.) { 60 } else { 30 },
        recording_cursor: flag("browserRecordingShowCursor", true),
        recording_mouse: flag("browserRecordingShowMousePresses", false),
        recording_keys: flag("browserRecordingShowKeyPresses", false),
        auto_float: flag("browserAutoShowFloatingPreview", true),
        links_inside: text("openLinksIn") == Some("builtin"),
        engine: text("searchEngine").and_then(Engine::of).unwrap_or(default.engine),
        // Longer than Settings lets anyone type: not this app's writing, so not kept.
        custom_search: text("customSearchUrl").filter(|url| length(url) <= CUSTOM_SEARCH_MAX).unwrap_or_default().to_string(),
        viewport: known.get("defaultViewport").and_then(Viewport::parse).unwrap_or_default(),
        zoom: known.get("defaultZoom").and_then(Value::as_f64).filter(|zoom| ZOOM_LEVELS.contains(zoom)).unwrap_or(1.),
        appearance: text("defaultAppearance").and_then(Appearance::of).unwrap_or_default(),
        profiles,
        // A default that is gone, or that keeps nothing, is the default profile.
        default_profile,
    };
    (preferences, stored)
}

/// The stored profiles that are ones: an id of this app's making, met once, with a name Settings allows.
fn profiles_of(stored: Option<&Value>) -> Vec<Profile> {
    let mut profiles: Vec<Profile> = Vec::new();
    for entry in stored.and_then(Value::as_array).into_iter().flatten() {
        let (Some(id), Some(name)) = (entry.get("id").and_then(Value::as_str), entry.get("name").and_then(Value::as_str)) else { continue };
        let good = is_profile_id(id) && !built_in().iter().any(|profile| profile.id == id) && !name.trim().is_empty() && length(name) <= PROFILE_NAME_MAX;
        if good && !profiles.iter().any(|profile| profile.id == id) {
            profiles.push(Profile { id: id.into(), name: name.into() });
        }
        if profiles.len() == PROFILES_MAX {
            break;
        }
    }
    profiles
}

impl Preferences {
    fn write(&self, mut rest: Map<String, Value>) -> String {
        // Whole numbers without a fraction, as the web wrote them.
        let zoom = if self.zoom.fract() == 0. { json!(self.zoom as i64) } else { json!(self.zoom) };
        let profiles: Vec<Value> = self.profiles.iter().map(|profile| json!({ "id": profile.id, "name": profile.name })).collect();
        let fields = json!({
            "version": VERSION,
            "browserRecordingFrameRate": self.recording_frame_rate,
            "browserRecordingShowCursor": self.recording_cursor,
            "browserRecordingShowMousePresses": self.recording_mouse,
            "browserRecordingShowKeyPresses": self.recording_keys,
            "browserAutoShowFloatingPreview": self.auto_float,
            "openLinksIn": if self.links_inside { "builtin" } else { "system" },
            "searchEngine": self.engine.id(),
            "customSearchUrl": self.custom_search,
            "defaultViewport": self.viewport.to_value(),
            "defaultZoom": zoom,
            "defaultAppearance": self.appearance.id(),
            "profiles": profiles,
            "defaultProfileId": self.default_profile,
        });
        if let Value::Object(fields) = fields {
            rest.extend(fields);
        }
        Value::Object(rest).to_string()
    }

    /// The search address the address bar uses now, with `%s` where the query goes.
    pub fn search_template(&self) -> String {
        super::address::search_template(self.engine, &self.custom_search).to_string()
    }

    /// Every profile a tab can open in: the built-in two, then the user's.
    pub fn all_profiles(&self) -> Vec<Profile> {
        built_in().into_iter().chain(self.profiles.iter().cloned()).collect()
    }

    /// The profiles Settings lists and a default can be chosen from: every one that keeps something.
    pub fn kept_profiles(&self) -> Vec<Profile> {
        self.all_profiles().into_iter().filter(|profile| profile.id != INCOGNITO).collect()
    }

    pub fn profile(&self, id: &str) -> Option<Profile> {
        self.all_profiles().into_iter().find(|profile| profile.id == id)
    }

    /// Adds a profile named after `base`, numbered when the name is taken; None at the limit.
    pub fn add_profile(&mut self, base: &str, id: String) -> Option<Profile> {
        if self.profiles.len() >= PROFILES_MAX || !is_profile_id(&id) || self.profile(&id).is_some() {
            return None;
        }
        let taken = self.all_profiles();
        let base = Some(cut(base.trim(), PROFILE_NAME_MAX - 3)).filter(|base| !base.is_empty()).unwrap_or("New profile");
        let names = std::iter::once(base.to_string()).chain((2..).map(|number| format!("{base} {number}")));
        let name = names.into_iter().find(|name| !taken.iter().any(|profile| profile.name == *name))?;
        let added = Profile { id, name };
        self.profiles.push(added.clone());
        Some(added)
    }

    /// Names profile `id`; nothing for a name that is empty, and for a built-in profile.
    pub fn rename_profile(&mut self, id: &str, name: &str) {
        let name = cut(name.trim(), PROFILE_NAME_MAX);
        if let Some(profile) = self.profiles.iter_mut().find(|profile| profile.id == id).filter(|_| !name.is_empty()) {
            profile.name = name.into();
        }
    }

    /// Takes profile `id` away. New tabs open in the default profile when it was their default.
    pub fn remove_profile(&mut self, id: &str) {
        self.profiles.retain(|profile| profile.id != id);
        if self.default_profile == id {
            self.default_profile = DEFAULT_PROFILE.into();
        }
    }

    /// Every choice back to its default. The profiles stay: they stand for logins on disk, not for a choice.
    pub fn reset(&mut self) {
        *self = Preferences { profiles: std::mem::take(&mut self.profiles), ..Default::default() };
    }

    /// The names of the preferences that differ from their defaults, for "Restore device defaults".
    pub fn changed(&self) -> Vec<&'static str> {
        let default = Preferences::default();
        let recording = |preferences: &Preferences| (preferences.recording_frame_rate, preferences.recording_cursor, preferences.recording_mouse, preferences.recording_keys);
        [
            (self.engine != default.engine || self.custom_search != default.custom_search, "Search engine"),
            (self.auto_float != default.auto_float, "Floating browser preview"),
            (recording(self) != recording(&default), "Tab recording"),
            (self.links_inside != default.links_inside, "Open links in"),
            (self.default_profile != default.default_profile, "Default browser profile"),
            (self.viewport != default.viewport, "Default browser viewport"),
            (self.zoom != default.zoom, "Default browser zoom"),
            (self.appearance != default.appearance, "Default browser appearance"),
        ]
        .into_iter()
        .filter_map(|(differs, name)| differs.then_some(name))
        .collect()
    }
}

pub fn get(cx: &App) -> Preferences {
    parse(storage::get(KEY, cx).as_deref()).0
}

/// Changes the preferences; whoever observes `KEY` in the storage hears it.
pub fn change<R>(cx: &mut App, change: impl FnOnce(&mut Preferences) -> R) -> R {
    let (before, rest) = parse(storage::get(KEY, cx).as_deref());
    let mut preferences = before.clone();
    let result = change(&mut preferences);
    if preferences != before {
        storage::set(KEY, preferences.write(rest), cx);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::browser::viewport::{Extent, Preset};

    fn read(stored: Value) -> Preferences {
        parse(Some(&stored.to_string())).0
    }

    fn defaults() -> Value {
        json!({
            "version": 1,
            "browserRecordingFrameRate": 30,
            "browserRecordingShowCursor": true,
            "browserRecordingShowMousePresses": false,
            "browserRecordingShowKeyPresses": false,
            "browserAutoShowFloatingPreview": true,
            "openLinksIn": "system",
            "searchEngine": "duckduckgo",
            "customSearchUrl": "",
            "defaultViewport": { "kind": "fill" },
            "defaultZoom": 1,
            "defaultAppearance": "system",
            "profiles": [],
            "defaultProfileId": "default",
        })
    }

    #[test]
    fn the_document_is_written_as_the_web_wrote_it_and_read_back() {
        let written = |preferences: &Preferences, rest| serde_json::from_str::<Value>(&preferences.write(rest)).unwrap();
        assert_eq!(written(&Preferences::default(), Map::new()), defaults());
        let changed = Preferences {
            recording_frame_rate: 60,
            recording_cursor: false,
            recording_mouse: true,
            recording_keys: true,
            auto_float: false,
            links_inside: true,
            engine: Engine::Custom,
            custom_search: "https://search.example/?q=%s".into(),
            viewport: Viewport::preset(Preset::of("iphone-se").unwrap(), None),
            zoom: 1.25,
            appearance: Appearance::Dark,
            profiles: vec![Profile { id: "profile-work".into(), name: "Work".into() }],
            default_profile: "profile-work".into(),
        };
        assert_eq!(read(written(&changed, Map::new())), changed);
        assert_eq!(changed.viewport.size(), Some(Extent { width: 375., height: 667. }));
        assert_eq!(
            changed.changed(),
            [
                "Search engine",
                "Floating browser preview",
                "Tab recording",
                "Open links in",
                "Default browser profile",
                "Default browser viewport",
                "Default browser zoom",
                "Default browser appearance"
            ]
        );
        // A newer build's fields are kept.
        let (preferences, rest) = parse(Some(r#"{"version":2,"searchEngine":"bing","recordingFrameRate":60}"#));
        assert_eq!(preferences.engine, Engine::Bing);
        let mut expected = defaults();
        expected["searchEngine"] = "bing".into();
        expected["recordingFrameRate"] = 60.into();
        assert_eq!(written(&preferences, rest), expected);
    }

    #[test]
    fn a_wrong_value_takes_its_default() {
        for text in [None, Some(""), Some("not json"), Some("[]"), Some("7"), Some("\"text\"")] {
            assert_eq!(parse(text).0, Preferences::default(), "{text:?}");
        }
        for stored in [
            json!({ "searchEngine": "altavista", "customSearchUrl": 7 }),
            json!({ "searchEngine": "__proto__" }),
            json!({ "customSearchUrl": format!("https://search.example/?q=%s&pad={}", "x".repeat(CUSTOM_SEARCH_MAX)) }),
            json!({ "openLinksIn": "unknown", "browserAutoShowFloatingPreview": "false" }),
            json!({ "browserRecordingShowKeyPresses": "true", "browserRecordingFrameRate": 999 }),
            json!({ "defaultViewport": { "kind": "freeform", "width": 100, "height": 100 }, "defaultZoom": 1.01, "defaultAppearance": "sepia" }),
            json!({ "defaultViewport": { "kind": "preset", "preset": "nokia" }, "defaultZoom": "1" }),
            json!({ "defaultViewport": 7, "defaultZoom": null, "profiles": "none", "defaultProfileId": "incognito" }),
        ] {
            assert_eq!(read(stored.clone()), Preferences::default(), "{stored}");
        }
    }

    #[test]
    fn the_custom_engine_is_kept_while_another_is_chosen() {
        let mut preferences = Preferences::default();
        assert_eq!(preferences.search_template(), "https://duckduckgo.com/?q=%s");
        preferences.engine = Engine::Custom;
        for unusable in ["", "search.example/?q=%s", "https://search.example/", "ftp://search.example/?q=%s", "https://%s.example/"] {
            preferences.custom_search = unusable.into();
            assert_eq!(preferences.search_template(), "https://duckduckgo.com/?q=%s", "{unusable}");
        }
        preferences.custom_search = "https://search.example/?q=%s".into();
        assert_eq!(preferences.search_template(), "https://search.example/?q=%s");
        preferences.engine = Engine::Google;
        assert_eq!(preferences.search_template(), "https://www.google.com/search?q=%s");
        assert_eq!(preferences.changed(), ["Search engine"]);
        preferences.reset();
        assert_eq!(preferences, Preferences::default());
    }

    #[test]
    fn profiles_have_a_name_of_their_own_and_a_limit() {
        let names = |profiles: Vec<Profile>| profiles.into_iter().map(|profile| profile.name).collect::<Vec<_>>();
        let mut preferences = Preferences::default();
        assert_eq!(names(preferences.all_profiles()), ["Default", "Incognito"]);
        assert_eq!(names(preferences.kept_profiles()), ["Default"]);
        for (base, id) in [("New profile", "profile-one"), ("New profile", "profile-two"), ("Default", "profile-three")] {
            preferences.add_profile(base, id.into()).unwrap();
        }
        assert_eq!(names(preferences.profiles.clone()), ["New profile", "New profile 2", "Default 2"]);
        for id in ["profile-one", "default", "incognito", "../etc", "Work", ""] {
            assert_eq!(preferences.add_profile("Work", id.into()), None, "{id}");
        }
        let id = new_profile_id();
        assert!(is_profile_id(&id) && id.len() == "profile-".len() + 36, "{id}");
        preferences.rename_profile("profile-one", &format!("  {}  ", "w".repeat(PROFILE_NAME_MAX + 5)));
        assert_eq!(preferences.profiles[0].name, "w".repeat(PROFILE_NAME_MAX));
        let before = preferences.clone();
        preferences.rename_profile("profile-one", "   ");
        preferences.rename_profile("default", "Mine");
        assert_eq!(preferences, before);
        for index in preferences.profiles.len()..PROFILES_MAX {
            preferences.add_profile("New profile", format!("profile-{index}")).unwrap();
        }
        assert_eq!(preferences.add_profile("New profile", "profile-over".into()), None);
    }

    #[test]
    fn a_removed_default_profile_leaves_the_built_in_one_and_a_reset_keeps_the_profiles() {
        let mut preferences = Preferences::default();
        preferences.add_profile("Work", "profile-work".into()).unwrap();
        preferences.add_profile("Play", "profile-play".into()).unwrap();
        preferences.default_profile = "profile-work".into();
        preferences.remove_profile("profile-play");
        assert_eq!(preferences.default_profile, "profile-work");
        let mut restored = Preferences { zoom: 2., ..preferences.clone() };
        restored.reset();
        assert_eq!(restored, Preferences { profiles: preferences.profiles.clone(), ..Default::default() });
        preferences.remove_profile("profile-work");
        assert_eq!(preferences, Preferences::default());
    }

    #[test]
    fn stored_profiles_are_ones_this_app_made() {
        let mut stored = json!({ "profiles": [
            { "id": "profile-a", "name": "A" },
            { "id": "profile-a", "name": "Again" },
            { "id": "default", "name": "Mine" },
            { "id": "incognito", "name": "Hidden" },
            { "id": "../../Library", "name": "Up" },
            { "id": "Profile-B", "name": "Capital" },
            { "id": "profile-c", "name": "   " },
            { "id": "profile-d", "name": "d".repeat(PROFILE_NAME_MAX + 1) },
            { "id": 7, "name": "Seven" },
            "profile-e",
            { "id": "profile-f", "name": "F" },
        ], "defaultProfileId": "profile-f" });
        let preferences = read(stored.clone());
        assert_eq!(preferences.profiles.iter().map(|profile| profile.id.as_str()).collect::<Vec<_>>(), ["profile-a", "profile-f"]);
        assert_eq!(preferences.default_profile, "profile-f");
        for gone in [json!("profile-gone"), json!("incognito"), json!("../../Library"), json!(7)] {
            stored["defaultProfileId"] = gone;
            assert_eq!(read(stored.clone()).default_profile, "default");
        }
        let many: Vec<Value> = (0..PROFILES_MAX + 6).map(|index| json!({ "id": format!("profile-{index}"), "name": format!("P{index}") })).collect();
        assert_eq!(read(json!({ "profiles": many })).profiles.len(), PROFILES_MAX);
    }
}
