//! What the controls of a worktree choose, the state of the job that makes one, and what recovery may do with those
//! left behind (`worktrees.ts`). The shapes themselves are the host's.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use ade_core::workspace::job::{Event, Failure, Outcome, Stage, WorktreeInfo};
use ade_core::workspace::plan::{Action, Mode, Options, Pick, Plan, RefChoice, RefKind, ScriptPlan};
use ade_core::workspace::recover::{Entry, Kind, Pruned};
use ade_host::worktrees::{JobEvent, Removal};
use gpui_kit::App;
use serde::{Deserialize, Serialize};

use crate::storage;

/// What the controls hold for one new session.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub mode: Mode,
    /// Empty is the options' default.
    pub start_from: String,
    /// Empty is the project's prefix.
    pub prefix: String,
    pub repositories: Vec<String>,
    pub existing_path: String,
}

pub fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Local => "Local",
        Mode::New => "New worktree",
        Mode::Existing => "Existing worktree",
    }
}

/// The modes the controls offer, in the order `composer.workspace` cycles them.
pub fn available_modes(options: &Options) -> Vec<Mode> {
    [Mode::Local, Mode::New, Mode::Existing].into_iter().filter(|mode| options.modes.contains(mode)).collect()
}

/// The choice a draft starts from: the default mode, the remembered repositories where they still exist.
pub fn initial_choice(options: &Options, remembered: &Remembered) -> Choice {
    let modes = available_modes(options);
    let kept: Vec<String> = remembered.repositories.iter().flatten().filter(|path| options.repositories.iter().any(|repo| repo.path == **path)).cloned().collect();
    let repositories = if kept.is_empty() { options.repositories.iter().filter(|repo| repo.selected).map(|repo| repo.path.clone()).collect() } else { kept };
    let base = remembered.base.clone().filter(|base| options.refs.iter().any(|reference| reference.name == *base));
    Choice {
        mode: if modes.contains(&options.default_mode) { options.default_mode } else { modes.first().copied().unwrap_or(Mode::Local) },
        start_from: base.unwrap_or_default(),
        prefix: String::new(),
        repositories,
        existing_path: String::new(),
    }
}

/// The mode after `from`, skipping the ones this folder does not offer; None when there is only one.
pub fn cycle_mode(options: &Options, from: Mode) -> Option<Mode> {
    let modes = available_modes(options);
    if modes.len() < 2 {
        return None;
    }
    let next = modes.iter().position(|mode| *mode == from).map_or(0, |at| (at + 1) % modes.len());
    Some(modes[next])
}

/// The choice with the previous worktree picked, the most recently touched one whose folder is still there; None when
/// there is none, so the shortcut does nothing but say so.
pub fn reuse_previous(options: &Options, choice: &Choice) -> Option<Choice> {
    let worktree = options.existing.iter().filter(|worktree| !worktree.prunable).min_by_key(|worktree| Reverse(worktree.modified))?;
    Some(Choice { mode: Mode::Existing, existing_path: worktree.path.clone(), ..choice.clone() })
}

/// The `Pick` the commands take.
pub fn to_pick(choice: &Choice) -> Pick {
    match choice.mode {
        Mode::Local => Pick::Local,
        Mode::Existing => Pick::Existing { path: choice.existing_path.clone() },
        Mode::New => {
            let prefix = choice.prefix.trim();
            Pick::New { start_from: choice.start_from.clone(), prefix: (!prefix.is_empty()).then(|| prefix.to_string()), repositories: choice.repositories.clone() }
        }
    }
}

/// Why the controls cannot be used right now, said to the user; None when they can.
pub fn locked_reason(options: &Options, turn_running: bool, has_project: bool) -> Option<String> {
    if !has_project {
        return Some("A session without a project works in its own folder: there is no Git to choose from.".into());
    }
    if turn_running {
        return Some("The branch cannot change while a turn runs in this checkout.".into());
    }
    options.blocked.clone()
}

/// Why the choice may not be sent yet: an existing worktree must be picked, a layout needs a repository.
pub fn missing(options: &Options, choice: &Choice) -> Option<&'static str> {
    match choice.mode {
        Mode::Existing if choice.existing_path.is_empty() => Some("Pick a worktree."),
        Mode::New if !options.repositories.is_empty() && choice.repositories.is_empty() => Some("Pick at least one repository."),
        _ => None,
    }
}

