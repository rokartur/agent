//! What the keyboard does in the settings' navigation, as decisions the view applies.
//! Adapted from T3 Code, apps/web/src/components/settings/SettingsSidebarNav.tsx and settingsSectionNavigation.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

/// The section the focus moves to from `index` of `count`; none when `key` does not move it.
pub fn focus_target(key: &str, index: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match key {
        "down" => Some((index + 1).min(last)),
        "up" => Some(index.saturating_sub(1)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKey {
    Clear,
    Move(usize),
    Open(usize),
}

/// What `key` does in the search field with `count` results and the one at `active` marked.
pub fn search_key(key: &str, empty: bool, held: bool, count: usize, active: usize) -> Option<SearchKey> {
    match key {
        // A held Escape that already cleared the query must not go on to close the page.
        "escape" => (!empty || held).then_some(SearchKey::Clear),
        _ if count == 0 => None,
        "down" => Some(SearchKey::Move((active + 1) % count)),
        "up" => Some(SearchKey::Move((active + count - 1) % count)),
        "enter" => Some(SearchKey::Open(active)),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscapeStep {
    ClearSearch,
    CollapseSearch,
    Close,
}

/// What Escape does next: it clears a query typed in the navigation, then folds the search a narrow window expanded,
/// then closes Settings. `unfolded` is that a narrow window shows the whole navigation for the search. A popup takes
/// its own Escape before this is asked.
pub fn escape_step(in_navigation: bool, searching: bool, unfolded: bool) -> EscapeStep {
    if in_navigation && searching {
        EscapeStep::ClearSearch
    } else if in_navigation && unfolded {
        EscapeStep::CollapseSearch
    } else {
        EscapeStep::Close
    }
}
