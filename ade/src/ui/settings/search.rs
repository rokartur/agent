//! The search over the settings: which rows a query finds and in what order.
//! Adapted from T3 Code, apps/web/src/components/settings/settingsSearch.ts and packages/shared/src/searchRanking.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::SharedString;
use icu_normalizer::DecomposingNormalizerBorrowed;

/// One row the search can land on.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The row's anchor, unless `target` names another one to show.
    pub id: SharedString,
    /// The English title; shown in the active language.
    pub title: SharedString,
    pub section: SharedString,
    pub target: Option<SharedString>,
    /// Words that find the row though its title does not carry them.
    pub terms: Vec<SharedString>,
    /// Sorts after every other result, whatever its rank.
    pub secondary: bool,
}

impl Row {
    pub fn anchor(&self) -> &SharedString {
        self.target.as_ref().unwrap_or(&self.id)
    }
}

/// Marks that are an accent or how a letter is shown, not the vowel signs that tell words apart.
fn accent(char: char) -> bool {
    matches!(char,
        '\u{300}'..='\u{36f}' | '\u{483}'..='\u{487}' | '\u{591}'..='\u{5af}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{6d6}'..='\u{6ed}'
        | '\u{93c}' | '\u{94d}' | '\u{e47}'..='\u{e4c}' | '\u{e4e}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{3099}' | '\u{309a}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{fe20}'..='\u{fe2f}')
}

