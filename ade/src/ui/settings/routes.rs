//! Where a settings link lands: `/settings/<section>#<row>` as T3 Code writes it, the names the app opens the settings
//! with, and the paths that were renamed since. An unknown path goes to General.
//! The renamed paths and the anchor redirect are adapted from T3 Code,
//! apps/web/src/components/settings/settingsSearch.ts and apps/web/src/routes/_chat.settings.tsx at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::SharedString;

use super::search::Row;
use super::sections::{GENERAL, Section};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Location {
    pub section: SharedString,
    /// The row or anchor to show, without `#`; empty for the top of the section.
    pub hash: SharedString,
}

/// Paths T3 Code renamed. Each lands on the new name when a section has it: Maintenance is Diagnostics here.
const RENAMED: [(&str, &str); 3] = [("integrations", "browser"), ("storage", "maintenance"), ("beta", "labs")];

fn key(text: &str) -> String {
    text.trim().to_lowercase()
}

/// A section registered under a name wins over another's title or alias.
fn find(sections: &[Section], name: &str) -> Option<SharedString> {
    let name = key(name);
    let by_id = sections.iter().find(|section| key(&section.id) == name);
    let named = |section: &&Section| key(&section.title) == name || section.aliases.iter().any(|alias| key(alias) == name);
    by_id.or_else(|| sections.iter().find(named)).map(|section| section.id.clone())
}

fn decoded(text: &str) -> String {
    percent_encoding::percent_decode_str(text).decode_utf8().map_or_else(|_| text.to_string(), Into::into)
}

/// The path and the anchor of `target`: the hash router's own `#/` is no anchor, and a query is dropped.
fn parts(target: &str) -> (&str, String) {
    let text = target.trim();
    let text = if text.starts_with("#/") { &text[1..] } else { text };
    let (path, hash) = text.split_once('#').unwrap_or((text, ""));
    (path.split('?').next().unwrap_or_default(), decoded(hash).trim().to_string())
}

/// The section and row `target` names: a path, a path with an anchor, or a section's name.
pub fn resolve(target: Option<&str>, sections: &[Section], rows: &[Row]) -> Location {
    let (path, hash) = parts(target.unwrap_or_default());
    let fallback = find(sections, GENERAL).or_else(|| Some(sections.first()?.id.clone())).unwrap_or_else(|| GENERAL.into());
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    // `/settings/<id>`; anything else is a name the app passes, such as "Scheduled tasks".
    let name = if segments.first().is_some_and(|first| key(first) == "settings") { segments[1..].join("/") } else { decoded(path) };
    let renamed = || RENAMED.iter().find(|(from, _)| *from == key(&name)).and_then(|(_, to)| find(sections, to));
    let direct = if name.is_empty() { Some(fallback.clone()) } else { find(sections, &name).or_else(renamed) };

    let row = rows.iter().find(|row| !hash.is_empty() && (row.id == hash || row.target.as_deref() == Some(&hash)));
    // A row that moved to another section takes an old link with it. About was a row once.
    let moved = row.and_then(|row| find(sections, &row.section)).or_else(|| if hash == "about" { find(sections, "about") } else { None });
    // A row another view draws has no anchor of its own: the link lands on the one that holds it.
    let anchor: SharedString = row.filter(|row| row.id == hash).map_or_else(|| hash.clone().into(), |row| row.anchor().clone());
    match (direct, moved) {
        (Some(direct), moved) => Location { section: moved.unwrap_or(direct), hash: anchor },
        // An unknown path keeps only an anchor that names a row.
        (None, Some(moved)) => Location { section: moved, hash: anchor },
        (None, None) => Location { section: fallback, hash: SharedString::default() },
    }
}

#[cfg(test)]
mod tests {
    use super::super::sections::{built_in, merge, own, rows};
    use super::*;

    fn at(target: &str) -> (String, String) {
        let sections = built_in(true);
        among(target, &sections)
    }

    fn among(target: &str, sections: &[Section]) -> (String, String) {
        let found = resolve(Some(target), sections, &rows(sections));
        (found.section.to_string(), found.hash.to_string())
    }

    fn place(section: &str, hash: &str) -> (String, String) {
        (section.into(), hash.into())
    }

