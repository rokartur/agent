//! The settings' sections as the page lists them: the catalog's, those only some computers have, and one for each page
//! the host generates that none of them draws.

use ade_host::settings::{SettingField, SettingsView};
use gpui_kit::SharedString;

use super::catalog::{BUILT_IN, OWN, SECRETS, SNAPSHOTS};
pub use super::catalog::{Fixed, FixedRow};
use super::search::Row;

pub const GENERAL: &str = "general";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Preferences,
    Agents,
    Code,
    Connections,
    More,
}

impl Group {
    const ALL: [Group; 5] = [Group::Preferences, Group::Agents, Group::Code, Group::Connections, Group::More];

    /// Its English heading, and whether only a screen reader hears it.
    fn heading(self) -> (&'static str, bool) {
        match self {
            Group::Preferences => ("Preferences", true),
            Group::Agents => ("Agents", false),
            Group::Code => ("Code", false),
            Group::Connections => ("Connections", false),
            Group::More => ("More", true),
        }
    }
}

/// `Fixed` for sections known only once the host has answered, too.
#[derive(Clone, Debug)]
pub struct Section {
    pub id: SharedString,
    pub title: SharedString,
    pub group: Group,
    pub icon: &'static str,
    pub device: bool,
    pub parent: Option<&'static str>,
    pub after: Option<&'static str>,
    pub aliases: &'static [&'static str],
    pub generated: Option<SharedString>,
    pub fill: bool,
    pub owns_escape: bool,
    pub rows: &'static [FixedRow],
}

impl From<&Fixed> for Section {
    fn from(fixed: &Fixed) -> Section {
        Section {
            id: fixed.id.into(),
            title: fixed.title.into(),
            group: fixed.group,
            icon: fixed.icon,
            device: fixed.device,
            parent: fixed.parent,
            after: fixed.after,
            aliases: fixed.aliases,
            generated: fixed.generated.map(Into::into),
            fill: fixed.fill,
            owns_escape: fixed.owns_escape,
            rows: fixed.rows,
        }
    }
}

impl std::fmt::Debug for FixedRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id)
    }
}

/// The page's own sections; Devices only while the phone options are on.
pub fn built_in(phones: bool) -> Vec<Section> {
    BUILT_IN.iter().filter(|section| phones || section.id != "devices").map(Section::from).collect()
}

/// The sections of the desktop app, for `merge`.
pub fn own(mac: bool, secrets: bool) -> Vec<Section> {
    let snapshots = mac.then_some(&SNAPSHOTS);
    let secrets = secrets.then_some(&SECRETS);
    OWN.iter().chain(snapshots).chain(secrets).map(Section::from).collect()
}

/// `base` with `extra`: one with a known id takes that section's place, a new one joins its group.
pub fn merge(mut base: Vec<Section>, extra: Vec<Section>) -> Vec<Section> {
    for section in extra {
        if let Some(known) = base.iter_mut().find(|known| known.id == section.id) {
            *known = section;
            continue;
        }
        match section.after.and_then(|after| base.iter().position(|known| known.id == after)) {
            Some(at) => base.insert(at + 1, section),
            None => base.push(section),
        }
    }
    base
}

/// A path segment for a generated page's title: "Sidebar card" is `sidebar-card`.
fn slug(title: &str) -> String {
    let words: Vec<String> = title.to_lowercase().split(|char: char| !char.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect();
    if words.is_empty() { "page".into() } else { words.join("-") }
}

pub fn for_generated<'a>(sections: &'a [Section], title: &str) -> Option<&'a Section> {
    sections.iter().find(|section| section.generated.as_deref() == Some(title))
}

/// `sections`, and one for each of the pages `titles` that none of them draws: a group the schema gained since.
pub fn with_generated<'a>(mut sections: Vec<Section>, titles: impl IntoIterator<Item = &'a str>) -> Vec<Section> {
    for title in titles {
        if for_generated(&sections, title).is_some() {
            continue;
        }
        let mut id = slug(title);
        while sections.iter().any(|section| section.id == id) {
            id.push_str("-settings");
        }
        let title = SharedString::from(title.to_string());
        sections.push(Section {
            id: id.into(),
            title: title.clone(),
            group: Group::Preferences,
            icon: "settings-2",
            device: false,
            parent: None,
            after: None,
            aliases: &[],
            generated: Some(title),
            fill: false,
            owns_escape: false,
            rows: &[],
        });
    }
    sections
}