/// The refs a list shows: the current branch first, then the other local ones, the remote ones, the tags.
pub fn sort_refs(refs: &[RefChoice]) -> Vec<RefChoice> {
    let mut refs = refs.to_vec();
    refs.sort_by_key(|reference| match reference.kind {
        _ if reference.current => 0,
        RefKind::Local => 1,
        RefKind::Remote => 2,
        RefKind::Tag => 3,
    });
    refs
}

/// The refs whose name holds every word of `query`, in any order and case.
pub fn filter_refs(refs: Vec<RefChoice>, query: &str) -> Vec<RefChoice> {
    let query = query.to_lowercase();
    refs.into_iter().filter(|reference| query.split_whitespace().all(|word| reference.name.to_lowercase().contains(word))).collect()
}

/// What the controls remember per project, as T3 Code does: the repositories and the base branch last chosen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Remembered {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

const CHOICES: &str = "agent:worktree-choices:v1";

pub fn remembered(project: &str, cx: &App) -> Remembered {
    storage::load::<BTreeMap<String, Remembered>>(CHOICES, cx).and_then(|mut all| all.remove(project)).unwrap_or_default()
}

/// A broken record is replaced.
pub fn remember(project: &str, choice: Remembered, cx: &mut App) {
    let mut all: BTreeMap<String, Remembered> = storage::load(CHOICES, cx).unwrap_or_default();
    let kept = all.entry(project.into()).or_default();
    kept.repositories = choice.repositories.or(kept.repositories.take());
    kept.base = choice.base.or(kept.base.take());
    storage::save(CHOICES, &all, cx);
}

/// The most output lines a job keeps on screen; the log file has all of them.
pub const LINES_SHOWN: usize = 2000;

/// The job that makes a worktree, as its events told it.
#[derive(Clone, Debug, PartialEq)]
pub struct JobState {
    pub job: String,
    /// The seq the next event must have.
    pub next: u64,
    pub steps: Vec<String>,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
    pub ready: Option<WorktreeInfo>,
    pub setup_failure: Option<Failure>,
    pub outcome: Option<Outcome>,
    /// An event arrived out of order: ask the host for what follows the last one and apply it in order.
    pub gap: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Running,
    Created,
    Layout,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn new(job: impl Into<String>) -> JobState {
        JobState { job: job.into(), next: 0, steps: vec![], lines: vec![], warnings: vec![], ready: None, setup_failure: None, outcome: None, gap: false }
    }

    /// Adds one event. An event that was applied already (a replay after the panel opened late) changes nothing; one
    /// that skips ahead is not applied and marks a gap, so the caller replays and the order never breaks.
    pub fn apply(&mut self, message: JobEvent) {
        if message.job != self.job || message.seq < self.next {
            return;
        }
        self.gap = message.seq != self.next;
        if self.gap {
            return;
        }
        self.next += 1;
        match message.event {
            Event::Step { text } => self.steps.push(text),
            Event::Output { line } => {
                self.lines.push(line);
                let old = self.lines.len().saturating_sub(LINES_SHOWN);
                self.lines.drain(..old);
            }
            Event::Warning { text, .. } => self.warnings.push(text),
            Event::Ready { worktree, .. } => self.ready = Some(worktree),
            Event::SetupFailed { failure } => self.setup_failure = Some(failure),
            Event::Done { outcome } => self.outcome = Some(outcome),
        }
    }

    /// Applies a replay, in whatever order it came.
    pub fn apply_all(&mut self, mut events: Vec<JobEvent>) {
        events.sort_by_key(|event| event.seq);
        for event in events {
            self.apply(event);
        }
    }

    pub fn status(&self) -> JobStatus {
        match &self.outcome {
            None => JobStatus::Running,
            Some(Outcome::Created { .. }) => JobStatus::Created,
            Some(Outcome::Layout { .. }) => JobStatus::Layout,
            Some(Outcome::Failed { .. }) => JobStatus::Failed,
            Some(Outcome::Cancelled { .. }) => JobStatus::Cancelled,
        }
    }

    /// The log file the job left.
    pub fn log(&self) -> Option<&str> {
        match self.outcome.as_ref()? {
            Outcome::Created { log, .. } | Outcome::Layout { log, .. } | Outcome::Cancelled { log, .. } => log.as_deref(),
            Outcome::Failed { failure } => failure.log.as_deref(),
        }
    }
}

