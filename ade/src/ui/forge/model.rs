//! What the pages of pull requests and issues, Git actions and linked items work out without asking the host: filters,
//! groups, saved views, the Shift-drag selection, which Git actions a checkout offers, how a link or an artifact may
//! open, and what a watch says (`forge-model.ts`).

use ade_host::forge::{ForgeCheck, ForgeGitStatus, ForgeLineComment, ForgeLink, ForgeRow, ForgeSettings, ForgeView, ForgeWatchState};

use crate::ui::kit::diff_review::{DiffComment, Side};
use crate::ui::nav::Forge;

/// Empty strings filter nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    /// `open`, `closed`, `merged` or `all`, for the host.
    pub state: String,
    pub text: String,
    pub group: String,
    pub author: String,
    pub assignee: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    #[default]
    Review,
    Author,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sorting {
    #[default]
    Updated,
    Number,
    Title,
}

impl Grouping {
    pub fn id(self) -> &'static str {
        match self {
            Grouping::Review => "review",
            Grouping::Author => "author",
            Grouping::None => "none",
        }
    }

    pub fn of(id: &str) -> Option<Grouping> {
        [Grouping::Review, Grouping::Author, Grouping::None].into_iter().find(|each| each.id() == id)
    }
}

impl Sorting {
    pub fn id(self) -> &'static str {
        match self {
            Sorting::Updated => "updated",
            Sorting::Number => "number",
            Sorting::Title => "title",
        }
    }

    pub fn of(id: &str) -> Option<Sorting> {
        [Sorting::Updated, Sorting::Number, Sorting::Title].into_iter().find(|each| each.id() == id)
    }
}

/// The kind's name in the host's calls and in saved views.
pub fn kind_id(kind: Forge) -> &'static str {
    match kind {
        Forge::PullRequests => "pull_requests",
        Forge::Issues => "issues",
    }
}

/// The list groups in T3 Code's order; closed and merged ones show when the state filter asks for them.
pub const GROUPS: [&str; 6] = ["Changes requested", "Waiting for review", "Approved", "Draft", "Merged", "Closed"];

fn holds(list: &[String], value: &str) -> bool {
    list.iter().any(|each| each == value)
}

pub fn filter_rows<'a>(rows: &'a [ForgeRow], filter: &Filter) -> Vec<&'a ForgeRow> {
    let text = filter.text.trim().to_lowercase();
    let any = |wanted: &str, has: bool| wanted.is_empty() || has;
    rows.iter()
        .filter(|row| {
            format!("#{} {} {}", row.number, row.title, row.author).to_lowercase().contains(&text)
                && any(&filter.group, row.group == filter.group)
                && any(&filter.author, row.author == filter.author)
                && any(&filter.assignee, holds(&row.assignees, &filter.assignee))
                && any(&filter.label, holds(&row.labels, &filter.label))
        })
        .collect()
}

pub fn sort_rows(rows: &mut [&ForgeRow], sort: Sorting) {
    match sort {
        Sorting::Title => rows.sort_by_cached_key(|row| (row.title.to_lowercase(), row.title.clone())),
        Sorting::Number => rows.sort_by_key(|row| std::cmp::Reverse(row.number)),
        Sorting::Updated => rows.sort_by(|a, b| b.updated.cmp(&a.updated)),
    }
}

/// Rows without a group, issues, come back as one unnamed group.
pub fn group_rows<'a>(rows: Vec<&'a ForgeRow>, by: Grouping) -> Vec<(String, Vec<&'a ForgeRow>)> {
    if by == Grouping::None || rows.iter().all(|row| row.group.is_empty()) {
        return vec![(String::new(), rows)];
    }
    let of = |row: &'a ForgeRow| if by == Grouping::Review { row.group.as_str() } else { row.author.as_str() };
    let mut names: Vec<&str> = if by == Grouping::Review { GROUPS.to_vec() } else { rows.iter().map(|row| of(row)).collect() };
    if by == Grouping::Author {
        names.sort_unstable();
        names.dedup();
    }
    names.into_iter().map(|name| (name.to_string(), rows.iter().copied().filter(|row| of(row) == name).collect::<Vec<_>>())).filter(|(_, rows)| !rows.is_empty()).collect()
}