pub struct NavGroup<'a> {
    pub heading: &'static str,
    /// Only a screen reader hears the heading.
    pub hidden: bool,
    pub sections: Vec<&'a Section>,
}

/// The navigation: the five groups in order, each with its sections, detail pages left out.
pub fn nav_groups(sections: &[Section]) -> Vec<NavGroup<'_>> {
    Group::ALL
        .into_iter()
        .map(|group| {
            let (heading, hidden) = group.heading();
            NavGroup { heading, hidden, sections: sections.iter().filter(|section| section.group == group && section.parent.is_none()).collect() }
        })
        .filter(|group| !group.sections.is_empty())
        .collect()
}

/// A section's English name; empty for an id nothing has.
pub fn label(sections: &[Section], id: &str) -> SharedString {
    sections.iter().find(|section| section.id == id).map(|section| section.title.clone()).unwrap_or_default()
}

/// The entry marked in the navigation while `id` shows: its own, or its parent's for a detail page.
pub fn nav_entry(sections: &[Section], id: &str) -> SharedString {
    let parent = sections.iter().find(|section| section.id == id).and_then(|section| section.parent);
    parent.map_or_else(|| id.to_string().into(), Into::into)
}

/// The anchor of a generated key's row: its path, safe in a link's hash.
pub fn field_anchor(path: &[String]) -> String {
    let safe = |part: &String| {
        let mut out = String::new();
        for char in part.chars() {
            if char.is_ascii_alphanumeric() || "_.:".contains(char) {
                out.push(char);
            } else if !out.ends_with('\u{0}') {
                out.push('\u{0}');
            }
        }
        out.replace('\u{0}', "_")
    };
    format!("setting-{}", path.iter().map(safe).collect::<Vec<_>>().join("-"))
}

/// A list or a map, which another page edits; it folds under Advanced. The environment has its own page.
pub fn is_advanced(field: &SettingField) -> bool {
    field.path[0] != "env" && (field.value.is_array() || field.value.is_object())
}

/// Keys with rows of their own, so their generated rows are left out: the language and the thread details card, which
/// General keeps on this device, the color scheme, which Appearance picks, and the three of Background activity, saved for
/// this computer and not for a project.
const REPLACED: [&str; 6] = ["appearance", "language", "thread_details", "keep_awake", "resume_on_start", "run_in_background"];

pub fn is_replaced(field: &SettingField) -> bool {
    field.path.len() == 1 && REPLACED.contains(&field.path[0].as_str())
}

/// The rows of `sections` the search knows.
pub fn rows(sections: &[Section]) -> Vec<Row> {
    let of = |section: &Section| {
        let id = section.id.clone();
        section.rows.iter().map(move |row| Row {
            id: row.id.into(),
            title: row.title.into(),
            section: id.clone(),
            target: row.target.map(Into::into),
            terms: row.terms.iter().map(|term| SharedString::from(*term)).collect(),
            secondary: false,
        })
    };
    sections.iter().flat_map(of).collect()
}

/// A row for every key of the generated pages, found by its label and by its name in settings.json.
pub fn generated_rows(view: Option<&SettingsView>, sections: &[Section]) -> Vec<Row> {
    let Some(view) = view else { return Vec::new() };
    let mut rows = Vec::new();
    for page in &view.pages {
        let section = for_generated(sections, &page.title).map_or_else(|| slug(&page.title).into(), |section| section.id.clone());
        rows.extend(page.fields.iter().filter(|field| !is_replaced(field)).map(|field| Row {
            id: field_anchor(&field.path).into(),
            title: field.label.clone().into(),
            section: section.clone(),
            target: None,
            terms: vec![field.path.join(".").into(), field.path.join(" ").into()],
            secondary: false,
        }));
    }
    rows
}

#[cfg(test)]
pub mod tests {
    use ade_host::settings::{Diagnostics, FieldKind, SettingsGroup};
    use serde_json::{Value, json};

    use super::*;

    pub fn field(path: &[&str], label: &str, value: Value) -> SettingField {
        SettingField {
            path: path.iter().map(|part| part.to_string()).collect(),
            label: label.into(),
            kind: FieldKind::Text,
            choices: Vec::new(),
            value,
            own: String::new(),
            set_here: false,
            marker: String::new(),
            locked: false,
        }
    }