/// Accents dropped, lower case, spaces collapsed: for matching names as typed.
pub fn normalize(value: &str) -> String {
    let plain = if value.is_ascii() {
        value.to_ascii_lowercase()
    } else {
        let apart = DecomposingNormalizerBorrowed::new_nfkd().normalize(value);
        apart.chars().filter(|char| !accent(*char)).collect::<String>().to_lowercase().replace('ς', "σ")
    };
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn title_rank(title: &str, query: &str, words: &[&str]) -> u8 {
    if title == query {
        5
    } else if title.starts_with(query) {
        4
    } else if title.contains(query) {
        3
    } else if words.iter().all(|word| title.contains(word)) {
        2
    } else {
        0
    }
}

/// The rows `query` finds. Every word of it is in the row's title, its section's name or its search words, in English or
/// in the active language; a match in the title comes first. `label` is a section's English name.
pub fn search<'a>(query: &str, rows: &'a [Row], label: impl Fn(&str) -> SharedString, translate: impl Fn(&str) -> SharedString) -> Vec<&'a Row> {
    let query = normalize(query);
    let words: Vec<&str> = query.split(' ').filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(&Row, u8)> = rows
        .iter()
        .filter_map(|row| {
            let (title, shown) = (normalize(&row.title), normalize(&translate(&row.title)));
            let section = label(&row.section);
            let mut fields = vec![title.clone(), normalize(&section), shown.clone(), normalize(&translate(&section))];
            for term in &row.terms {
                fields.extend([normalize(term), normalize(&translate(term))]);
            }
            if !words.iter().all(|word| fields.iter().any(|field| field.contains(word))) {
                return None;
            }
            let whole = u8::from(fields.iter().any(|field| field.contains(&query)));
            Some((row, title_rank(&title, &query, &words).max(title_rank(&shown, &query, &words)).max(whole)))
        })
        .collect();
    // Stable, so rows of one rank keep the order of the page.
    found.sort_by_key(|(row, rank)| (row.secondary, std::cmp::Reverse(*rank)));
    found.into_iter().map(|(row, _)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::super::sections::tests::{field, view};
    use super::super::sections::{Section, built_in, field_anchor, generated_rows, label, merge, own, rows};
    use super::*;

    fn sections() -> Vec<Section> {
        built_in(true)
    }

    fn ids(query: &str, rows: &[Row], sections: &[Section], translate: impl Fn(&str) -> SharedString) -> Vec<String> {
        search(query, rows, |id| label(sections, id), translate).into_iter().map(|row| row.id.to_string()).collect()
    }

    fn english(query: &str) -> Vec<String> {
        let sections = sections();
        ids(query, &rows(&sections), &sections, |source| source.to_string().into())
    }

    fn polish(source: &str) -> SharedString {
        match source {
            "Language" => "Język",
            "Time format" => "Format czasu",
            "Broadcast mode" => "Tryb transmisji",
            "Labs" => "Laboratorium",
            "General" => "Ogólne",
            other => return other.to_string().into(),
        }
        .into()
    }

    #[test]
    fn a_title_ranks_exact_then_prefix_then_inside_ahead_of_the_search_words() {
        assert!(english("").is_empty() && english("   ").is_empty());
        for (query, first) in [
            ("language", "language"),
            ("lang", "language"),
            ("format", "time-format"),
            ("time format", "time-format"),
            ("terminal close", "terminal-close-confirmation"),
            ("cli command", "cli-command"),
            ("agent cli", "agent-cli-update"),
            ("client access", "network-access"),
            ("linked environments", "linked-environments"),
            ("word wrap", "word-wrap"),
            ("last message", "open-threads-at-last-user-message"),
            ("response streaming", "response-streaming"),
        ] {
            assert_eq!(english(query)[0], first, "{query}");
        }
        for (query, among) in [
            ("clock", "time-format"),
            ("format time", "time-format"),
            ("privacy", "broadcast-mode"),
            ("sidebar links", "navigation-entries"),
            ("licenses", "open-source-licenses"),
            ("pairing code", "linked-environments"),
            ("live", "response-streaming"),
        ] {
            assert!(english(query).iter().any(|id| id == among), "{query}");
        }
        assert!(english("time nonsense").is_empty() && english("t3 connect").is_empty());
    }

    #[test]
    fn t3_codes_words_find_the_rows_here_too() {
        for (query, only) in [
            ("tonight", "snooze-options"),
            ("deutsch", "language"),
            ("polski", "language"),
            ("squash", "pull-request-merge-method"),
            ("xcode", "device-platform-support"),
            ("inbox shelf", "working-shelf"),
            ("shell console", "terminal-close-confirmation"),
            ("shell path", "cli-command"),
            ("qr code", "authorized-clients"),
            ("codex html", "tool-permissions"),
            ("revoke", "authorized-clients"),
            ("interfaces", "network-access"),
            ("vps", "linked-environments"),
            ("peer handoff", "linked-environments"),
            ("latex", "math-rendering"),
            ("equations", "math-rendering"),
            ("long lines", "word-wrap"),
            ("scroll position", "open-threads-at-last-user-message"),
            ("buffered", "response-streaming"),
            ("open subagents and side chats in", "side-thread-open-target"),
        ] {
            assert_eq!(english(query), [only], "{query}");
        }
        for query in ["Thread pop-out windows", "popout", "pop out", "detach thread", "floating window"] {
            assert_eq!(english(query)[0], "thread-popout-windows", "{query}");
        }
        for query in ["side chat", "subagents", "middle click", "side panel main view", "chat"] {
            assert!(english(query).iter().any(|id| id == "side-thread-open-target"), "{query}");
        }
        let confirmations: Vec<String> = english("confirmations").into_iter().filter(|id| id.ends_with("-confirmation")).collect();
        assert_eq!(confirmations, ["unpin-confirmation", "archive-confirmation", "delete-confirmation", "quit-confirmation", "terminal-close-confirmation"]);
    }

    #[test]
    fn a_sections_name_finds_the_settings_on_it() {
        let (sections, all) = (sections(), rows(&sections()));
        let labs = search("labs", &all, |id| label(&sections, id), |source| source.to_string().into());
        assert!(labs.iter().any(|row| row.id == "broadcast-mode"));
        // ElevenLabs, a voice that reads aloud, has the word in its name.
        assert_eq!(labs.iter().filter(|row| row.section != "labs").map(|row| row.id.as_ref()).collect::<Vec<_>>(), ["read-aloud"]);
    }

    #[test]
    fn the_active_language_finds_a_setting_and_english_still_does() {
        let (sections, all) = (sections(), rows(&sections()));
        for query in ["język", "jezyk", "language"] {
            assert_eq!(ids(query, &all, &sections, polish)[0], "language", "{query}");
        }
        assert!(ids("laboratorium", &all, &sections, polish).iter().any(|id| id == "broadcast-mode"));
        assert!(english("język").is_empty());
        assert_eq!(normalize("  Język   INTERFEJSU "), "jezyk interfejsu");
        assert_eq!(normalize("Português (Brasil)"), "portugues (brasil)");
    }

    #[test]
    fn rows_another_view_draws_share_the_anchor_they_sit_in() {
        let all = rows(&sections());
        let held = |target: &str| all.iter().filter(|row| row.target.as_deref() == Some(target)).map(|row| row.id.to_string()).collect::<Vec<_>>();
        assert_eq!(held("confirmations"), ["unpin-confirmation", "archive-confirmation", "delete-confirmation"]);
        assert_eq!(held("sidebar-labs"), ["boring-sidebar", "boring-sidebar-multiline", "thread-groups", "thread-group-tint"]);
        assert_eq!(held("workflows"), ["workflows-beta", "workflow-skipped-runs"]);
        assert_eq!(held("settings-page-access"), ["network-access", "authorized-clients"]);
        assert_eq!(held("settings-page-about"), ["app-version", "update-track", "agent-cli-update"]);
        let names: std::collections::BTreeSet<_> = all.iter().map(|row| &row.id).collect();
        assert_eq!(names.len(), all.len());
        assert!(all.iter().all(|row| sections().iter().any(|section| section.id == row.section)));
    }

    #[test]
    fn every_key_of_the_schema_is_found_and_lands_on_its_page() {
        let sections = sections();
        let view = view(&[
            (
                "General",
                vec![
                    field(&["hibernate_minutes"], "Hibernate minutes", 120.into()),
                    field(&["hidden_projects"], "Hidden projects", serde_json::json!([])),
                    field(&["keep_awake"], "Keep awake", false.into()),
                ],
            ),
            ("Worktree", vec![field(&["worktree", "branchPrefix"], "Branch prefix", "".into())]),
            ("Sidebar card", vec![field(&["sidebar_card", "style"], "Style", "".into())]),
        ]);
        let generated = generated_rows(Some(&view), &sections);
        let places: Vec<(String, String)> = generated.iter().map(|row| (row.id.to_string(), row.section.to_string())).collect();
        let anchor = |path: &[&str]| field_anchor(&path.iter().map(|part| part.to_string()).collect::<Vec<_>>());
        assert_eq!(
            places,
            [(&["hibernate_minutes"][..], "general"), (&["hidden_projects"], "general"), (&["worktree", "branchPrefix"], "worktrees"), (&["sidebar_card", "style"], "sidebar-card")]
                .map(|(path, section)| (anchor(path), section.to_string()))
        );
        let all: Vec<Row> = rows(&sections).into_iter().chain(generated).collect();
        let found = |query: &str| ids(query, &all, &sections, |source| source.to_string().into());
        assert_eq!(found("hibernate"), [anchor(&["hibernate_minutes"])]);
        assert_eq!(found("hibernate_minutes"), [anchor(&["hibernate_minutes"])]);
        assert_eq!(found("branch prefix")[0], anchor(&["worktree", "branchPrefix"]));

        // Background activity draws `keep_awake` itself.
        let page = merge(sections, own(true, false));
        let all: Vec<Row> = rows(&page).into_iter().chain(generated_rows(Some(&view), &page)).collect();
        assert_eq!(ids("keep awake", &all, &page, |source| source.to_string().into()), ["keep-awake-while-agents-work"]);
        assert_eq!(ids("resume", &all, &page, |source| source.to_string().into()), ["auto-resume-limited-threads", "continue-threads-after-server-update"]);
    }

    #[test]
    fn a_secondary_result_sorts_after_the_others() {
        let row = |id: &'static str, title: &'static str, secondary| Row { id: id.into(), title: title.into(), section: "general".into(), target: None, terms: Vec::new(), secondary };
        let list = [row("shortcut", "Language", true), row("row", "Interface language", false)];
        assert_eq!(ids("language", &list, &sections(), |source| source.to_string().into()), ["row", "shortcut"]);
    }
}