/// The rows a Shift-drag covers, from the row it began on to the row it is over, in the list's order.
pub fn drag_selection(order: &[u64], from: u64, to: u64) -> Vec<u64> {
    let at = |number| order.iter().position(|each| *each == number);
    match (at(from), at(to)) {
        (Some(start), Some(end)) => order[start.min(end)..=start.max(end)].to_vec(),
        _ => Vec::new(),
    }
}

pub fn view_of(name: &str, kind: Forge, filter: &Filter, group: Grouping, sort: Sorting) -> ForgeView {
    let pulls = kind == Forge::PullRequests;
    let only = |here: bool, value: &str| if here { value.to_string() } else { String::new() };
    ForgeView {
        name: name.trim().into(),
        kind: kind_id(kind).into(),
        state: if filter.state.is_empty() { "open".into() } else { filter.state.clone() },
        search: filter.text.clone(),
        author: filter.author.clone(),
        assignee: only(!pulls, &filter.assignee),
        label: filter.label.clone(),
        group: only(pulls, &filter.group),
        grouping: if pulls { group } else { Grouping::Review }.id().into(),
        sort: sort.id().into(),
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Restored {
    pub author: String,
    pub assignee: String,
    pub label: String,
    pub group: String,
    pub grouping: Grouping,
    pub sort: Sorting,
    /// The filters the list cannot offer, by their names.
    pub dropped: Vec<&'static str>,
}

/// Restores only the filters the list can offer. Older views used one field for grouping and the review filter, whose
/// values are disjoint.
pub fn restore_view(view: &ForgeView, rows: &[ForgeRow]) -> Restored {
    let mut dropped = Vec::new();
    let mut keep = |name: &'static str, value: &str, valid: bool| {
        if value.is_empty() || valid {
            return value.to_string();
        }
        dropped.push(name);
        String::new()
    };
    let legacy = view.grouping.is_empty() && Grouping::of(&view.group).is_some();
    let grouping = if legacy { &view.group } else { &view.grouping };
    let author = keep("author", &view.author, rows.iter().any(|row| row.author == view.author));
    let assignee = keep("assignee", &view.assignee, rows.iter().any(|row| holds(&row.assignees, &view.assignee)));
    let label = keep("label", &view.label, rows.iter().any(|row| holds(&row.labels, &view.label)));
    let group = keep("review status", if legacy { "" } else { &view.group }, view.kind == "pull_requests" && GROUPS.contains(&view.group.as_str()));
    let grouping = Grouping::of(&keep("grouping", grouping, Grouping::of(grouping).is_some())).unwrap_or_default();
    let sort = Sorting::of(&keep("sorting", &view.sort, Sorting::of(&view.sort).is_some())).unwrap_or_default();
    Restored { author, assignee, label, group, grouping, sort, dropped }
}

/// What the host says of a watch that has only begun. The row already says "Watching", so there is no more to add.
pub const WATCHING: &str = "Watching.";

/// The key a watch is told apart by: the session it wakes and the pull request it reads.
pub fn watch_key(session: &str, number: u64) -> String {
    format!("{session}#{number}")
}

/// What a watch says beside its button: what it last did, or why it waits, while it runs; why it ended after it did.
/// Empty when there is nothing to add.
pub fn watch_note(state: Option<&ForgeWatchState>, ended: Option<&str>) -> String {
    match (state, ended) {
        (Some(state), _) if state.watching => {
            if state.status == WATCHING {
                String::new()
            } else {
                state.status.clone()
            }
        }
        (_, Some(ended)) if !ended.is_empty() => format!("The watch ended: {ended}"),
        _ => String::new(),
    }
}

/// What to show when a watch did not start: the host's reason, only for a start.
pub fn not_started(on: bool, result: &ForgeWatchState) -> String {
    if on && !result.watching { result.status.clone() } else { String::new() }
}

/// Whether a link someone else wrote opens: a custom scheme or a file URL opened on a click can run code.
pub fn is_web(url: &str) -> bool {
    ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme))
}

/// A click on a pull request link opens it in the app when the setting says so; with Cmd or Ctrl, in the browser.
pub fn opens_in_app(modifiers: &gpui_kit::Modifiers, settings: &ForgeSettings) -> bool {
    settings.pr_links_open_in_app && !modifiers.platform && !modifiers.control
}