    pub fn view(pages: &[(&str, Vec<SettingField>)]) -> SettingsView {
        let pages = pages.iter().map(|(title, fields)| SettingsGroup { title: title.to_string(), note: None, fields: fields.clone() }).collect();
        let diagnostics = Diagnostics { version: String::new(), policy: String::new(), log: String::new(), tail: String::new() };
        SettingsView { pages, project_overrides: Vec::new(), mcp_servers: Vec::new(), diagnostics, notice: String::new() }
    }

    fn titles(group: &NavGroup) -> Vec<String> {
        group.sections.iter().map(|section| section.title.to_string()).collect()
    }

    #[test]
    fn the_navigation_keeps_the_five_groups_and_their_order() {
        let sections = merge(built_in(true), own(true, true));
        let groups = nav_groups(&sections);
        assert_eq!(groups.iter().map(|group| (group.heading, group.hidden)).collect::<Vec<_>>(), [("Preferences", true), ("Agents", false), ("Code", false), ("Connections", false), ("More", true)]);
        let expected: [&[&str]; 5] = [
            &["General", "Appearance", "Chat", "Notifications", "Keybindings", "Voice", "SnapShots"],
            &["Providers", "Secrets", "Bots", "Tools", "MCP servers", "Archive", "Threads", "Browser", "Devices", "Scheduled tasks", "Wake"],
            &["Projects", "Scripts", "Source control", "Worktree"],
            &["Environments", "Sharing & access", "Environment"],
            &["Diagnostics", "Background activity", "Labs", "About"],
        ];
        assert_eq!(groups.iter().map(titles).collect::<Vec<_>>(), expected);
        assert!(sections.iter().any(|section| section.id == "open-source-licenses" && section.parent == Some("about")));
        assert_eq!((nav_entry(&sections, "diagnostics-details"), nav_entry(&sections, "labs")), ("diagnostics".into(), "labs".into()));
        // One of a known id took its place.
        assert_eq!(sections.iter().filter(|section| section.id == "diagnostics").count(), 1);
        assert!(!built_in(false).iter().any(|section| section.id == "devices"));
    }

    #[test]
    fn the_pages_saved_on_this_device_alone_have_no_scope() {
        let sections = built_in(true);
        let device: Vec<&str> = sections.iter().filter(|section| section.device).map(|section| section.id.as_ref()).collect();
        assert_eq!(
            device,
            ["appearance", "chat", "voice", "providers", "bots", "archive", "threads", "devices", "projects", "connections", "access", "diagnostics", "labs", "about", "open-source-licenses"]
        );
    }

    #[test]
    fn a_generated_page_nobody_draws_gets_a_section_once() {
        let sections = built_in(true);
        assert_eq!(for_generated(&sections, "Worktree").unwrap().id, "worktrees");
        let count = sections.len();
        let grown = with_generated(sections, ["General", "Worktree", "Sidebar card", "Environment"]);
        assert_eq!((grown.len(), grown.last().unwrap().id.as_ref(), grown.last().unwrap().title.as_ref()), (count + 1, "sidebar-card", "Sidebar card"));
        assert_eq!(with_generated(grown, ["Sidebar card"]).len(), count + 1);
    }

    #[test]
    fn keys_with_rows_elsewhere_are_left_out_and_lists_fold() {
        assert!(REPLACED.iter().all(|key| is_replaced(&field(&[key], key, false.into()))));
        assert!(!is_replaced(&field(&["hibernate_minutes"], "", 120.into())) && !is_replaced(&field(&["wake", "keep_awake"], "", false.into())));
        let anchor = |path: &[&str]| field_anchor(&field(path, "", Value::Null).path);
        assert_eq!(
            [anchor(&["hibernate_minutes"]), anchor(&["worktree", "branchPrefix"]), anchor(&["agents", "Claude Code", "env"])],
            ["setting-hibernate_minutes", "setting-worktree-branchPrefix", "setting-agents-Claude_Code-env"]
        );
        assert!(is_advanced(&field(&["hidden_projects"], "", json!([]))) && is_advanced(&field(&["views"], "", json!([{ "name": "Mine" }]))));
        assert!(!is_advanced(&field(&["hibernate_minutes"], "", 120.into())) && !is_advanced(&field(&["env"], "", json!({ "TOKEN": "[secret]" }))));
    }
}
