//! The entries of the palette and what finds a session (`palette-model.ts`).

use std::rc::Rc;

use ade_host::window::SessionInfo;
use gpui_kit::{App, SharedString, Window};
use serde_json::Value;

use crate::ui::environments::linked::read_sessions;
use crate::ui::keys::Command;

type Do = Rc<dyn Fn(&mut Window, &mut App)>;

/// What choosing an entry does.
#[derive(Clone)]
pub enum Act {
    Command(Command),
    Do(Do),
    /// Opens these in the palette's place.
    List(Vec<Entry>),
}

/// Where a session is: the second line of its row (T3 Code's `ThreadCommandSubtitle.tsx`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub project: String,
    /// The project's own icon.
    pub mark: Option<String>,
    pub scratch: bool,
    /// The computer it runs on.
    pub host: String,
    pub branch: String,
    /// It has a checkout of its own.
    pub worktree: bool,
    pub agent: String,
    /// It is in the chat.
    pub current: bool,
}

/// What stands under a session's name.
#[derive(Clone, Debug, PartialEq)]
pub enum Under {
    Place(Rc<Place>),
    /// The entry's description, such as the line of the text that was found.
    Said,
}

#[derive(Clone)]
pub struct Entry {
    pub id: String,
    pub label: SharedString,
    pub group: SharedString,
    pub description: Option<String>,
    pub keywords: Vec<SharedString>,
    pub shortcut: Option<SharedString>,
    /// Why it cannot be chosen now.
    pub reason: Option<SharedString>,
    pub icon: &'static str,
    pub under: Option<Under>,
    /// How long ago the session was at work.
    pub time: Option<SharedString>,
    pub act: Act,
}

impl Entry {
    pub fn new(id: impl Into<String>, group: impl Into<SharedString>, label: impl Into<SharedString>, act: Act) -> Entry {
        Entry { id: id.into(), label: label.into(), group: group.into(), description: None, keywords: Vec::new(), shortcut: None, reason: None, icon: "command", under: None, time: None, act }
    }

    pub fn does(id: impl Into<String>, group: impl Into<SharedString>, label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Entry {
        Entry::new(id, group, label, Act::Do(Rc::new(act)))
    }

    pub fn keywords(mut self, words: &[&'static str]) -> Entry {
        self.keywords = words.iter().map(|word| SharedString::new_static(word)).collect();
        self
    }

    pub fn description(mut self, line: impl Into<String>) -> Entry {
        self.description = Some(line.into());
        self
    }

    pub fn icon(self, icon: &'static str) -> Entry {
        Entry { icon, ..self }
    }

    pub fn reason(mut self, reason: Option<impl Into<SharedString>>) -> Entry {
        self.reason = reason.map(Into::into);
        self
    }

    /// The entries it opens. Each has its reason while it has one itself.
    pub fn children(&self) -> Vec<Entry> {
        let Act::List(list) = &self.act else { return Vec::new() };
        list.iter().cloned().map(|entry| if self.reason.is_some() { Entry { reason: self.reason.clone(), ..entry } } else { entry }).collect()
    }
}

/// What is looked for: the query, or what stands in its quotes.
pub fn phrase(query: &str) -> &str {
    let text = query.trim();
    text.strip_prefix('"').and_then(|text| text.strip_suffix('"')).map_or(text, str::trim)
}

/// The parts of a session a search reads, of this computer or a linked one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub folder: String,
    pub branch: String,
    pub project: String,
    /// The computer it is on, none for this one.
    pub host: Option<String>,
    pub pull_requests: Vec<String>,
}

impl Summary {
    /// None for a private session or a side conversation, which are not found.
    pub fn of(session: &SessionInfo) -> Option<Summary> {
        (session.private != Some(true) && session.side_parent.is_none()).then(|| Summary {
            id: session.id.clone(),
            title: session.title.clone(),
            folder: session.folder.clone(),
            branch: session.branch.clone().unwrap_or_default(),
            project: session.project.clone(),
            host: session.remote_host.clone(),
            pull_requests: session.pull_requests.clone().unwrap_or_default(),
        })
    }