/// The pull request or issue a pasted URL or `#number` names.
pub fn parse_item_url(text: &str) -> Option<(Forge, u64)> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some((Forge::PullRequests, digits.parse().ok()?));
    }
    if !is_web(text) {
        return None;
    }
    let path = text.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').collect();
    parts.windows(2).enumerate().find_map(|(at, pair)| {
        let kind = match pair[0] {
            "pull" | "pulls" | "pull-requests" | "merge_requests" | "pullrequest" => Forge::PullRequests,
            "issues" => Forge::Issues,
            "edit" if at > 0 && parts[at - 1] == "_workitems" => Forge::Issues,
            _ => return None,
        };
        // The first part is the scheme: a name before it is no folder of the page.
        (at > 0 && !pair[1].is_empty() && pair[1].bytes().all(|byte| byte.is_ascii_digit())).then(|| Some((kind, pair[1].parse().ok()?)))?
    })
}

pub fn checks_summary(checks: &[ForgeCheck]) -> String {
    let count = |outcome: &str| checks.iter().filter(|check| check.outcome == outcome).count();
    let (passed, failed) = (count("passed"), count("failed"));
    format!("Checks: {passed} passed, {failed} failed, {} running", checks.len() - passed - failed)
}

/// The review's line comments from the comments drafted on the diff; the guide's notes and empty drafts stay out.
pub fn line_comments(drafts: &[DiffComment]) -> Vec<ForgeLineComment> {
    drafts
        .iter()
        .filter(|draft| !draft.id.starts_with("guide-") && !draft.text.trim().is_empty())
        .map(|draft| {
            let at = &draft.target;
            ForgeLineComment {
                path: at.path.clone(),
                line: at.lines.end as u32,
                // A range that starts on the other side has no number on this one.
                start_line: (at.lines.start < at.lines.end && at.start_side == at.side).then_some(at.lines.start as u32),
                side: if at.side == Side::Old { "old" } else { "new" }.into(),
                body: draft.text.trim().into(),
            }
        })
        .collect()
}

const ARTIFACT_POLICY: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; worker-src 'none'; form-action 'none'; base-uri 'none'";

