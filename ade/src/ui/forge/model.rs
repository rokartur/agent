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

    /// Whether it asks for a text first, in a form under the buttons.
    pub fn has_form(self) -> bool {
        matches!(self, Offer::Commit | Offer::CommitPush | Offer::CommitBranch | Offer::CreateBranch | Offer::Publish | Offer::CreatePr)
    }

    pub fn commits(self) -> bool {
        matches!(self, Offer::Commit | Offer::CommitPush | Offer::CommitBranch)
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
    use ade_host::forge::{ForgeGitFile, Provider};
    use gpui_kit::Modifiers;

    use super::*;
    use crate::ui::kit::diff_review::{Author, Lines, Target};

    pub fn row(number: u64) -> ForgeRow {
        ForgeRow {
            number,
            title: format!("PR {number}"),
            author: "ann".into(),
            group: "Waiting for review".into(),
            checks: "Passed".into(),
            review: "No review".into(),
            ready: true,
            additions: 1,
            stack: vec![number],
            base: "main".into(),
            state: "OPEN".into(),
            url: format!("https://github.com/me/api/pull/{number}"),
            updated: format!("2026-01-0{number}T00:00:00Z"),
            head: format!("b{number}"),
            ..ForgeRow::default()
        }
    }

    pub fn status() -> ForgeGitStatus {
        ForgeGitStatus {
            repo: true,
            branch: "topic".into(),
            head: "0123456789abcdef".into(),
            default_branch: "main".into(),
            remote: "git@github.com:me/api.git".into(),
            provider: Some(Provider::Github),
            upstream: "origin/topic".into(),
            ..ForgeGitStatus::default()
        }
    }

    pub fn file(path: &str) -> ForgeGitFile {
        ForgeGitFile { path: path.into(), status: " M".into() }
    }

    fn numbers(rows: &[&ForgeRow]) -> Vec<u64> {
        rows.iter().map(|row| row.number).collect()
    }

    fn rows() -> Vec<ForgeRow> {
        vec![
            ForgeRow { author: "bob".into(), labels: vec!["bug".into()], ..row(1) },
            ForgeRow { group: "Approved".into(), title: "Fix crash".into(), ..row(2) },
            ForgeRow { group: "Draft".into(), draft: true, ..row(3) },
        ]
    }

    #[test]
    fn filters_by_text_over_number_title_and_author_and_by_group_author_and_label() {
        let rows = rows();
        let found = |filter: Filter| numbers(&filter_rows(&rows, &filter));
        assert_eq!(found(Filter { text: "#2".into(), ..Filter::default() }), [2]);
        assert_eq!(found(Filter { text: " CRASH ".into(), ..Filter::default() }), [2]);
        assert_eq!(found(Filter { text: "bob".into(), ..Filter::default() }), [1]);
        assert_eq!(found(Filter { group: "Draft".into(), ..Filter::default() }), [3]);
        assert_eq!(found(Filter { author: "ann".into(), ..Filter::default() }), [2, 3]);
        assert_eq!(found(Filter { label: "bug".into(), ..Filter::default() }), [1]);
        assert_eq!(found(Filter::default()), [1, 2, 3]);
    }

    #[test]
    fn groups_by_review_status_in_t3s_order_by_author_or_not_at_all() {
        let rows = rows();
        let names = |by| group_rows(rows.iter().collect(), by).into_iter().map(|(name, rows)| (name, rows.len())).collect::<Vec<_>>();
        assert_eq!(names(Grouping::Review), [("Waiting for review".into(), 1), ("Approved".into(), 1), ("Draft".into(), 1)]);
        assert_eq!(names(Grouping::Author), [("ann".into(), 2), ("bob".into(), 1)]);
        assert_eq!(names(Grouping::None), [(String::new(), 3)]);
        let issue = ForgeRow { group: String::new(), ..row(4) };
        assert_eq!(group_rows(vec![&issue], Grouping::Review), [(String::new(), vec![&issue])]);
    }

    #[test]
    fn sorts_by_last_change_number_or_title() {
        let rows = rows();
        let sorted = |sort| {
            let mut rows: Vec<&ForgeRow> = rows.iter().collect();
            sort_rows(&mut rows, sort);
            numbers(&rows)
        };
        assert_eq!(sorted(Sorting::Updated), [3, 2, 1]);
        assert_eq!(sorted(Sorting::Number), [3, 2, 1]);
        assert_eq!(sorted(Sorting::Title), [2, 1, 3]);
    }

    #[test]
    fn a_shift_drag_picks_the_rows_between_where_it_began_and_where_it_is() {
        let order = [5, 3, 9, 1];
        assert_eq!(drag_selection(&order, 3, 1), [3, 9, 1]);
        assert_eq!(drag_selection(&order, 1, 5), [5, 3, 9, 1]);
        assert_eq!(drag_selection(&order, 9, 9), [9]);
        assert!(drag_selection(&order, 7, 9).is_empty());
    }

    #[test]
    fn a_saved_review_status_and_grouping_survive_together_also_from_views_that_only_grouped() {
        let filter = Filter { group: "Approved".into(), author: "ann".into(), label: "ui".into(), ..Filter::default() };
        let view = view_of("Mine", Forge::PullRequests, &filter, Grouping::Author, Sorting::Number);
        let rows = [ForgeRow { labels: vec!["ui".into()], ..row(1) }];
        let whole = Restored { group: "Approved".into(), grouping: Grouping::Author, author: "ann".into(), label: "ui".into(), sort: Sorting::Number, ..Restored::default() };
        assert_eq!(restore_view(&view, &rows), whole);
        let older = ForgeView { group: "none".into(), grouping: String::new(), ..view };
        assert_eq!(restore_view(&older, &rows), Restored { group: String::new(), grouping: Grouping::None, ..whole });
    }

    #[test]
    fn issues_are_filtered_by_who_they_are_assigned_to_and_a_saved_view_keeps_that() {
        let issues = [ForgeRow { assignees: vec!["bob".into(), "cid".into()], ..row(1) }, row(2)];
        let assigned = |name: &str| Filter { state: "all".into(), assignee: name.into(), ..Filter::default() };
        assert_eq!(numbers(&filter_rows(&issues, &assigned("cid"))), [1]);
        let view = view_of("Bob's", Forge::Issues, &assigned("bob"), Grouping::Review, Sorting::Updated);
        assert_eq!((view.state.as_str(), view.assignee.as_str()), ("all", "bob"));
        assert_eq!(restore_view(&view, &issues), Restored { assignee: "bob".into(), ..Restored::default() });
        assert_eq!(restore_view(&view, &[row(2)]), Restored { dropped: vec!["assignee"], ..Restored::default() });
        assert_eq!(view_of("Mine", Forge::PullRequests, &assigned("bob"), Grouping::Review, Sorting::Updated).assignee, "");
    }

    #[test]
    fn unknown_filter_values_are_reported_without_discarding_the_others() {
        let filter = Filter { author: "ann".into(), label: "old".into(), ..Filter::default() };
        let view = ForgeView { group: "obsolete".into(), ..view_of("Mine", Forge::Issues, &filter, Grouping::Review, Sorting::Title) };
        assert_eq!(restore_view(&view, &[row(1)]), Restored { author: "ann".into(), sort: Sorting::Title, dropped: vec!["label", "review status"], ..Restored::default() });
    }

    #[test]
    fn a_saved_view_keeps_the_filters_under_its_name() {
        let filter = Filter { text: "crash".into(), group: "Approved".into(), author: "ann".into(), ..Filter::default() };
        assert_eq!(
            view_of(" Mine ", Forge::PullRequests, &filter, Grouping::Review, Sorting::Updated),
            ForgeView {
                name: "Mine".into(),
                kind: "pull_requests".into(),
                state: "open".into(),
                search: "crash".into(),
                author: "ann".into(),
                group: "Approved".into(),
                grouping: "review".into(),
                sort: "updated".into(),
                ..ForgeView::default()
            }
        );
    }

    #[test]
    fn a_click_opens_in_the_app_only_when_the_setting_is_on_and_no_key_is_held() {
        let settings = |on| ForgeSettings { pr_links_open_in_app: on, ..ForgeSettings::default() };
        assert!(opens_in_app(&Modifiers::default(), &settings(true)));
        assert!(!opens_in_app(&Modifiers { platform: true, ..Modifiers::default() }, &settings(true)));
        assert!(!opens_in_app(&Modifiers { control: true, ..Modifiers::default() }, &settings(true)));
        assert!(!opens_in_app(&Modifiers::default(), &settings(false)));
    }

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

    #[test]
    fn the_checks_button_counts_each_outcome() {
        let checks: Vec<ForgeCheck> = ["passed", "failed", "running", "passed"].map(|outcome| ForgeCheck { outcome: outcome.into(), ..ForgeCheck::default() }).into();
        assert_eq!(checks_summary(&checks), "Checks: 2 passed, 1 failed, 1 running");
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
    fn drafted_comments_become_line_comments_on_their_last_line_and_side() {
        let sent = line_comments(&[comment("a", " Why? "), comment("guide-0", "Look"), comment("b", " ")]);
        assert_eq!(sent, [ForgeLineComment { path: "src/a.rs".into(), line: 4, start_line: Some(2), side: "old".into(), body: "Why?".into() }]);
        let (mut one, mut across) = (comment("c", "x"), comment("d", "y"));
        one.target.lines.start = 4;
        across.target.start_side = Side::New;
        assert!(line_comments(&[one, across]).iter().all(|comment| comment.start_line.is_none()));
    }

    #[test]
    fn an_artifact_previews_in_a_sandbox_that_reaches_no_network() {
        let html = r#"<script>fetch("https://evil.example")</script>"#;
        let preview = artifact_document(html, true);
        assert!(preview.contains(r#"sandbox="allow-scripts""#) && preview.contains("default-src 'none'"));
        assert!(!preview.contains("allow-same-origin") && !preview.contains("<script>"));
        assert!(artifact_document(html, false).contains("&lt;script>"));
    }

    #[test]
    fn git_actions_follow_the_state_of_the_checkout() {
        use Offer::*;
        let offered = |status: &ForgeGitStatus, picked| {
            let offers = git_offers(status, picked);
            (offers.primary, offers.actions)
        };
        assert_eq!(offered(&ForgeGitStatus::default(), 0), (Init, vec![Init]));
        let changed = ForgeGitStatus { files: vec![file("a")], ..status() };
        assert_eq!(offered(&changed, 1), (Commit, vec![Commit, CommitPush, CreatePr, Pull]));
        assert_eq!(offered(&ForgeGitStatus { ahead: 2, ..status() }, 0).0, Push);
        assert_eq!(offered(&ForgeGitStatus { upstream: String::new(), ..status() }, 0).0, Push);
        assert_eq!(offered(&status(), 0).0, CreatePr);
        assert_eq!(offered(&ForgeGitStatus { pushing: true, ahead: 1, ..status() }, 0), (Cancel, vec![Cancel]));
        let local = ForgeGitStatus { remote: String::new(), upstream: String::new(), ..status() };
        assert_eq!(offered(&local, 0), (Publish, vec![Publish]));
        assert_eq!(offered(&ForgeGitStatus { files: vec![file("a")], ..local }, 1).1, [Commit, Publish]);
        let main = ForgeGitStatus { on_default: true, files: vec![file("a")], ..status() };
        assert_eq!(offered(&main, 1).1, [Commit, CommitPush, CommitBranch, Pull]);
        let detached = git_offers(&ForgeGitStatus { detached: true, branch: String::new(), upstream: String::new(), files: vec![file("a")], ..status() }, 1);
        assert_eq!(detached.actions, [Commit, CommitBranch, CreateBranch]);
        assert_eq!(detached.blocked, "HEAD is detached: create a branch to push or open a pull request.");
    }

    #[test]
    fn the_git_summary_names_the_branch_its_distance_and_what_changed() {
        assert_eq!(git_summary(&status()), "topic");
        assert_eq!(git_summary(&ForgeGitStatus { ahead: 2, behind: 1, files: vec![file("a")], ..status() }), "topic · 2 ahead · 1 behind · 1 changed file");
        assert_eq!(git_summary(&ForgeGitStatus { upstream: String::new(), ..status() }), "topic · not pushed yet");
        assert_eq!(git_summary(&ForgeGitStatus { upstream: String::new(), remote: String::new(), ..status() }), "topic · no remote");
        assert_eq!(git_summary(&ForgeGitStatus { detached: true, branch: String::new(), ..status() }), "Detached at 0123456");
        assert_eq!(git_summary(&ForgeGitStatus::default()), "This folder is not a Git repository.");
    }

    #[test]
    fn a_linked_items_row_says_the_state_the_checks_and_the_watch() {
        let link = ForgeLink { state: "OPEN".into(), checks: "1 failed".into(), watching: true, ..ForgeLink::default() };
        assert_eq!(link_facts(&link), "Open · 1 failed · Watching");
        assert_eq!(link_facts(&ForgeLink { state: "MERGED".into(), ..ForgeLink::default() }), "Merged");
        assert_eq!(link_facts(&ForgeLink::default()), "");
    }

    #[test]
    fn a_watch_says_what_it_did_while_it_runs_and_why_it_ended_after() {
        let state = |watching, status: &str| ForgeWatchState { session: "a".into(), number: 7, watching, status: status.into() };
        assert_eq!(watch_note(Some(&state(true, WATCHING)), None), "");
        assert_eq!(watch_note(Some(&state(true, "A check failed: test.")), Some("The pull request merged.")), "A check failed: test.");
        assert_eq!(watch_note(Some(&state(true, WATCHING)), Some("The pull request merged.")), "");
        assert_eq!(watch_note(None, Some("The pull request merged.")), "The watch ended: The pull request merged.");
        assert_eq!(watch_note(Some(&state(false, "x")), Some("The session was archived.")), "The watch ended: The session was archived.");
        assert_eq!((watch_note(None, None), watch_note(None, Some(""))), (String::new(), String::new()));
        assert_eq!((watch_key("a", 7), watch_key("a1", 7)), ("a#7".into(), "a1#7".into()));
        assert_eq!(not_started(true, &state(false, "The pull request merged.")), "The pull request merged.");
        assert_eq!(not_started(true, &state(true, WATCHING)) + &not_started(false, &state(false, "Stopped.")), "");
    }
}