fn signal_name(signal: i32) -> Option<&'static str> {
    Some(match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        6 => "SIGABRT",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        15 => "SIGTERM",
        _ => return None,
    })
}

fn stage_label(stage: Stage) -> &'static str {
    match stage {
        Stage::Validate => "Checking the request",
        Stage::Fetch => "Fetching the start point",
        Stage::Worktree => "Creating the worktree",
        Stage::Link => "Linking shared folders",
        Stage::Copy => "Copying ignored files",
        Stage::Submodules => "Checking out the submodules",
        Stage::Setup => "Running the setup script",
        Stage::Cleanup => "Running the cleanup script",
    }
}

/// What a failure says: a title with the exit code or signal, and the lines it printed.
pub fn describe_failure(failure: &Failure) -> (String, Vec<String>) {
    let stage = stage_label(failure.stage);
    let title = if failure.cancelled {
        format!("{stage} was cancelled")
    } else if failure.timed_out {
        format!("{stage} ran past its time limit and was stopped")
    } else if let Some(code) = failure.exit_code {
        format!("{stage} failed: the script exited with code {code}")
    } else if let Some(signal) = failure.signal {
        let name = signal_name(signal).map(|name| format!(" ({name})")).unwrap_or_default();
        format!("{stage} failed: the script was killed by signal {signal}{name}")
    } else {
        format!("{stage} failed")
    };
    let detail = if failure.tail.is_empty() { failure.message.split('\n').map(String::from).collect() } else { failure.tail.clone() };
    (title, detail)
}

/// What stays after the job and how to go on, in one sentence per outcome.
pub fn afterwards(outcome: &Outcome, draft_kept: bool) -> Option<String> {
    let draft = if draft_kept { " Your draft is kept." } else { "" };
    match outcome {
        Outcome::Created { worktree, setup_failure: Some(_), .. } => {
            Some(format!("The worktree is ready at {}, but its setup script failed. Fix the cause and run the script in a terminal, or retry with a new worktree.{draft}", worktree.path))
        }
        Outcome::Created { .. } | Outcome::Layout { .. } => None,
        Outcome::Failed { .. } => Some(format!("Nothing was created.{draft} Fix the cause and retry.")),
        Outcome::Cancelled { cancelled, .. } => Some(format!("{}{draft}", cancelled.note)),
    }
}

/// The setup script the user has to approve before the creation runs it.
pub fn script_to_approve(plan: Option<&Plan>) -> Option<ScriptPlan> {
    plan?.setup.clone().filter(|setup| !setup.approved)
}

/// A hash as a short, comparable token.
pub fn short_hash(hash: &str) -> &str {
    hash.get(..10).unwrap_or(hash)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryAction {
    Remove,
    Adopt,
    Prune,
}

pub fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Active => "In use by a session",
        Kind::Orphan => "Left behind by Agent",
        Kind::Missing => "Folder is gone",
        Kind::Unmarked => "Half made",
        Kind::Foreign => "Yours",
        Kind::StaleBranch => "Branch without a worktree",
    }
}

/// What recovery may do with an entry. The user's own worktrees and the ones a session uses get nothing.
pub fn actions_for(entry: &Entry) -> &'static [EntryAction] {
    match entry.kind {
        Kind::Orphan if !entry.in_use => &[EntryAction::Remove],
        Kind::Unmarked if !entry.in_use => &[EntryAction::Adopt, EntryAction::Remove],
        Kind::Missing | Kind::StaleBranch => &[EntryAction::Prune],
        _ => &[],
    }
}