    #[test]
    fn settings_open_on_general_and_a_section_by_its_path_or_name() {
        for target in ["", "/settings", "/settings/", "settings", "#/settings"] {
            assert_eq!(at(target), place("general", ""), "{target}");
        }
        assert_eq!(resolve(None, &built_in(true), &[]).section, "general");
        for (target, section, hash) in [
            ("/settings#language", "general", "language"),
            ("/settings/labs", "labs", ""),
            ("#/settings/about/", "about", ""),
            ("/Settings/Scheduled-Tasks", "scheduled-tasks", ""),
            ("/settings/tools?project=%2Frepo#mcp", "tools", "mcp"),
            ("Appearance", "appearance", ""),
            ("Environments", "connections", ""),
            ("Environment", "environment", ""),
            ("Scheduled tasks", "scheduled-tasks", ""),
            ("MCP servers", "mcp-servers", ""),
            ("Project scripts", "projects", ""),
            ("Worktree", "worktrees", ""),
            ("Source control", "source-control", ""),
        ] {
            assert_eq!(at(target), place(section, hash), "{target}");
        }
    }

    #[test]
    fn renamed_paths_lead_on_and_an_unknown_one_goes_to_general() {
        for (target, section, hash) in [
            ("/settings/beta", "labs", ""),
            ("/settings/beta#broadcast-mode", "labs", "broadcast-mode"),
            ("/settings/storage", "diagnostics", ""),
            ("/settings/maintenance", "diagnostics", ""),
            ("/settings/worktree", "worktrees", ""),
            ("/settings/integrations", "general", ""),
            ("/settings/open-source-licenses", "open-source-licenses", ""),
            ("/settings/nowhere", "general", ""),
            ("/settings/nowhere#nothing", "general", ""),
            ("../../etc/passwd", "general", ""),
        ] {
            assert_eq!(at(target), place(section, hash), "{target}");
        }
        // Browser has the page integrations became.
        assert_eq!(among("/settings/integrations", &merge(built_in(true), own(true, false))), place("browser", ""));
    }

    #[test]
    fn an_old_links_anchor_finds_the_page_its_row_moved_to() {
        for (target, section, hash) in [
            ("/settings/labs#bots", "bots", "bots"),
            ("/settings/general#broadcast-mode", "labs", "broadcast-mode"),
            ("/settings/nowhere#time-format", "general", "time-format"),
            ("/settings/general#unpin-confirmation", "general", "confirmations"),
            ("/settings/labs#thread-groups", "labs", "sidebar-labs"),
            ("/settings/nowhere#terminal-close-confirmation", "general", "terminal-close-confirmation"),
            ("/settings/general#color-scheme", "appearance", "settings-page-appearance"),
            ("/settings/nowhere#snooze-options", "threads", "settings-page-threads"),
            ("/settings/connections#authorized-clients", "access", "settings-page-access"),
            ("/settings/general#cli-command", "about", "cli-command"),
            ("/settings/access#linked-environments", "connections", "linked-environments"),
            ("#/settings/nowhere#word-wrap", "appearance", "word-wrap"),
            ("/settings/general#side-thread-open-target", "chat", "side-thread-open-target"),
        ] {
            assert_eq!(at(target), place(section, hash), "{target}");
        }
        for name in ["Sharing & access", "Client access", "/settings/client-access", "#/settings/clients"] {
            assert_eq!(at(name), place("access", ""), "{name}");
        }
    }

    #[test]
    fn the_windows_own_sections_have_their_rows() {
        let sections = merge(built_in(true), own(true, false));
        for (target, section, hash) in [
            ("/settings/storage", "diagnostics", ""),
            ("Processes and traces", "diagnostics-details", ""),
            ("/settings/maintenance#triage", "diagnostics", "triage"),
            ("/settings/diagnostics#telemetry-export", "diagnostics-details", "telemetry-export"),
            ("Background activity", "background", ""),
            ("/settings/general#keep-awake-while-agents-work", "background", "keep-awake-while-agents-work"),
            // A row that shows under Custom alone lands on the profile's.
            ("/settings/background#git-fetch-interval", "background", "background-activity"),
            ("Keyboard shortcuts", "keybindings", ""),
        ] {
            assert_eq!(among(target, &sections), place(section, hash), "{target}");
        }
    }
}