    /// The sessions a linked computer listed. It sends none it keeps private, and what still says so is left out here.
    pub fn linked(listed: &Value, host: &str) -> Vec<Summary> {
        let of = |id: &str| listed["sessions"].as_array()?.iter().rfind(|session| session["id"] == id);
        let is_set = |value: &Value| value.as_bool().unwrap_or(!matches!(value, Value::Null) && value != "");
        let sessions = read_sessions(listed).into_iter().filter_map(|session| {
            let fields = of(&session.id).filter(|fields| !is_set(&fields["private"]) && !is_set(&fields["side_parent"]))?;
            let text = |name: &str| fields[name].as_str().unwrap_or_default().to_string();
            let numbers = fields["pull_requests"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
            Some(Summary {
                project: text("project"),
                branch: text("branch"),
                host: Some(host.into()),
                pull_requests: numbers.map(str::to_string).collect(),
                id: session.id,
                title: session.title,
                folder: session.folder,
            })
        });
        sessions.collect()
    }

    /// The line under the session's name when `query` finds it by what is listed of it, or by `message`, a line of its
    /// text.
    pub fn answers(&self, query: &str, project: &str, message: Option<&str>) -> Option<String> {
        let needle = phrase(query).to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let numbers: Vec<String> = self.pull_requests.iter().map(|number| format!("PR #{number}")).collect();
        let host = self.host.as_deref().unwrap_or_default();
        let listed = [&self.title, project, &self.project, &self.folder, &self.branch, host];
        let found = listed.into_iter().chain(numbers.iter().map(String::as_str)).any(|field| field.to_lowercase().contains(&needle));
        if !found && message.is_none() {
            return None;
        }
        let place = if project.is_empty() { &self.folder } else { project };
        let message = message.filter(|_| !found).unwrap_or_default();
        let parts = [host, place, &self.branch].into_iter().chain(numbers.iter().map(|number| &number[3..])).chain([message]);
        Some(parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · "))
    }

    pub fn name(&self) -> String {
        [self.title.as_str(), &self.folder, "New session"].into_iter().find(|name| !name.is_empty()).unwrap_or_default().into()
    }
}

/// The group of what an untyped palette offers to do.
pub const ACTIONS: &str = "Actions";
pub const RECENT: &str = "Recent threads";
pub const THREADS: &str = "Threads";
pub const GLOBAL: &str = "Global commands";
pub const PROJECT: &str = "Project actions";
pub const SESSION: &str = "Session actions";

/// The commands that need a project on this computer.
const OF_PROJECT: &[&str] = &[
    "ade::NewLocalSession",
    "ade::QuickOpen",
    "ade::SearchFiles",
    "ade::ShowFiles",
    "ade::ReviewChanges",
    "ade::OpenFavoriteEditor",
    "ade::ShowPullRequests",
    "ade::ShowIssues",
    "ade::PreviousWorktree",
    "ade::BaseBranch",
];
/// The commands that need a session.
const OF_SESSION: &[&str] = &[
    "ade::PickModel",
    "ade::PickEffort",
    "ade::IncreaseEffort",
    "ade::DecreaseEffort",
    "ade::PinThread",
    "ade::ToggleThreadRead",
    "ade::SettleThread",
    "ade::RegenerateTitle",
    "ade::FindInThread",
    "ade::ForkThread",
    "ade::SideChat",
    "ade::ThreadDetails",
    "ade::CiteSelection",
    "ade::NextTurn",
    "ade::PreviousTurn",
    "ade::PopOutTab",
];

pub fn action_group(command: &str) -> &'static str {
    if OF_PROJECT.contains(&command) {
        PROJECT
    } else if OF_SESSION.contains(&command) || command.starts_with("thread::") {
        SESSION
    } else {
        GLOBAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Summary {
        Summary { id: "42".into(), title: "Inventory".into(), folder: "~/store".into(), branch: "cherry-preview".into(), project: "/tmp/peach".into(), host: None, pull_requests: vec!["123".into()] }
    }

    #[test]
    fn a_session_is_found_by_its_pull_request_branch_project_and_quoted_phrase() {
        for term in ["PR #123", "#123", "CHERRY", "peach", "inventory", "\"cherry-preview\""] {
            assert_eq!(base().answers(term, "Store", None).as_deref(), Some("Store · cherry-preview · #123"), "{term}");
        }
        assert_eq!(base().answers("\"Store cherry-preview\"", "Store", None), None);
        assert_eq!(phrase("  \"pear tree\" "), "pear tree");
        assert_eq!(phrase("\""), "\"");
        assert_eq!(base().answers(" ", "Store", Some("message")), None);
    }

    #[test]
    fn a_line_of_its_text_is_shown_only_when_nothing_else_finds_it() {
        assert_eq!(base().answers("pear", "", Some("a pear tree")).as_deref(), Some("~/store · cherry-preview · #123 · a pear tree"));
        assert_eq!(base().answers("inventory", "", Some("an inventory")).as_deref(), Some("~/store · cherry-preview · #123"));
        let remote = Summary { host: Some("Mac".into()), ..base() };
        assert!(remote.answers("mac", "Store", None).unwrap().starts_with("Mac · Store"));
    }

    #[test]
    fn private_sessions_and_side_conversations_are_not_found() {
        let session = crate::ui::navigation::tests::session("a");
        assert!(Summary::of(&session).is_some());
        assert!(Summary::of(&SessionInfo { private: Some(true), ..session.clone() }).is_none());
        assert!(Summary::of(&SessionInfo { side_parent: Some("1".into()), ..session }).is_none());
    }

    #[test]
    fn a_linked_computers_private_sessions_and_side_conversations_are_not_found_either() {
        let listed = serde_json::json!({ "sessions": [
            { "id": "1", "title": "Inventory", "folder": "~/store", "branch": "main", "project": "/tmp/peach", "pull_requests": ["12", "x", 3] },
            { "id": "2", "title": "Confidential", "private": true },
            { "id": "3", "title": "Aside", "side_parent": "1" },
        ] });
        let found = Summary::linked(&listed, "Mac");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].host.as_deref(), found[0].branch.as_str(), found[0].pull_requests.as_slice()), (Some("Mac"), "main", ["12".to_string()].as_slice()));
    }

    #[test]
    fn all_children_have_an_unavailable_parents_reason_and_their_own_once_it_is_available() {
        let act = || Act::Command("ade::Quit".into());
        let list = vec![Entry::new("one", GLOBAL, "One", act()), Entry::new("two", GLOBAL, "Two", act()).reason(Some("Not connected"))];
        let parent = Entry::new("parent", GLOBAL, "Action", Act::List(list)).reason(Some("Open a project first."));
        let reasons = |entry: &Entry| entry.children().into_iter().map(|entry| entry.reason.unwrap_or_default().to_string()).collect::<Vec<_>>();
        assert_eq!(reasons(&parent), ["Open a project first."; 2]);
        assert_eq!(reasons(&Entry { reason: None, ..parent }), ["", "Not connected"]);
    }

    #[test]
    fn a_command_stands_with_what_it_needs() {
        assert_eq!(["ade::QuickOpen", "ade::ForkThread", "thread::ScrollUp", "ade::Quit"].map(action_group), [PROJECT, SESSION, SESSION, GLOBAL]);
    }
}
