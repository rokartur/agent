//! The state behind the appearance page: the committed settings and themes, a preview shown on top of them, the undo
//! history, and what is to be written (`appearance-store.ts`). It knows nothing of windows: `appearance` paints it.

use std::collections::BTreeMap;

use ade_host::themes::{PublishedTheme, Selection};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::css;
use super::model::{self, Env, Loaded, STORAGE_KEY, Scheme, Settings, Status};
use super::themes::{self, DEFAULT_THEME, LIMIT_NAME, LIMIT_THEMES, Mode, Palette, Theme, fresh_identity, is_color, is_name, is_token};

const HISTORY: usize = 50;

/// The published themes as last read, so the first frame has them, and which sets this device has taken.
pub const PUBLISHED_KEY: &str = "agent.published-themes.v1";
pub const TAKEN_KEY: &str = "agent.published-themes-taken.v1";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Taken {
    #[serde(skip_serializing_if = "Option::is_none")]
    theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    appearance: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Snapshot {
    settings: Settings,
    themes: Vec<Theme>,
}

/// The colors typed so far for a theme, shown but not saved.
#[derive(Clone, Debug, PartialEq)]
struct Edit {
    theme: Theme,
    mode: Mode,
}

pub struct Store {
    committed: Snapshot,
    status: Status,
    extra: Map<String, Value>,
    /// Why the last change was not written.
    save_error: Option<&'static str>,
    past: Vec<Snapshot>,
    future: Vec<Snapshot>,
    preview: Option<Settings>,
    edit: Option<Edit>,
    files: Vec<PublishedTheme>,
    published: Vec<Theme>,
    problems: Vec<String>,
    taken: Taken,
    /// What is to be written, by key.
    writes: BTreeMap<&'static str, String>,
}

pub type Outcome<T = ()> = Result<T, String>;

const NEWER: &str = "These settings were saved by a newer version of Agent, so this change is kept for this session only and the saved ones are left as they are.";

fn full() -> String {
    format!("Agent keeps at most {LIMIT_THEMES} themes of your own; delete one first.")
}

fn read_files(files: &[PublishedTheme]) -> Vec<Theme> {
    files.iter().filter_map(|file| themes::read_published(&file.id, &file.text, file.background.as_deref())).collect()
}

impl Store {
    /// The store as `kept` has it: the value of each key.
    pub fn new(kept: impl Fn(&str) -> Option<String>) -> Store {
        let Loaded { status, settings, themes, extra } = model::read_stored(kept(STORAGE_KEY).as_deref());
        let files: Vec<PublishedTheme> = kept(PUBLISHED_KEY).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        Store {
            // A slot whose theme is not there is kept: a published theme can come back, and until then the default is
            // shown.
            committed: Snapshot { settings, themes },
            status,
            extra,
            save_error: None,
            past: Vec::new(),
            future: Vec::new(),
            preview: None,
            edit: None,
            published: read_files(&files),
            files,
            problems: Vec::new(),
            taken: kept(TAKEN_KEY).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default(),
            writes: BTreeMap::new(),
        }
    }

    pub fn writes(&mut self) -> BTreeMap<&'static str, String> {
        std::mem::take(&mut self.writes)
    }

    // ---- what there is ----

    fn slot(&self, id: &str, mode: Mode, own: &[Theme]) -> String {
        let there = themes::builtins().iter().chain(&self.published).chain(own).any(|theme| theme.id == id && theme.supports(mode));
        if there { id.into() } else { DEFAULT_THEME.into() }
    }

    /// A slot holds a theme only if there is one with a palette for its mode; otherwise it holds the default.
    fn fitted(&self, settings: &Settings, own: &[Theme]) -> Settings {
        let light_theme = self.slot(&settings.light_theme, Mode::Light, own);
        Settings { light_theme, dark_theme: self.slot(&settings.dark_theme, Mode::Dark, own), ..settings.clone() }
    }

    /// The committed settings; a preview is not in them.
    pub fn settings(&self) -> Settings {
        self.fitted(&self.committed.settings, &self.committed.themes)
    }

    /// The settings as shown: the committed ones under the preview.
    pub fn shown(&self) -> Settings {
        let mut shown = self.fitted(self.preview.as_ref().unwrap_or(&self.committed.settings), &self.committed.themes);
        if self.edit.is_some() {
            // A theme being edited shows its own accent, or typing one would change nothing on screen.
            shown.accent = None;
        }
        shown
    }

    /// The user's own themes.
    pub fn themes(&self) -> &[Theme] {
        &self.committed.themes
    }

    /// The themes published for this computer, less those with the id of one of the user's own.
    pub fn published(&self) -> impl Iterator<Item = &Theme> {
        self.published.iter().filter(|theme| self.own(&theme.id).is_none())
    }

    /// Every theme there is to choose from.
    pub fn known(&self) -> Vec<Theme> {
        themes::builtins().iter().chain(self.published()).chain(&self.committed.themes).cloned().collect()
    }

    /// The theme `id` as it is saved.
    pub fn find(&self, id: &str) -> Option<&Theme> {
        self.own(id).or_else(|| self.published.iter().chain(themes::builtins()).find(|theme| theme.id == id))
    }

    /// The theme `id` as the windows show it: with the colors being typed for it.
    pub fn visible(&self, id: &str) -> Option<Theme> {
        let mut theme = self.find(id)?.clone();
        if let Some(Edit { theme: typed, mode }) = &self.edit
            && typed.id == id
            && let Some(palette) = typed.palette(*mode)
        {
            theme.set_palette(*mode, palette.clone());
            // Colors of anyone are measured before they are painted, a built-in's being changed among them.
            theme.builtin = false;
        }
        Some(theme)
    }

    /// The CSS of the theme shown for `mode`, or nothing while custom CSS is not allowed.
    pub fn css(&self, mode: Mode) -> &str {
        let shown = self.shown();
        self.find(shown.theme(mode)).and_then(|theme| theme.css.as_deref()).filter(|_| shown.allow_custom_css).unwrap_or_default()
    }

    fn own(&self, id: &str) -> Option<&Theme> {
        self.committed.themes.iter().find(|theme| theme.id == id)
    }

    /// Files in the themes folder that are not used, each with the reason.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn save_error(&self) -> Option<&'static str> {
        self.save_error
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    #[cfg(any(test, feature = "driver"))]
    pub fn previewing(&self) -> bool {
        self.preview.is_some() || self.edit.is_some()
    }

    // ---- changes ----

    /// Writes the committed state. A newer format on disk is never written over; the change holds for this session.
    fn persist(&mut self) {
        if self.status == Status::Newer {
            self.save_error = Some(NEWER);
            return;
        }
        self.writes.insert(STORAGE_KEY, model::write_stored(&self.committed.settings, &self.committed.themes, &self.extra));
        self.status = Status::Ok;
    }

    fn commit(&mut self, next: Snapshot) -> Outcome {
        self.past.push(std::mem::replace(&mut self.committed, next));
        if self.past.len() > HISTORY {
            self.past.remove(0);
        }
        self.future.clear();
        self.preview = None;
        self.persist();
        self.save_error.map_or(Ok(()), |error| Err(error.into()))
    }

    fn commit_themes(&mut self, themes: Vec<Theme>) -> Outcome {
        if themes == self.committed.themes {
            return Ok(());
        }
        let settings = self.committed.settings.clone();
        self.commit(Snapshot { settings, themes })
    }

    /// Only a slot that is being set is fitted: a change of anything else leaves the choice of an absent theme alone.
    fn changed(&self, change: impl FnOnce(&mut Settings)) -> Settings {
        let before = &self.committed.settings;
        let mut settings = before.clone();
        change(&mut settings);
        let mut settings = settings.normal();
        for mode in Mode::ALL {
            if settings.theme(mode) != before.theme(mode) {
                let slot = self.slot(settings.theme(mode), mode, &self.committed.themes);
                settings.set_theme(mode, &slot);
            }
        }
        settings
    }

    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> Outcome {
        let settings = self.changed(change);
        if settings == self.committed.settings {
            self.preview = None;
            return Ok(());
        }
        let themes = self.committed.themes.clone();
        self.commit(Snapshot { settings, themes })
    }

    /// Shows a change without keeping it; whether anything is painted differently.
    pub fn preview(&mut self, change: Option<impl FnOnce(&mut Settings)>) -> bool {
        let next = change.map(|change| self.changed(change));
        // A pointer over a theme asks for the same preview with every move: it is painted once.
        let different = next != self.preview;
        self.preview = next;
        different
    }

    pub fn preview_edit(&mut self, id: &str, mode: Mode, palette: Palette) {
        self.edit = self.find(id).cloned().map(|mut theme| {
            theme.set_palette(mode, palette);
            Edit { theme, mode }
        });
    }

    pub fn end_edit(&mut self) {
        self.edit = None;
    }

    pub fn undo(&mut self) {
        let Some(previous) = self.past.pop() else { return };
        self.future.insert(0, std::mem::replace(&mut self.committed, previous));
        self.future.truncate(HISTORY);
        self.moved();
    }

    pub fn redo(&mut self) {
        if self.future.is_empty() {
            return;
        }
        let next = self.future.remove(0);
        self.past.push(std::mem::replace(&mut self.committed, next));
        self.moved();
    }

    fn moved(&mut self) {
        self.preview = None;
        self.edit = None;
        self.persist();
    }

    pub fn add(&mut self, theme: Theme) -> Outcome {
        self.add_all(vec![theme])
    }

    /// Brings in the themes of one file, as one step back.
    pub fn add_all(&mut self, themes: Vec<Theme>) -> Outcome {
        if self.committed.themes.len() + themes.len() > LIMIT_THEMES {
            return Err(full());
        }
        if themes.iter().any(|theme| self.find(&theme.id).is_some()) {
            return Err("A theme with that id already exists.".into());
        }
        let themes = self.committed.themes.iter().cloned().chain(themes).collect();
        self.commit_themes(themes)
    }

    /// Changes the user's own theme `id`.
    fn alter(&mut self, id: &str, change: impl FnOnce(&mut Theme)) -> Outcome {
        let mut themes = self.committed.themes.clone();
        if let Some(theme) = themes.iter_mut().find(|theme| theme.id == id) {
            change(theme);
        }
        self.commit_themes(themes)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Outcome {
        if self.own(id).is_none() {
            return Err("This theme keeps its name; duplicate it to make one of your own.".into());
        }
        if !is_name(name) {
            return Err(format!("A theme name has 1 to {LIMIT_NAME} characters."));
        }
        self.alter(id, |theme| theme.name = name.trim().into())
    }

    /// A copy of `source` under `name`, as a theme of the user's own.
    fn copy(&self, source: &Theme, name: &str) -> Theme {
        let (id, name) = fresh_identity(name, &self.known(), None);
        Theme { id, name, builtin: false, published: false, background: None, ..source.clone() }
    }

    /// The copy's id.
    pub fn duplicate(&mut self, id: &str) -> Outcome<String> {
        let source = self.find(id).ok_or("That theme is not there any more.")?;
        if self.committed.themes.len() >= LIMIT_THEMES {
            return Err(full());
        }
        let name: String = format!("{} copy", source.name).chars().take(LIMIT_NAME).collect();
        let copy = self.copy(source, &name);
        let id = copy.id.clone();
        self.add(copy).map(|()| id)
    }

    pub fn remove(&mut self, id: &str) -> Outcome {
        if self.own(id).is_none() {
            return Err("Only a theme of your own can be deleted.".into());
        }
        let themes = self.committed.themes.iter().filter(|theme| theme.id != id).cloned().collect();
        let mut settings = self.committed.settings.clone();
        for mode in Mode::ALL {
            if settings.theme(mode) == id {
                settings.set_theme(mode, DEFAULT_THEME);
            }
        }
        if self.edit.as_ref().is_some_and(|edit| edit.theme.id == id) {
            self.edit = None;
        }
        self.commit(Snapshot { settings, themes })
    }

    /// Saves `palette` as the colors of `id` for `mode`, and the id it is saved under: a built-in or published theme
    /// stays as it is, and its copy is saved. `assign` uses that theme for the mode.
    pub fn save_edit(&mut self, id: &str, mode: Mode, palette: Palette, assign: bool) -> Outcome<String> {
        for (token, color) in &palette {
            if !is_token(token) {
                return Err(format!("\"{token}\" is not a color Agent has a place for."));
            }
            if !is_color(color) {
                return Err(format!("The color for \"{token}\" is not a literal color such as #1a2b3c or oklch(0.6 0.2 280)."));
            }
        }
        let source = self.find(id).ok_or("That theme is not there any more.")?.clone();
        self.edit = None;
        let mut themes = self.committed.themes.clone();
        let mut theme = source.clone();
        if !source.own() {
            if themes.len() >= LIMIT_THEMES {
                return Err(full());
            }
            theme = self.copy(&source, &source.name);
        }
        theme.set_palette(mode, palette);
        let id = theme.id.clone();
        match themes.iter_mut().find(|known| known.id == id) {
            Some(known) => *known = theme,
            None => themes.push(theme),
        }
        let mut settings = self.committed.settings.clone();
        if assign {
            settings.set_theme(mode, &id);
        }
        self.commit(Snapshot { settings, themes }).map(|()| id)
    }

    /// Saves `css`, cleaned, as the CSS of the user's own theme `id`; how much of it was left out.
    pub fn save_css(&mut self, id: &str, css: &str) -> Outcome<usize> {
        if self.own(id).is_none() {
            return Err("Only the CSS of your own theme can be changed; duplicate this one first.".into());
        }
        let cleaned = css::sanitize(css);
        self.alter(id, |theme| theme.css = Some(cleaned.css).filter(|css| !css.is_empty())).map(|()| cleaned.removed.len())
    }

    /// The way back from CSS that makes the interface hard to use: custom CSS off, the default theme for the mode in use.
    pub fn rescue(&mut self, env: Env) -> Outcome {
        let mode = model::resolve(&self.committed.settings, env).mode;
        self.update(|settings| {
            settings.allow_custom_css = false;
            settings.set_theme(mode, DEFAULT_THEME);
        })
    }

    // ---- the themes published for this computer ----

    /// Takes the themes folder as it is now, and a theme or a mode set since.
    pub fn set_published(&mut self, files: Vec<PublishedTheme>, selection: &Selection, skipped: Vec<String>) {
        if files != self.files {
            self.published = read_files(&files);
            self.writes.insert(PUBLISHED_KEY, serde_json::to_string(&files).unwrap_or_default());
            self.files = files;
        }
        self.problems = skipped;
        self.take(selection);
    }

    /// The settings a set asks for, once each: what the user chooses after it stays. A theme with one palette brings
    /// its mode, unless a mode was set with it or after it. A theme that is not here yet is taken when it comes.
    fn take(&mut self, selection: &Selection) {
        let mut taken = self.taken.clone();
        let mut scheme = None;
        if let Some(appearance) = &selection.appearance {
            let set = format!("{appearance}@{}", selection.appearance_set_at);
            let wanted = match appearance.as_str() {
                "light" => Some(Scheme::Light),
                "dark" => Some(Scheme::Dark),
                "system" => Some(Scheme::System),
                _ => None,
            };
            if wanted.is_some() && taken.appearance.as_ref() != Some(&set) {
                (scheme, taken.appearance) = (wanted, Some(set));
            }
        }
        let mut slots = Vec::new();
        if let Some(theme) = &selection.theme {
            let set = format!("{theme}@{}", selection.theme_set_at);
            if taken.theme.as_ref() != Some(&set)
                && let Some(found) = self.find(theme)
            {
                slots = Mode::ALL.into_iter().filter(|mode| found.supports(*mode)).collect();
                let mode_since = selection.appearance.is_some() && selection.appearance_set_at >= selection.theme_set_at;
                if let ([mode], false) = (slots.as_slice(), mode_since) {
                    scheme = Some(if *mode == Mode::Dark { Scheme::Dark } else { Scheme::Light });
                }
                taken.theme = Some(set);
            }
        }
        if taken == self.taken {
            return;
        }
        let written = self.update(|settings| {
            settings.scheme = scheme.unwrap_or(settings.scheme);
            for mode in slots {
                settings.set_theme(mode, selection.theme.as_deref().unwrap_or(DEFAULT_THEME));
            }
        });
        self.taken = taken;
        // Not written down when the choice was not: the next start takes it then.
        if written.is_ok() {
            self.writes.insert(TAKEN_KEY, serde_json::to_string(&self.taken).unwrap_or_default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Kept = BTreeMap<&'static str, String>;

    fn on(kept: &Kept) -> Store {
        Store::new(|key| kept.get(key).cloned())
    }

    fn make() -> Store {
        on(&Kept::new())
    }

    fn night() -> Theme {
        themes::parse_import(r##"{"name":"Night","mode":"dark","colors":{"background":"#000","foreground":"#fff"}}"##, &[], None).unwrap().theme
    }

    fn clear(store: &mut Store) {
        store.preview(None::<fn(&mut Settings)>);
    }

    #[test]
    fn css_is_saved_clean_and_the_way_back_turns_it_off() {
        let mut store = make();
        store.add(night()).unwrap();
        assert!(store.save_css("ocean", ":root{}").is_err());
        assert_eq!(store.save_css("night", "@import 'x'; :root{--accent:red}"), Ok(1));
        let css = ":root {\n  --accent: red;\n}\n";
        assert_eq!(store.find("night").unwrap().css.as_deref(), Some(css));
        store.update(|settings| settings.dark_theme = "night".into()).unwrap();
        assert_eq!(store.css(Mode::Dark), "");
        store.update(|settings| settings.allow_custom_css = true).unwrap();
        assert_eq!((store.css(Mode::Dark), store.css(Mode::Light)), (css, ""));
        store.rescue(Env { dark: true, ..Env::default() }).unwrap();
        let settings = store.settings();
        assert_eq!((settings.dark_theme.as_str(), settings.allow_custom_css, store.css(Mode::Dark)), ("agent", false, ""));
        assert_eq!(store.find("night").unwrap().css.as_deref(), Some(css));
        store.save_css("night", "").unwrap();
        assert_eq!(store.find("night").unwrap().css, None);
    }

    #[test]
    fn a_change_is_written_and_read_by_the_next_store() {
        let mut store = make();
        assert_eq!(store.status(), Status::Empty);
        store.update(|settings| settings.contrast = 130).unwrap();
        store.add(night()).unwrap();
        let again = on(&store.writes());
        assert_eq!((again.settings().contrast, again.themes()[0].id.as_str(), again.status()), (130, "night", Status::Ok));
        assert!(!again.can_undo());
    }

    #[test]
    fn a_damaged_save_is_repaired_and_a_newer_one_left_alone() {
        let mut damaged = on(&Kept::from([(STORAGE_KEY, "{nope".into())]));
        assert_eq!((damaged.status(), damaged.settings()), (Status::Damaged, Settings::default()));
        damaged.update(|settings| settings.glass = 60).unwrap();
        assert_eq!(damaged.status(), Status::Ok);
        let mut newer = on(&Kept::from([(STORAGE_KEY, r#"{"version":9,"settings":{"contrast":140}}"#.into())]));
        assert!(newer.update(|settings| settings.glass = 60).unwrap_err().contains("newer version"));
        assert_eq!((newer.settings().contrast, newer.settings().glass, newer.writes().len()), (140, 60, 0));
        assert!(newer.save_error().is_some());
    }

    #[test]
    fn undo_and_redo_walk_the_changes() {
        let mut store = make();
        for contrast in [110, 120, 130] {
            store.update(|settings| settings.contrast = contrast).unwrap();
        }
        store.undo();
        store.undo();
        assert_eq!((store.settings().contrast, store.can_redo()), (110, true));
        // Written too, so a restart does not bring the undone value back.
        assert_eq!(on(&store.writes()).settings().contrast, 110);
        store.redo();
        assert_eq!(store.settings().contrast, 120);
        store.update(|settings| settings.glass = 50).unwrap();
        assert!(!store.can_redo());
        let steps = store.past.len();
        store.update(|settings| settings.glass = 50).unwrap();
        assert_eq!(store.past.len(), steps);
        for size in 0..120 {
            store.update(|settings| settings.contrast = 60 + size).unwrap();
        }
        assert_eq!(store.past.len(), HISTORY);
        store.update(|settings| settings.contrast = 9000).unwrap();
        assert_eq!(store.settings().contrast, 200);
    }

    #[test]
    fn a_preview_is_shown_and_neither_written_nor_in_the_history() {
        let mut store = make();
        assert!(store.preview(Some(|settings: &mut Settings| settings.dark_theme = "ocean".into())));
        assert!(!store.preview(Some(|settings: &mut Settings| settings.dark_theme = "ocean".into())));
        assert_eq!((store.shown().dark_theme.as_str(), store.settings().dark_theme.as_str()), ("ocean", "agent"));
        assert!(!store.can_undo() && store.writes().is_empty() && store.previewing());
        clear(&mut store);
        assert_eq!(store.shown(), store.settings());
        store.preview(Some(|settings: &mut Settings| settings.dark_theme = "ocean".into()));
        store.update(|settings| settings.contrast = 120).unwrap();
        assert!(!store.previewing() && store.settings().dark_theme == "agent");
    }

    #[test]
    fn a_slot_takes_only_a_theme_with_its_palette() {
        let mut store = make();
        store.add(night()).unwrap();
        store.update(|settings| settings.dark_theme = "night".into()).unwrap();
        store.update(|settings| settings.light_theme = "night".into()).unwrap();
        assert_eq!((store.settings().dark_theme, store.settings().light_theme), ("night".into(), "agent".into()));
        store.update(|settings| settings.dark_theme = "nowhere".into()).unwrap();
        assert_eq!(store.settings().dark_theme, "agent");
    }

    #[test]
    fn the_user_s_own_themes_are_changed_and_others_copied() {
        let mut store = make();
        store.add(night()).unwrap();
        assert!(store.add(night()).is_err());
        store.rename("night", " Late ").unwrap();
        assert_eq!(store.themes()[0].name, "Late");
        assert!(store.rename("night", &"x".repeat(49)).is_err() && store.rename("night", " ").is_err() && store.rename("ocean", "Sea").is_err());
        let copy = store.duplicate("ocean").unwrap();
        assert_eq!((copy.as_str(), store.themes()[1].name.as_str(), store.themes()[1].own()), ("ocean-copy", "Ocean copy", true));
        store.update(|settings| settings.dark_theme = "night".into()).unwrap();
        store.remove("night").unwrap();
        assert_eq!((store.settings().dark_theme.as_str(), store.themes().len()), ("agent", 1));
        assert!(store.remove("ocean").is_err());
        store.undo();
        assert_eq!(store.settings().dark_theme, "night");
    }

    #[test]
    fn colors_are_edited_in_place_or_in_a_copy() {
        let mut store = make();
        store.add(night()).unwrap();
        let palette = Palette::from([("background".to_string(), "#111".to_string())]);
        store.preview_edit("night", Mode::Dark, palette.clone());
        assert_eq!(store.visible("night").unwrap().dark, Some(palette.clone()));
        assert_ne!(store.themes()[0].dark, Some(palette.clone()));
        assert_eq!(store.save_edit("night", Mode::Dark, palette.clone(), false).unwrap(), "night");
        assert!(!store.previewing());
        let copy = store.save_edit("ocean", Mode::Dark, palette.clone(), true).unwrap();
        assert_eq!((copy.as_str(), store.settings().dark_theme.as_str()), ("ocean-2", "ocean-2"));
        assert!(store.find("ocean").unwrap().dark.as_ref().unwrap().len() > 1);
        for (token, color) in [("nonsense", "#fff"), ("background", "url(x)")] {
            assert!(store.save_edit("night", Mode::Dark, Palette::from([(token.into(), color.into())]), false).is_err());
        }
    }

    #[test]
    fn at_most_a_hundred_themes() {
        let mut store = make();
        for index in 0..LIMIT_THEMES {
            store.add(Theme { id: format!("night-{index}"), name: format!("Night {index}"), ..night() }).unwrap();
        }
        for refused in [store.add(night()), store.duplicate("ocean").map(drop), store.save_edit("ocean", Mode::Dark, Palette::new(), false).map(drop)] {
            assert_eq!(refused, Err(full()));
        }
    }

    #[test]
    fn a_published_theme_is_taken_once() {
        let file = |id: &str| PublishedTheme { id: id.into(), text: format!(r##"{{"name":"{id}","mode":"dark","colors":{{"background":"#000"}}}}"##), background: None };
        let set = |theme: &str, at| Selection { theme: Some(theme.into()), theme_set_at: at, ..Selection::default() };
        let mut store = make();
        // Not there yet: taken when it comes.
        store.set_published(Vec::new(), &set("dusk", 5), Vec::new());
        assert_eq!(store.settings().dark_theme, "agent");
        store.set_published(vec![file("dusk")], &set("dusk", 5), vec!["bad.json: no".into()]);
        assert_eq!((store.settings().dark_theme.as_str(), store.settings().scheme, store.problems().len()), ("dusk", Scheme::Dark, 1));
        // What the user chooses after it stays.
        store.update(|settings| settings.dark_theme = "ocean".into()).unwrap();
        store.set_published(vec![file("dusk")], &set("dusk", 5), Vec::new());
        assert_eq!(store.settings().dark_theme, "ocean");
        store.set_published(vec![file("dusk")], &set("dusk", 6), Vec::new());
        assert_eq!(store.settings().dark_theme, "dusk");
        // The first frame of the next start has it, and a theme that is gone keeps its slot for when it is back.
        let kept = store.writes();
        let mut again = on(&kept);
        assert_eq!(again.settings().dark_theme, "dusk");
        again.set_published(Vec::new(), &set("dusk", 6), Vec::new());
        assert_eq!(again.settings().dark_theme, "agent");
        again.update(|settings| settings.contrast = 120).unwrap();
        again.set_published(vec![file("dusk")], &set("dusk", 6), Vec::new());
        assert_eq!(again.settings().dark_theme, "dusk");
        // A mode set with the theme or after it is the one that holds.
        let both = Selection { appearance: Some("system".into()), appearance_set_at: 7, ..set("dusk", 7) };
        again.set_published(vec![file("dusk")], &both, Vec::new());
        assert_eq!(again.settings().scheme, Scheme::System);
    }
}