/// Entries in the order the panel lists them: what needs a decision first.
pub fn sort_entries(entries: &[Entry]) -> Vec<Entry> {
    let mut entries = entries.to_vec();
    entries.sort_by_key(|entry| {
        let rank = match entry.kind {
            Kind::Unmarked => 0,
            Kind::Orphan => 1,
            Kind::Missing => 2,
            Kind::StaleBranch => 3,
            Kind::Active => 4,
            Kind::Foreign => 5,
        };
        (rank, Reverse(entry.modified))
    });
    entries
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// How a removal went, in a sentence; the list it asks to confirm is shown separately.
pub fn removal_message(removal: &Removal) -> String {
    match (&removal.notice, removal.removed) {
        (Some(notice), true) => format!("Removed. The cleanup script failed: {notice}"),
        (None, true) => "Removed.".into(),
        _ => format!("Removing it would lose {} thing{}. Nothing was removed.", removal.confirm.len(), plural(removal.confirm.len())),
    }
}

/// The text of a prune's result.
pub fn pruned_message(pruned: &Pruned) -> String {
    let mut text = format!("Forgot {} missing worktree{}", pruned.entries, plural(pruned.entries as usize));
    if !pruned.deleted.is_empty() {
        text += &format!(", deleted {}", pruned.deleted.join(", "));
    }
    if !pruned.kept.is_empty() {
        text += &format!(", kept {}", pruned.kept.join("; "));
    }
    text + "."
}

/// A whole number the way `Math.round` rounds a quotient of positive numbers.
fn rounded(value: u64, by: u64) -> u64 {
    (value + by / 2) / by
}

pub fn relative_time(ms: u64, now: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    let minutes = rounded(now.saturating_sub(ms), 60_000);
    if minutes < 1 {
        return "just now".into();
    }
    if minutes < 60 {
        return format!("{minutes} min ago");
    }
    let hours = rounded(minutes, 60);
    if hours < 48 { format!("{hours} h ago") } else { format!("{} days ago", rounded(hours, 24)) }
}

/// The last part of a path, as the rows show it; the full path is the tooltip.
pub fn tail(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The actions run by hand: the ones that run on their own are neither in the palette nor the first of the menu.
pub fn by_hand(action: &Action) -> bool {
    !action.run_on_worktree_create && !action.run_on_settle
}

/// The action of the menu's Run button: the first run by hand, then any that is not a settle script.
pub fn primary_action(actions: &[Action]) -> Option<&Action> {
    actions.iter().find(|action| by_hand(action)).or_else(|| actions.iter().find(|action| !action.run_on_settle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seq: u64, event: Event) -> JobEvent {
        JobEvent { job: "j".into(), seq, event }
    }

    fn output(line: &str) -> Event {
        Event::Output { line: line.into() }
    }

    fn after(events: Vec<JobEvent>) -> JobState {
        let mut state = JobState::new("j");
        state.apply_all(events);
        state
    }

    #[test]
    fn an_event_applied_twice_or_of_another_job_changes_nothing() {
        let mut state = after(vec![at(0, output("a"))]);
        let before = state.clone();
        state.apply(at(0, output("a")));
        state.apply(JobEvent { job: "other".into(), seq: 1, event: output("x") });
        assert_eq!(state, before);
        state.apply(at(1, output("b")));
        assert_eq!(state.lines, ["a", "b"]);
    }

    #[test]
    fn an_event_that_skips_ahead_marks_a_gap_a_replay_fills() {
        let mut state = after(vec![at(0, output("a")), at(2, output("c"))]);
        assert!(state.gap);
        assert_eq!(state.lines, ["a"]);
        state.apply_all(vec![at(2, output("c")), at(1, output("b"))]);
        assert_eq!(state.lines, ["a", "b", "c"]);
        assert!(!state.gap);
    }

    fn entry(kind: Kind, path: &str, modified: u64) -> Entry {
        Entry { kind, path: path.into(), branch: "b".into(), risk: vec![], in_use: false, modified }
    }

    #[test]
    fn an_entry_only_gets_the_actions_its_kind_allows() {
        assert_eq!(actions_for(&entry(Kind::Orphan, "", 0)), [EntryAction::Remove]);
        assert_eq!(actions_for(&entry(Kind::Unmarked, "", 0)), [EntryAction::Adopt, EntryAction::Remove]);
        assert_eq!(actions_for(&entry(Kind::Missing, "", 0)), [EntryAction::Prune]);
        assert_eq!(actions_for(&entry(Kind::StaleBranch, "", 0)), [EntryAction::Prune]);
        assert!(actions_for(&entry(Kind::Foreign, "", 0)).is_empty());
        assert!(actions_for(&entry(Kind::Active, "", 0)).is_empty());
        // A worktree a session uses is never offered for removal.
        assert!(actions_for(&Entry { in_use: true, ..entry(Kind::Orphan, "", 0) }).is_empty());
        assert!(actions_for(&Entry { in_use: true, ..entry(Kind::Unmarked, "", 0) }).is_empty());
    }
}
