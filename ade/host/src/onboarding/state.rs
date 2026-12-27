//! What the welcome page keeps between launches, in `onboarding.json` in Agent's app folder: when the user finished
//! it, whether they dismissed the star prompt, and which found projects they picked to import. Keys this version does
//! not know are kept as they are.

use serde_json::{Map, Value, json};

/// The file, in the store's root.
pub const FILE: &str = "onboarding.json";
const COMPLETED_AT: &str = "onboarding_completed_at";
const STAR_DISMISSED: &str = "github_star_prompt_dismissed";
const SELECTION: &str = "import_selection";

/// What the window shows at "/".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The welcome page: nothing is set up yet.
    Wizard,
    /// The workspace. `persist` records the welcome page as done, so a store that was never empty never shows it.
    App { persist: bool },
}

/// What the decision rests on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    pub completed: bool,
    /// A test asked for no welcome page (`ADE_ONBOARDING=off`, honoured only under the test harness).
    pub harness_off: bool,
    /// A bench run: its store is temporary and its page is measured.
    pub bench: bool,
    pub projects: usize,
    pub sessions: usize,
}

/// T3 Code's `resolveFirstRunDecision`, for a store with no bootstrap project: an empty store shows the welcome page;
/// one with any project or session opens the workspace and counts as done.
pub fn decide(facts: Facts) -> Decision {
    if facts.completed || facts.harness_off || facts.bench {
        return Decision::App { persist: false };
    }
    if facts.projects == 0 && facts.sessions == 0 {
        return Decision::Wizard;
    }
    Decision::App { persist: true }
}

/// The projects picked to import: `keys` among the `known_keys` the user has seen, or none when they opted out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub known_keys: Vec<String>,
    pub keys: Vec<String>,
    pub opted_out: bool,
}

pub fn completed_at(state: &Map<String, Value>) -> Option<String> {
    state.get(COMPLETED_AT).and_then(Value::as_str).filter(|at| !at.trim().is_empty()).map(str::to_string)
}

pub fn star_dismissed(state: &Map<String, Value>) -> bool {
    state.get(STAR_DISMISSED).and_then(Value::as_bool).unwrap_or(false)
}

pub fn selection(state: &Map<String, Value>) -> Option<Selection> {
    let selection = state.get(SELECTION)?.as_object()?;
    let strings = |key: &str| -> Vec<String> { selection.get(key).and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default() };
    Some(Selection { known_keys: strings("known_keys"), keys: strings("keys"), opted_out: selection.get("opted_out").and_then(Value::as_bool).unwrap_or(false) })
}

/// Records the welcome page as done at `at` (ISO-8601). A time already there stays: the first finish counts.
pub fn complete(state: &mut Map<String, Value>, at: &str) -> bool {
    if completed_at(state).is_some() {
        return false;
    }
    state.insert(COMPLETED_AT.into(), Value::String(at.to_string()));
    true
}

/// Commit the picks and the completion time together. The returned state also
/// seeds the next visit, even when navigation removes the event listener.
pub fn finish(state: &mut Map<String, Value>, at: &str, keep_choices: bool) -> bool {
    let completed = complete(state, at);
    let cleared = !keep_choices && state.remove(SELECTION).is_some();
    completed || cleared
}

pub fn dismiss_star(state: &mut Map<String, Value>) -> bool {
    if star_dismissed(state) {
        return false;
    }
    state.insert(STAR_DISMISSED.into(), Value::Bool(true));
    true
}

/// Keeps the picked projects. A key may appear once in each list.
pub fn save_selection(state: &mut Map<String, Value>, selection: &Selection) -> bool {
    let unique = |keys: &[String]| {
        let mut seen = std::collections::HashSet::new();
        keys.iter().filter(|key| seen.insert(key.as_str())).cloned().collect::<Vec<_>>()
    };
    let value = json!({"known_keys": unique(&selection.known_keys), "keys": unique(&selection.keys), "opted_out": selection.opted_out});
    if state.get(SELECTION) == Some(&value) {
        return false;
    }
    state.insert(SELECTION.into(), value);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_store_shows_the_welcome_page_and_any_history_opens_the_workspace() {
        assert_eq!(decide(Facts::default()), Decision::Wizard);
        assert_eq!(decide(Facts { projects: 1, ..Facts::default() }), Decision::App { persist: true });
        assert_eq!(decide(Facts { sessions: 1, ..Facts::default() }), Decision::App { persist: true });
        assert_eq!(decide(Facts { completed: true, ..Facts::default() }), Decision::App { persist: false });
        assert_eq!(decide(Facts { harness_off: true, ..Facts::default() }), Decision::App { persist: false }, "a test's empty home writes nothing");
        assert_eq!(decide(Facts { bench: true, ..Facts::default() }), Decision::App { persist: false });
    }

    #[test]
    fn the_file_keeps_the_first_finish_and_keys_it_does_not_know() {
        let mut state: Map<String, Value> = serde_json::from_str(r#"{"later_feature": {"x": 1}}"#).unwrap();
        assert!(complete(&mut state, "2026-12-20T10:00:00.000Z"));
        assert!(!complete(&mut state, "2026-12-21T10:00:00.000Z"));
        assert_eq!(completed_at(&state).as_deref(), Some("2026-12-20T10:00:00.000Z"));
        assert!(dismiss_star(&mut state) && !dismiss_star(&mut state) && star_dismissed(&state));
        let picked = Selection { known_keys: vec!["a".into(), "b".into(), "a".into()], keys: vec!["b".into()], opted_out: false };
        assert!(save_selection(&mut state, &picked));
        assert!(!save_selection(&mut state, &picked), "the same selection writes nothing");
        assert_eq!(selection(&state), Some(Selection { known_keys: vec!["a".into(), "b".into()], keys: vec!["b".into()], opted_out: false }));
        assert_eq!(state["later_feature"], json!({"x": 1}));
    }

    #[test]
    fn finishing_import_clears_the_picks_in_the_first_returned_view_even_after_setup() {
        let mut state = Map::new();
        let picked = Selection { known_keys: vec!["a".into()], keys: vec!["a".into()], opted_out: false };
        assert!(save_selection(&mut state, &picked));
        assert!(finish(&mut state, "first", true));
        assert_eq!(selection(&state), Some(picked), "hidden projects keep interrupted picks");
        assert!(finish(&mut state, "second", false));
        assert_eq!(selection(&state), None);
        assert_eq!(completed_at(&state).as_deref(), Some("first"));
        assert!(!finish(&mut state, "third", false));
    }

    #[test]
    fn values_of_the_wrong_kind_read_as_missing() {
        let state: Map<String, Value> = serde_json::from_str(r#"{"onboarding_completed_at": 5, "github_star_prompt_dismissed": "yes", "import_selection": []}"#).unwrap();
        assert_eq!((completed_at(&state), star_dismissed(&state), selection(&state)), (None, false, None));
    }
}
