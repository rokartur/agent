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
        Outcome::Created { worktree, setup_failure: Some(_), .. } => Some(format!(
            "The worktree is ready at {}, but its setup script failed. Fix the cause and run the script in a terminal, or retry with a new worktree.{draft}",
            worktree.path
        )),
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

/// The id the keybinding and the palette use for an action: `script.<id>.run`, as in T3 Code.
pub fn action_command(action: &Action) -> String {
    format!("script.{}.run", action.id)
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
    use ade_core::workspace::job::Cancelled;
    use ade_core::workspace::plan::{ExistingWorktree, RepoChoice};
    use gpui_kit::TestAppContext;

    use super::*;

    fn info() -> WorktreeInfo {
        WorktreeInfo { repo: "/p".into(), path: "/w/p/a".into(), branch: "agent/a".into(), base: "abc".into(), start_from: "main".into() }
    }

    fn reference(name: &str, kind: RefKind, current: bool) -> RefChoice {
        RefChoice { name: name.into(), kind, current }
    }

    fn options() -> Options {
        Options {
            repo: "/p".into(),
            repo_name: "p".into(),
            blocked: None,
            detached: false,
            refs: vec![
                reference("origin/main", RefKind::Remote, false),
                reference("v1", RefKind::Tag, false),
                reference("dev", RefKind::Local, false),
                reference("main", RefKind::Local, true),
            ],
            start_from: "main".into(),
            branch_prefix: "agent/".into(),
            default_mode: Mode::New,
            modes: vec![Mode::Local, Mode::New, Mode::Existing],
            existing: vec![],
            repositories: vec![],
        }
    }

    fn repository(path: &str, selected: bool) -> RepoChoice {
        RepoChoice { path: path.into(), name: tail(path).into(), branch: "main".into(), unborn: false, selected }
    }

    fn existing(path: &str, prunable: bool, modified: u64) -> ExistingWorktree {
        ExistingWorktree { path: path.into(), branch: "o".into(), made_by_agent: true, dirty: 0, in_use: false, prunable, modified }
    }

    fn first(options: &Options) -> Choice {
        initial_choice(options, &Remembered::default())
    }

    fn failure(stage: Stage) -> Failure {
        Failure { stage, message: "boom".into(), exit_code: None, signal: None, timed_out: false, cancelled: false, tail: vec![], log: None }
    }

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
    fn a_folder_that_is_not_a_repository_offers_no_worktree_and_starts_local() {
        let only = Options { modes: vec![Mode::Local], default_mode: Mode::Local, ..options() };
        assert_eq!(available_modes(&only), [Mode::Local]);
        assert_eq!(first(&only).mode, Mode::Local);
        assert_eq!(cycle_mode(&only, Mode::Local), None);
    }

    #[test]
    fn the_default_mode_is_the_one_the_options_name_or_the_first_offered() {
        assert_eq!(first(&options()).mode, Mode::New);
        assert_eq!(first(&Options { default_mode: Mode::Existing, modes: vec![Mode::Local, Mode::New], ..options() }).mode, Mode::Local);
    }

    #[test]
    fn cycling_goes_through_the_offered_modes_and_wraps() {
        assert_eq!(cycle_mode(&options(), Mode::Local), Some(Mode::New));
        assert_eq!(cycle_mode(&options(), Mode::Existing), Some(Mode::Local));
        assert_eq!(cycle_mode(&Options { modes: vec![Mode::Local, Mode::Existing], ..options() }, Mode::Local), Some(Mode::Existing));
    }

    #[test]
    fn a_remembered_base_or_repository_that_is_gone_is_dropped() {
        let layout = Options { repositories: vec![repository("/p/a", true), repository("/p/b", false)], ..options() };
        let kept = initial_choice(&layout, &Remembered { base: Some("dev".into()), repositories: Some(vec!["/p/b".into(), "/gone".into()]) });
        assert_eq!((kept.start_from.as_str(), kept.repositories), ("dev", vec!["/p/b".to_string()]));
        let gone = initial_choice(&layout, &Remembered { base: Some("deleted".into()), repositories: Some(vec!["/gone".into()]) });
        assert_eq!((gone.start_from.as_str(), gone.repositories), ("", vec!["/p/a".to_string()]));
    }

    #[test]
    fn the_previous_worktree_is_the_newest_whose_folder_is_still_there() {
        let with = Options { existing: vec![existing("/w/old", false, 1), existing("/w/gone", true, 9), existing("/w/new", false, 5)], ..options() };
        let reused = reuse_previous(&with, &first(&with)).unwrap();
        assert_eq!((reused.mode, reused.existing_path.as_str()), (Mode::Existing, "/w/new"));
        assert_eq!(reuse_previous(&options(), &first(&options())), None);
    }

    #[test]
    fn the_pick_has_the_shape_the_command_takes() {
        let choice = Choice { start_from: "dev".into(), prefix: "  ".into(), repositories: vec!["/p".into()], ..first(&options()) };
        assert_eq!(to_pick(&choice), Pick::New { start_from: "dev".into(), prefix: None, repositories: vec!["/p".into()] });
        assert!(matches!(to_pick(&Choice { prefix: "fix/".into(), ..choice.clone() }), Pick::New { prefix: Some(prefix), .. } if prefix == "fix/"));
        assert_eq!(to_pick(&Choice { mode: Mode::Local, ..choice.clone() }), Pick::Local);
        assert_eq!(to_pick(&Choice { mode: Mode::Existing, existing_path: "/w/a".into(), ..choice }), Pick::Existing { path: "/w/a".into() });
    }

    #[test]
    fn the_controls_say_why_they_are_locked() {
        assert!(locked_reason(&options(), false, false).unwrap().contains("without a project"));
        assert!(locked_reason(&options(), true, true).unwrap().contains("turn runs"));
        let blocked = Options { blocked: Some("The repository has no commit.".into()), ..options() };
        assert_eq!(locked_reason(&blocked, false, true).as_deref(), Some("The repository has no commit."));
        assert_eq!(locked_reason(&options(), false, true), None);
    }

    #[test]
    fn an_existing_worktree_must_be_picked_and_a_layout_needs_a_repository() {
        let base = first(&options());
        assert!(missing(&options(), &Choice { mode: Mode::Existing, ..base.clone() }).is_some());
        assert!(missing(&options(), &Choice { mode: Mode::Existing, existing_path: "/w/a".into(), ..base.clone() }).is_none());
        let layout = Options { repositories: vec![repository("/p/a", true)], ..options() };
        let none = Choice { repositories: vec![], ..base };
        assert_eq!(missing(&layout, &none), Some("Pick at least one repository."));
        assert_eq!(missing(&options(), &none), None);
    }

    #[test]
    fn refs_list_the_current_branch_first_and_filter_by_every_word() {
        let names = |refs: Vec<RefChoice>| refs.into_iter().map(|reference| reference.name).collect::<Vec<_>>();
        let refs = options().refs;
        assert_eq!(names(sort_refs(&refs)), ["main", "dev", "origin/main", "v1"]);
        assert_eq!(names(filter_refs(refs.clone(), "MAIN origin")), ["origin/main"]);
        assert_eq!(filter_refs(refs.clone(), "").len(), 4);
        assert!(filter_refs(refs, "nothing").is_empty());
    }

    #[gpui_kit::test]
    fn a_projects_choice_survives_a_write_for_another(cx: &mut TestAppContext) {
        cx.update(|cx| {
            storage::install(None, cx);
            storage::set(CHOICES, "{not json", cx);
            assert_eq!(remembered("/a", cx), Remembered::default());
            let base = |base: &str| Remembered { base: Some(base.into()), repositories: None };
            remember("/a", base("dev"), cx);
            remember("/b", base("main"), cx);
            remember("/a", Remembered { repositories: Some(vec!["/a/x".into()]), base: None }, cx);
            assert_eq!(remembered("/a", cx), Remembered { base: Some("dev".into()), repositories: Some(vec!["/a/x".into()]) });
            assert_eq!(remembered("/b", cx), base("main"));
        });
    }

    #[test]
    fn events_add_up_in_order() {
        let state = after(vec![
            at(0, Event::Step { text: "Creating the worktree".into() }),
            at(1, output("installing")),
            at(2, Event::Warning { stage: Stage::Copy, text: "skipped .env".into() }),
            at(3, Event::Ready { worktree: info(), wait_for_setup: true }),
        ]);
        assert_eq!(state.next, 4);
        assert_eq!((state.steps.as_slice(), state.lines.as_slice()), (&["Creating the worktree".to_string()][..], &["installing".to_string()][..]));
        assert_eq!((state.warnings.as_slice(), state.ready.as_ref()), (&["skipped .env".to_string()][..], Some(&info())));
        assert_eq!(state.status(), JobStatus::Running);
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

    #[test]
    fn the_screen_keeps_the_last_lines_only() {
        let state = after((0..LINES_SHOWN as u64 + 50).map(|index| at(index, output(&format!("line {index}")))).collect());
        assert_eq!(state.lines.len(), LINES_SHOWN);
        assert_eq!(state.lines.last(), Some(&format!("line {}", LINES_SHOWN + 49)));
    }

    #[test]
    fn a_failed_setup_keeps_the_worktree() {
        let setup_failure = Some(Failure { exit_code: Some(2), ..failure(Stage::Setup) });
        let done = after(vec![at(0, Event::Done { outcome: Outcome::Created { worktree: info(), setup_failure, log: Some("/l".into()) } })]);
        assert_eq!((done.status(), done.log()), (JobStatus::Created, Some("/l")));
        let said = afterwards(done.outcome.as_ref().unwrap(), true).unwrap();
        assert!(said.contains("setup script failed") && said.ends_with("Your draft is kept."), "{said}");
    }

    #[test]
    fn cancelling_says_what_happened_to_the_folder_and_keeps_the_draft() {
        let cancelled = Cancelled { rolled_back: true, kept_at: None, note: "The worktree was removed.".into() };
        assert_eq!(afterwards(&Outcome::Cancelled { cancelled, log: None }, true).unwrap(), "The worktree was removed. Your draft is kept.");
        assert_eq!(afterwards(&Outcome::Failed { failure: failure(Stage::Setup) }, true).unwrap(), "Nothing was created. Your draft is kept. Fix the cause and retry.");
    }

    #[test]
    fn a_failure_names_the_exit_code_the_signal_or_the_time_limit() {
        let setup = || failure(Stage::Setup);
        assert_eq!(
            describe_failure(&Failure { exit_code: Some(3), tail: vec!["npm ERR!".into()], ..setup() }),
            ("Running the setup script failed: the script exited with code 3".into(), vec!["npm ERR!".into()])
        );
        assert!(describe_failure(&Failure { signal: Some(9), ..setup() }).0.contains("signal 9 (SIGKILL)"));
        assert!(describe_failure(&Failure { signal: Some(40), ..setup() }).0.ends_with("signal 40"));
        assert!(describe_failure(&Failure { timed_out: true, ..setup() }).0.contains("time limit"));
        assert!(describe_failure(&Failure { cancelled: true, ..setup() }).0.contains("cancelled"));
        assert_eq!(describe_failure(&Failure { message: "a\nb".into(), ..failure(Stage::Worktree) }).1, ["a", "b"]);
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

    #[test]
    fn what_needs_a_decision_is_listed_first_the_newest_first_within_a_kind() {
        let sorted = sort_entries(&[entry(Kind::Foreign, "/f", 0), entry(Kind::Orphan, "/o1", 1), entry(Kind::Unmarked, "/u", 0), entry(Kind::Orphan, "/o5", 5)]);
        assert_eq!(sorted.iter().map(|entry| entry.path.as_str()).collect::<Vec<_>>(), ["/u", "/o5", "/o1", "/f"]);
    }

    #[test]
    fn messages_say_what_was_lost_or_kept() {
        let removal = |removed, confirm: &[&str], notice: Option<&str>| Removal { removed, confirm: confirm.iter().map(|text| text.to_string()).collect(), notice: notice.map(String::from) };
        assert_eq!(removal_message(&removal(true, &[], None)), "Removed.");
        assert_eq!(removal_message(&removal(true, &[], Some("exit 1"))), "Removed. The cleanup script failed: exit 1");
        assert_eq!(removal_message(&removal(false, &["a", "b"], None)), "Removing it would lose 2 things. Nothing was removed.");
        assert!(removal_message(&removal(false, &["a"], None)).contains("1 thing."));
        assert_eq!(
            pruned_message(&Pruned { entries: 2, deleted: vec!["x".into()], kept: vec!["y: has commits".into()] }),
            "Forgot 2 missing worktrees, deleted x, kept y: has commits."
        );
        assert_eq!(pruned_message(&Pruned::default()), "Forgot 0 missing worktrees.");
    }

    #[test]
    fn time_reads_relative_to_now() {
        const HOUR: u64 = 3_600_000;
        let now = 240 * HOUR;
        assert_eq!(relative_time(0, now), "");
        assert_eq!(relative_time(now - 20_000, now), "just now");
        assert_eq!(relative_time(now - 5 * 60_000, now), "5 min ago");
        assert_eq!(relative_time(now - 3 * HOUR, now), "3 h ago");
        assert_eq!(relative_time(now - 96 * HOUR, now), "4 days ago");
        assert_eq!(relative_time(now + 60_000, now), "just now");
    }

    #[test]
    fn a_path_shows_its_last_part() {
        assert_eq!((tail("/a/b/c/"), tail("C:\\a\\b"), tail("x")), ("c", "b", "x"));
    }

    fn action(id: &str) -> Action {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "command": format!("run {id}"), "icon": "play", "run_on_worktree_create": false, "wait_for_setup": true,
            "run_on_settle": false, "stop_on_settle": false, "preview_url": null, "auto_open_preview": false, "source": "t3.json",
        }))
        .unwrap()
    }

    #[test]
    fn the_primary_action_is_the_first_one_run_by_hand() {
        let setup = Action { run_on_worktree_create: true, ..action("setup") };
        let stop = Action { run_on_settle: true, ..action("stop") };
        let id = |actions: &[Action]| primary_action(actions).map(|action| action.id.clone());
        assert_eq!(id(&[setup.clone(), action("dev")]).as_deref(), Some("dev"));
        assert_eq!(id(&[stop.clone(), setup.clone()]).as_deref(), Some("setup"));
        assert_eq!((id(std::slice::from_ref(&stop)), id(&[])), (None, None));
        assert_eq!([&action("dev"), &setup, &stop].map(by_hand), [true, false, false]);
        assert_eq!(action_command(&action("x")), "script.x.run");
    }
}