/// The page an HTML artifact shows in: its source as text, or a preview in a frame that may run its scripts but has no
/// origin, no network and no way to navigate the app. The policy is T3 Code's.
pub fn artifact_document(html: &str, preview: bool) -> String {
    let escaped = html.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let content = if preview {
        format!(r#"<iframe sandbox="allow-scripts" referrerpolicy="no-referrer" srcdoc="{escaped}" style="display:block;width:100%;height:100dvh;border:0"></iframe>"#)
    } else {
        format!(r#"<pre style="margin:12px;font:13px/1.5 monospace">{escaped}</pre>"#)
    };
    format!(
        r#"<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="{ARTIFACT_POLICY}"><meta name="viewport" content="width=device-width, initial-scale=1"><body style="margin:0">{content}"#
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Offer {
    Init,
    Commit,
    CommitPush,
    CommitBranch,
    CreateBranch,
    Push,
    Pull,
    Publish,
    CreatePr,
    Cancel,
}

impl Offer {
    pub fn label(self) -> &'static str {
        match self {
            Offer::Init => "Initialize Git",
            Offer::Commit => "Commit",
            Offer::CommitPush => "Commit & push",
            Offer::CommitBranch => "Commit on new branch",
            Offer::CreateBranch => "Create branch",
            Offer::Push => "Push",
            Offer::Pull => "Pull",
            Offer::Publish => "Publish repository...",
            Offer::CreatePr => "Create PR",
            Offer::Cancel => "Cancel",
        }
    }
}

/// What the Git actions row offers for a checkout with `picked` files chosen, the likeliest first in `primary`, and why
/// push and pull request are held back.
#[derive(Debug, PartialEq)]
pub struct Offers {
    pub primary: Offer,
    pub actions: Vec<Offer>,
    pub blocked: &'static str,
}

pub fn git_offers(status: &ForgeGitStatus, picked: usize) -> Offers {
    use Offer::*;
    let offers = |primary, actions: &[Offer]| Offers { primary, actions: actions.to_vec(), blocked: "" };
    if !status.repo {
        return offers(Init, &[Init]);
    }
    if status.pushing {
        return offers(Cancel, &[Cancel]);
    }
    let changed = !status.files.is_empty() && picked > 0;
    if status.detached {
        let offered = if changed { offers(Commit, &[Commit, CommitBranch, CreateBranch]) } else { offers(CreateBranch, &[CreateBranch]) };
        return Offers { blocked: "HEAD is detached: create a branch to push or open a pull request.", ..offered };
    }
    if status.remote.is_empty() {
        return if changed { offers(Commit, &[Commit, Publish]) } else { offers(Publish, &[Publish]) };
    }
    if changed {
        return offers(Commit, if status.on_default { &[Commit, CommitPush, CommitBranch, Pull] } else { &[Commit, CommitPush, CreatePr, Pull] });
    }
    if status.upstream.is_empty() || status.ahead > 0 {
        return offers(Push, if status.on_default { &[Push, Pull] } else { &[Push, CreatePr, Pull] });
    }
    if status.on_default { offers(Pull, &[Pull]) } else { offers(CreatePr, &[CreatePr, Pull]) }
}

/// The line under the Git buttons: the branch, how far it is from its upstream, and how much has changed.
pub fn git_summary(status: &ForgeGitStatus) -> String {
    if !status.repo {
        return "This folder is not a Git repository.".into();
    }
    let mut parts = vec![if status.detached { format!("Detached at {}", status.head.chars().take(7).collect::<String>()) } else { status.branch.clone() }];
    if status.ahead > 0 {
        parts.push(format!("{} ahead", status.ahead));
    }
    if status.behind > 0 {
        parts.push(format!("{} behind", status.behind));
    }
    if !status.files.is_empty() {
        parts.push(crate::ui::kit::diff_review::plural(status.files.len(), "changed file"));
    }
    if status.remote.is_empty() {
        parts.push("no remote".into());
    } else if status.upstream.is_empty() {
        parts.push("not pushed yet".into());
    }
    parts.retain(|part| !part.is_empty());
    parts.join(" · ")
}

/// `OPEN` as a word: "Open".
pub fn state_word(state: &str) -> String {
    let mut letters = state.chars();
    letters.next().map_or_else(String::new, |first| format!("{first}{}", letters.as_str().to_lowercase()))
}

/// What a link's row says after its number and title: the state, the checks and the watch.
pub fn link_facts(link: &ForgeLink) -> String {
    let watching = if link.watching { "Watching" } else { "" };
    [state_word(&link.state).as_str(), &link.checks, watching].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::ui::kit::diff_review::{Author, Lines, Target};

    #[test]
    fn only_web_links_open_and_a_pasted_url_names_its_item() {
        assert!(is_web("https://github.com/me/api"));
        assert!(!is_web("file:///Applications/Calculator.app") && !is_web("javascript:alert(1)"));
        let pull = |number| Some((Forge::PullRequests, number));
        assert_eq!(parse_item_url("https://github.com/me/api/pull/7/files"), pull(7));
        assert_eq!(parse_item_url("https://gitlab.com/group/sub/api/-/merge_requests/12"), pull(12));
        assert_eq!(parse_item_url("https://github.com/me/api/issues/3"), Some((Forge::Issues, 3)));
        assert_eq!(parse_item_url("https://bitbucket.org/team/api/pull-requests/8"), pull(8));
        assert_eq!(parse_item_url("https://dev.azure.com/org/project/_workitems/edit/9"), Some((Forge::Issues, 9)));
        assert_eq!(parse_item_url("https://github.com/me/api/pull/7#discussion"), pull(7));
        assert_eq!(parse_item_url("#41"), pull(41));
        assert_eq!(parse_item_url("https://example.com/"), None);
        assert_eq!(parse_item_url("github.com/me/api/pull/7"), None);
    }

    pub fn comment(id: &str, text: &str) -> DiffComment {
        DiffComment {
            id: id.into(),
            target: Target { path: "src/a.rs".into(), side: Side::Old, start_side: Side::Old, lines: Lines { start: 2, end: 4 }, excerpt: String::new() },
            text: text.into(),
            created_at: 0,
            author: Author { name: "You".into(), image: None },
            read_only: false,
        }
    }

    #[test]
    fn an_artifact_previews_in_a_sandbox_that_reaches_no_network() {
        let html = r#"<script>fetch("https://evil.example")</script>"#;
        let preview = artifact_document(html, true);
        assert!(preview.contains(r#"sandbox="allow-scripts""#) && preview.contains("default-src 'none'"));
        assert!(!preview.contains("allow-same-origin") && !preview.contains("<script>"));
        assert!(artifact_document(html, false).contains("&lt;script>"));
    }
}
