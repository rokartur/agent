//! The diff pane: the session's changes against its start-from commit, the agent's lines marked in the gutter, line
//! comments sent as one prompt, and the worktree's git actions.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{Disableable as _, TestSupportExt as _};
use gpui_kit::component::button::{ButtonVariant, DropdownButton};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::diff::{
    Diff, DiffAnnotation, DiffFile, DiffFileStatus, DiffGutterMarker, DiffLinePosition, DiffLineRange, DiffMode, DiffParseOptions, DiffSide, DiffSpanHighlight, DiffState,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tree::{TreeState, tree};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::event::{Event, Record};
use crate::review::{self, Comment};
use crate::session::{Appended, Session};
use crate::ui::files::file_tree;
use crate::ui::icons::AppIcon;
use crate::ui::workspace::ask_to_run;
use crate::ui::{self, CONTROL_SMALL, TEXT, Tone, Variant};
use crate::workspace::{self, Ask, Discard, Script, Worktree};

/// Context lines kept around each change; the rest folds into an expandable gap.
const CONTEXT: usize = 3;
/// The changed-files tree shows this many rows before it scrolls.
const TREE_ROWS: usize = 6;
// Rows 10 px in and 18 px per level.
const TREE_ROW: Pixels = px(28.);
/// The base picker lists this many refs, most recent commit first.
const BASE_REFS: usize = 30;
/// The diff summary truncates down to this width in a narrow panel, so the buttons beside it never push it out.
const SUMMARY_MIN: Pixels = px(56.);
/// Fits "999/999", so the find counter keeps its width as the panel narrows or the count grows.
const FOUND_WIDTH: Pixels = px(48.);
const TOOLBAR: Pixels = px(32.);
/// With the range at its least and five icons the toolbar fills a 400 pt panel; the full summary is in its tooltip.
const SUMMARY_MAX: Pixels = px(72.);
/// Fits the base picker at "start" and the arrow.
const RANGE_MIN: Pixels = px(80.);

pub struct DiffPane {
    session: Entity<Session>,
    state: Entity<DiffState>,
    pub worktree: Option<Worktree>,
    agent_lines: HashMap<String, Vec<usize>>,
    images: Vec<ImageChange>,
    /// A file "Open diff" asked for that the diff does not list yet: shown when a refresh brings it.
    pub jump: Option<String>,
    /// The files with uncommitted changes, and whether each has changes staged.
    files: Vec<(String, bool)>,
    /// The files a merge, rebase or cherry-pick left conflicted, for the agent to resolve.
    conflicts: Vec<String>,
    error: Option<SharedString>,
    /// The session's folder is in no git repository, such as a scratch session's: nothing to diff, and no error.
    outside_repo: bool,
    /// A refresh is reading the worktree.
    reading: bool,
    /// A refresh was asked for while one read: it runs once that read ends, however many were asked for.
    pending: bool,
    /// Untracked files the diff leaves out: too many, or too large.
    omitted: usize,
    /// A git action is running; the others wait for it.
    acting: bool,
    /// A side turn is writing the commit message.
    writing: bool,
    /// A push of the branch went through in this pane and nothing was committed since: Create PR is offered.
    pushed: bool,
    /// A commit went through: the next render empties the message, since clearing an input needs the window.
    committed: bool,
    /// The pull request opened from here.
    pr: Option<SharedString>,
    /// The `gh` program; tests point it at a fake one.
    gh: String,
    /// The last push was rejected because the remote branch moved: Force push is offered.
    offer_force: bool,
    draft: Option<(DiffLineRange, Entity<InputState>, Subscription)>,
    message: Entity<InputState>,
    /// Tabs and trailing whitespace are marked.
    whitespace: bool,
    finding: bool,
    find: Entity<InputState>,
    /// The spans the find text matches, and the one Enter last went to.
    matches: Vec<Span>,
    current: Option<usize>,
    /// The ref the diff is taken against, from where it parts with HEAD; None is the commit the session started from.
    against: Option<String>,
    /// The refs the base picker offers.
    refs: Vec<String>,
    /// The changed files as a tree, each with its status, lines added and removed, and its row in `files`.
    tree: Entity<TreeState>,
    changed: HashMap<String, Changed>,
    tree_rows: usize,
    /// ADE's root, where script approvals live.
    root: PathBuf,
    _subscriptions: Vec<Subscription>,
}

/// A changed image: its path, then the base commit's version and the one on disk, each absent when missing.
type ImageChange = (String, Option<Arc<Image>>, Option<Arc<Image>>);

/// A changed file as its tree row shows it.
#[derive(Clone)]
struct Changed {
    status: DiffFileStatus,
    added: usize,
    removed: usize,
    conflict: bool,
    /// Its index in `DiffPane::files` and whether it is staged, when it has uncommitted changes.
    stage: Option<(usize, bool)>,
}

/// What a finished git action leaves.
enum Done {
    Refresh,
    Committed,
    Pushed,
    /// The worktree and its branch are gone, with the cleanup script's failure if it had one.
    Removed {
        repo: PathBuf,
        notice: Option<String>,
        delete: bool,
    },
}

pub enum DiffPaneEvent {
    /// Send this prompt to the session.
    Prompt(String),
    /// The worktree and its branch are gone; the window moves to a session in `repo` and shows `notice` there, or
    /// with `delete` deletes the session the worktree was for.
    Removed { repo: PathBuf, notice: Option<String>, delete: bool },
    /// A refresh found HEAD on another branch than the last one did, or detached.
    BranchChanged,
    /// A refresh read the changes again: `totals` may differ.
    Read,
}

impl EventEmitter<DiffPaneEvent> for DiffPane {}

impl DiffPane {
    pub fn new(session: Entity<Session>, root: PathBuf, window: &mut Window, cx: &mut Context<DiffPane>) -> DiffPane {
        let state = cx.new(|cx| DiffState::new(Vec::new(), cx).with_context_lines(Some(CONTEXT)));
        crate::highlight::highlight_diff(&state, cx);
        let message = cx.new(|cx| InputState::new(window, cx).placeholder("Commit message"));
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find in diff"));
        let found = cx.subscribe(&find, |this: &mut DiffPane, _, event: &InputEvent, cx| match event {
            InputEvent::Change => this.update_matches(cx),
            InputEvent::PressEnter { shift, .. } => this.step_find(!*shift, cx),
            _ => {}
        });
        let changed = cx.subscribe(&session, |this: &mut DiffPane, session, Appended(range), cx| {
            let records = &session.read(cx).records[range.clone()];
            // Started: the agent starts only once the worktree is set up. Notice and Error: the creation's last step.
            let (started, ended) = crate::turn::bounds(records);
            if ended || records.iter().any(|record| matches!(record.event, Event::Wrote { .. } | Event::Started { .. } | Event::Notice { .. } | Event::Error { .. })) {
                this.refresh(cx);
            } else if started {
                // The actions wait while the turn runs.
                cx.notify();
            }
        });
        let mut pane = DiffPane {
            session,
            state,
            worktree: None,
            agent_lines: HashMap::new(),
            images: Vec::new(),
            files: Vec::new(),
            conflicts: Vec::new(),
            jump: None,
            error: None,
            outside_repo: false,
            reading: false,
            pending: false,
            omitted: 0,
            acting: false,
            writing: false,
            pushed: false,
            committed: false,
            pr: None,
            gh: "gh".into(),
            offer_force: false,
            draft: None,
            message,
            whitespace: false,
            finding: false,
            find,
            matches: Vec::new(),
            current: None,
            against: None,
            refs: Vec::new(),
            tree: cx.new(|cx| TreeState::new(cx)),
            changed: HashMap::new(),
            tree_rows: 0,
            root,
            _subscriptions: vec![changed, found],
        };
        pane.refresh(cx);
        pane
    }

    /// Reads the worktree and its changes off the UI thread, one read at a time.
    pub fn refresh(&mut self, cx: &mut Context<DiffPane>) {
        if self.reading {
            self.pending = true;
            return;
        }
        let session = self.session.read(cx);
        let cwd = PathBuf::from(&session.meta.cwd);
        let setting_up = session.setting_up();
        let wrote: Vec<Record> = session.records.iter().filter(|record| matches!(record.event, Event::Wrote { .. })).cloned().collect();
        let against = self.against.clone();
        self.reading = true;
        let read = cx.background_spawn(async move {
            if !cwd.exists() {
                return Ok(None);
            }
            if workspace::repo_of(&cwd).is_err() {
                return Ok(Some(None));
            }
            let worktree = Worktree::of(&cwd)?;
            // The picked base moves only what the diff shows; a discard still weighs what the start commit lacks.
            let shown = match &against {
                Some(reference) => Worktree { base: workspace::merge_base(&worktree.path, reference)?, ..worktree.clone() },
                None => worktree.clone(),
            };
            let changes = review::changes(&shown, &wrote)?;
            let diff_files = if changes.patch.is_empty() {
                Vec::new()
            } else {
                DiffFile::parse_with(&changes.patch, DiffParseOptions::new().truncated_hunks(changes.truncated)).map_err(|error| error.message().to_string())?
            };
            let images = diff_files.iter().filter(|file| file.is_binary() && crate::session::image_mime(file.path()).is_some()).map(|file| file.path().to_string()).collect::<Vec<_>>();
            let images = images.into_iter().map(|path| (review::image_sides(&shown, &path), path)).collect::<Vec<_>>();
            let files = workspace::files(&worktree.path)?;
            let conflicts = workspace::conflicts(&worktree.path)?;
            let refs = workspace::start_points(&worktree.repo).unwrap_or_default();
            Ok::<_, String>(Some(Some((worktree, changes, diff_files, images, files, conflicts, refs))))
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = false;
                this.outside_repo = matches!(read, Ok(Some(None)));
                match read {
                    Ok(Some(None)) => {
                        (this.worktree, this.error) = (None, None);
                        this.files.clear();
                    }
                    Ok(Some(Some((worktree, changes, diff_files, images, files, conflicts, refs)))) => {
                        this.error = None;
                        this.omitted = changes.omitted;
                        this.files = files;
                        this.conflicts = conflicts;
                        this.refs = refs;
                        if this.worktree.as_ref().is_some_and(|before| before.branch != worktree.branch) {
                            cx.emit(DiffPaneEvent::BranchChanged);
                        }
                        this.worktree = Some(worktree);
                        this.images = images.into_iter().map(|((before, after), path)| (path.clone(), image(&path, before), image(&path, after))).collect();
                        this.agent_lines = changes.agent_lines;
                        this.state.update(cx, |state, cx| state.set_files(diff_files, cx));
                        cx.emit(DiffPaneEvent::Read);
                        this.update_tree(cx);
                        this.update_matches(cx);
                        this.scroll_to_jump(cx);
                    }
                    Ok(None) => {
                        this.worktree = None;
                        this.files.clear();
                        this.error = Some(if setting_up { "The worktree is being set up." } else { "The session's folder is missing." }.into());
                    }
                    Err(error) => {
                        this.worktree = None;
                        this.error = Some(error.into());
                    }
                }
                if std::mem::take(&mut this.pending) {
                    this.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The changed files, and the lines added and removed in them.
    pub fn totals(&self, cx: &App) -> (usize, usize, usize) {
        let files = self.state.read(cx).files();
        files.iter().fold((files.len(), 0, 0), |(count, added, removed), file| (count, added + file.additions(), removed + file.deletions()))
    }

    /// Takes the diff against where `against` parts with HEAD, or against the start commit when None.
    pub fn set_base(&mut self, against: Option<String>, cx: &mut Context<DiffPane>) {
        self.against = against;
        self.refresh(cx);
    }

    /// The changed files of the diff and of `git status`, as the tree's rows.
    fn update_tree(&mut self, cx: &mut Context<DiffPane>) {
        let mut changed = HashMap::new();
        for file in self.state.read(cx).files() {
            changed.insert(file.path().to_string(), Changed { status: file.status(), added: file.additions(), removed: file.deletions(), conflict: false, stage: None });
        }
        for (ix, (path, staged)) in self.files.iter().enumerate() {
            let entry = changed.entry(path.clone()).or_insert(Changed { status: DiffFileStatus::Modified, added: 0, removed: 0, conflict: false, stage: None });
            entry.stage = Some((ix, *staged));
        }
        for path in &self.conflicts {
            let entry = changed.entry(path.clone()).or_insert(Changed { status: DiffFileStatus::Modified, added: 0, removed: 0, conflict: false, stage: None });
            // Staging a conflicted file runs `git add`, which marks the conflict resolved with its markers still in it.
            (entry.conflict, entry.stage) = (true, None);
        }
        let mut paths: Vec<String> = changed.keys().cloned().collect();
        paths.sort();
        let mut folders: Vec<&str> = paths.iter().flat_map(|path| path.match_indices('/').map(|(at, _)| &path[..at])).collect();
        folders.sort();
        folders.dedup();
        self.tree_rows = paths.len() + folders.len();
        self.tree.update(cx, |tree, cx| tree.set_items(file_tree(&paths, &|_| true), cx));
        self.changed = changed;
    }

    fn update_matches(&mut self, cx: &mut Context<DiffPane>) {
        let query = self.find.read(cx).value().to_string();
        self.matches = find_spans(self.state.read(cx).files(), &query);
        self.current = None;
        cx.notify();
    }

    /// Scrolls to the next match, or the previous one when `forward` is false.
    fn step_find(&mut self, forward: bool, cx: &mut Context<DiffPane>) {
        let count = self.matches.len();
        if count == 0 {
            return;
        }
        let next = match (self.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        };
        self.current = Some(next);
        let position = self.matches[next].0.clone();
        self.state.update(cx, |state, cx| state.scroll_to_line(position, cx));
        cx.notify();
    }

    /// Scrolls to `path`, absolute or relative to the session's folder, now or once a refresh lists it.
    pub fn show_file(&mut self, path: &str, cx: &mut Context<DiffPane>) {
        let cwd = self.session.read(cx).meta.cwd.clone();
        let relative = Path::new(path).strip_prefix(&cwd).map_or(path.to_string(), |path| path.to_string_lossy().into_owned());
        self.jump = Some(relative);
        self.scroll_to_jump(cx);
        self.refresh(cx);
    }

    fn scroll_to_jump(&mut self, cx: &mut Context<DiffPane>) {
        let Some(path) = self.jump.clone() else { return };
        if self.state.read(cx).files().iter().any(|file| file.path() == path.as_str()) {
            self.jump = None;
            self.state.update(cx, |state, cx| state.scroll_to_file(&path, cx));
        }
    }

    /// Merge, Discard, Commit, Push and sending comments wait while the agent's turn runs or another action does.
    fn can_act(&self, cx: &App) -> bool {
        self.worktree.is_some() && !self.acting && !self.session.read(cx).working()
    }

    /// Runs `check` on the worktree off the UI thread, then `then` with its result; an error shows in the pane, with
    /// Force push offered when it was a rejected push.
    fn prepare<T: Send + 'static>(
        &mut self,
        check: impl FnOnce(&Worktree, &Path) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut DiffPane, T, &mut Window, &mut Context<DiffPane>) + 'static,
        window: &mut Window,
        cx: &mut Context<DiffPane>,
    ) {
        if !self.can_act(cx) {
            return;
        }
        let Some(worktree) = self.worktree.clone() else { return };
        let root = self.root.clone();
        self.acting = true;
        let task = cx.background_spawn(async move { check(&worktree, &root) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.acting = false;
                this.offer_force = false;
                match result {
                    Ok(value) => then(this, value, window, cx),
                    Err(error) => {
                        this.offer_force = workspace::rejected(&error);
                        this.error = Some(error.into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A git action through `prepare`; success refreshes the pane or leaves it.
    fn run(&mut self, action: impl FnOnce(&Worktree, &Path) -> Result<Done, String> + Send + 'static, window: &mut Window, cx: &mut Context<DiffPane>) {
        self.prepare(
            action,
            |this, done, _, cx| match done {
                Done::Refresh => this.refresh(cx),
                Done::Committed => {
                    (this.committed, this.pushed) = (true, false);
                    this.refresh(cx);
                }
                Done::Pushed => {
                    this.pushed = true;
                    this.session.update(cx, |session, cx| session.watch(cx));
                    this.refresh(cx);
                }
                Done::Removed { repo, notice, delete } => cx.emit(DiffPaneEvent::Removed { repo, notice, delete }),
            },
            window,
            cx,
        );
    }

    /// Pushes the worktree's branch, with `force_with_lease` over a rewritten remote one.
    fn push(&mut self, force_with_lease: bool, window: &mut Window, cx: &mut Context<DiffPane>) {
        self.run(move |worktree, _| workspace::push(worktree, force_with_lease).map(|()| Done::Pushed), window, cx);
    }

    /// Commits the staged files, or with `all` every change, under the message the user wrote.
    fn commit_with(&mut self, all: bool, window: &mut Window, cx: &mut Context<DiffPane>) {
        let message = self.message.read(cx).value().trim().to_string();
        if message.is_empty() {
            self.error = Some("Write a commit message first.".into());
            return cx.notify();
        }
        self.run(move |worktree, _| if all { workspace::commit(worktree, &message) } else { workspace::commit_staged(worktree, &message) }.map(|()| Done::Committed), window, cx);
    }

    /// Discards at once when nothing would be lost; otherwise it names the files, commits and ignored files first, and
    /// the discard stops if more uncommitted work turns up after the user confirmed.
    /// With `delete` the session goes too, once its worktree is gone.
    fn discard(&mut self, delete: bool, window: &mut Window, cx: &mut Context<DiffPane>) {
        let (busy, layers) = (self.session.read(cx).busy_elsewhere(), self.session.read(cx).layers());
        let check = move |worktree: &Worktree, root: &Path| {
            workspace::not_in_use(worktree, &busy, false)?;
            Ok((workspace::at_risk(worktree)?, workspace::ignored(worktree)?, workspace::to_ask(root, &worktree.repo, &layers, Script::Cleanup)?))
        };
        self.prepare(
            check,
            move |pane, (risk, ignored, ask), window, cx| {
                if risk.is_empty() && ignored.is_empty() {
                    return pane.discard_after_cleanup(risk, ask, delete, window, cx);
                }
                let branch = pane.worktree.as_ref().map(|worktree| worktree.branch.clone()).unwrap_or_default();
                let pane = cx.entity().downgrade();
                let pending = Rc::new(RefCell::new(Some((risk.clone(), ask))));
                // Ignored files are named, not compared: a build writes them all the time.
                let mut lost = risk.join("\n");
                if !ignored.is_empty() {
                    lost.push_str(&format!("\n\nIgnored files deleted with it:\n{}", ignored.join("\n")));
                }
                let lost = lost.trim_start().to_string();
                window.open_alert_dialog(cx, move |alert, _, _| {
                    let (pane, pending) = (pane.clone(), pending.clone());
                    alert
                        .title(format!("Discard {branch}?"))
                        .description(format!("This is lost with the worktree and its branch:\n\n{lost}"))
                        .ok_text("Discard")
                        .ok_variant(ButtonVariant::Danger)
                        .show_cancel(true)
                        .on_ok(move |_, window, cx| {
                            let pending = pending.borrow_mut().take();
                            let pane = pane.clone();
                            // Deferred, so the cleanup question opens after this dialog has closed.
                            window.defer(cx, move |window, cx| {
                                if let Some((risk, ask)) = pending {
                                    let _ = pane.update(cx, |pane, cx| pane.discard_after_cleanup(risk, ask, delete, window, cx));
                                }
                            });
                            true
                        })
                });
            },
            window,
            cx,
        );
    }

    fn discard_after_cleanup(&mut self, confirmed: Vec<String>, ask: Option<Ask>, delete: bool, window: &mut Window, cx: &mut Context<DiffPane>) {
        self.after_cleanup(ask, window, cx, move |pane, consent, window, cx| {
            let (busy, layers) = (pane.session.read(cx).busy_elsewhere(), pane.session.read(cx).layers());
            pane.run(
                move |worktree, root| match workspace::not_in_use(worktree, &busy, false).and_then(|()| workspace::discard(worktree, &confirmed, consent.as_deref(), root, &layers))? {
                    Discard::Removed(notice) => Ok(Done::Removed { repo: worktree.repo.clone(), notice, delete }),
                    Discard::Confirm(_) => Err("More changed since you confirmed; discard again to see it.".into()),
                },
                window,
                cx,
            )
        });
    }

    /// Delete on a session in an ADE worktree: the Discard flow, then the session goes. The worktree is read here, as
    /// the pane of a session just shown has not read it yet.
    pub fn discard_for_delete(&mut self, window: &mut Window, cx: &mut Context<DiffPane>) {
        let cwd = PathBuf::from(&self.session.read(cx).meta.cwd);
        let read = cx.background_spawn(async move { Worktree::of(&cwd) });
        cx.spawn_in(window, async move |this, cx| {
            let worktree = read.await;
            let _ = this.update_in(cx, |this, window, cx| match worktree {
                Ok(worktree) => {
                    this.worktree = Some(worktree);
                    this.discard(true, window, cx);
                }
                Err(error) => {
                    this.error = Some(error.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Merges into the start-from branch; a worktree that cannot merge says so before the cleanup script is asked about.
    fn merge(&mut self, window: &mut Window, cx: &mut Context<DiffPane>) {
        let (busy, layers) = (self.session.read(cx).busy_elsewhere(), self.session.read(cx).layers());
        let check = move |worktree: &Worktree, root: &Path| {
            workspace::merge_check(worktree, &layers)?;
            workspace::not_in_use(worktree, &busy, true)?;
            workspace::to_ask(root, &worktree.repo, &layers, Script::Cleanup)
        };
        self.prepare(
            check,
            |pane, ask, window, cx| {
                pane.after_cleanup(ask, window, cx, |pane, consent, window, cx| {
                    let (busy, layers) = (pane.session.read(cx).busy_elsewhere(), pane.session.read(cx).layers());
                    pane.run(
                        move |worktree, root| {
                            workspace::not_in_use(worktree, &busy, true)?;
                            Ok(Done::Removed { repo: worktree.repo.clone(), notice: workspace::merge(worktree, consent.as_deref(), root, &layers)?, delete: false })
                        },
                        window,
                        cx,
                    )
                })
            },
            window,
            cx,
        );
    }

    /// Asks about an unapproved cleanup script, then calls `then` with the approved text; Cancel stops the action.
    fn after_cleanup(&mut self, ask: Option<Ask>, window: &mut Window, cx: &mut Context<DiffPane>, then: impl FnOnce(&mut DiffPane, Option<String>, &mut Window, &mut Context<DiffPane>) + 'static) {
        let Some(ask) = ask else { return then(self, None, window, cx) };
        let pane = cx.entity().downgrade();
        ask_to_run(ask, "before a worktree is removed", true, window, cx, move |consent, window, cx| {
            let _ = pane.update(cx, |pane, cx| then(pane, consent, window, cx));
        });
    }

    fn add_comment(&mut self, range: DiffLineRange, window: &mut Window, cx: &mut Context<DiffPane>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Comment for the agent"));
        input.update(cx, |input, cx| input.focus(window, cx));
        let commit = cx.subscribe(&input, |this: &mut DiffPane, input, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::PressEnter { .. }) {
                return;
            }
            let text = input.read(cx).value().trim().to_string();
            let Some((range, ..)) = this.draft.take() else { return };
            if !text.is_empty() {
                let comment = Comment { path: range.path().to_string(), start: range.start(), end: range.end(), removed: range.side() == DiffSide::Original, text };
                this.session.update(cx, |session, _| session.comments.push(comment));
            }
            cx.notify();
        });
        self.draft = Some((range, input, commit));
        cx.notify();
    }

    /// Asks the session's agent in a side turn for a commit message of the worktree's changes.
    fn write_message(&mut self, window: &mut Window, cx: &mut Context<DiffPane>) {
        let Some(worktree) = self.worktree.clone() else { return };
        let session = self.session.read(cx);
        let (agent, cwd) = (session.launch(), session.meta.cwd.clone());
        self.writing = true;
        let changes = cx.background_spawn(async move { review::summary(&worktree) });
        cx.spawn_in(window, async move |this, cx| {
            let reply = match changes.await {
                Ok(changes) => {
                    let ask = format!("Reply with only a git commit message for these changes: a subject line of at most 72 characters, then a blank line and a short body if needed.\n\n{changes}");
                    crate::session::side_turn(&agent, &cwd, ask, cx.background_executor().timer(crate::session::SIDE_TURN_LIMIT)).await
                }
                Err(error) => Err(error),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.writing = false;
                match reply {
                    Ok(message) => this.message.update(cx, |input, cx| input.set_value(message.trim().to_string(), window, cx)),
                    Err(error) => this.error = Some(format!("No commit message: {error}").into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens a pull request of the pushed branch, a draft when `draft`, its title and body written by the session's
    /// agent in a side turn.
    fn create_pr(&mut self, draft: bool, window: &mut Window, cx: &mut Context<DiffPane>) {
        if !self.can_act(cx) {
            return;
        }
        let Some(worktree) = self.worktree.clone() else { return };
        let session = self.session.read(cx);
        let (agent, cwd, gh) = (session.launch(), session.meta.cwd.clone(), self.gh.clone());
        self.acting = true;
        let summary = cx.background_spawn({
            let worktree = worktree.clone();
            async move { review::pr_summary(&worktree) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let ask = |summary: String| {
                format!("Reply with only a pull request description for this branch: a title of at most 72 characters on the first line, then a blank line and a Markdown body.\n\n{summary}")
            };
            let text = match summary.await {
                Ok(summary) => {
                    let deadline = cx.background_executor().timer(crate::session::SIDE_TURN_LIMIT);
                    crate::session::side_turn(&agent, &cwd, ask(summary), deadline).await.and_then(|reply| workspace::pr_text(&reply))
                }
                Err(error) => Err(error),
            };
            let opened = match text {
                Ok((title, body)) => cx.background_spawn(async move { workspace::create_pr(&worktree, &gh, &title, &body, draft) }).await,
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                this.acting = false;
                match opened {
                    Ok(url) => this.pr = Some(url.into()),
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn send_comments(&mut self, cx: &mut Context<DiffPane>) {
        if !self.can_act(cx) {
            return;
        }
        let comments = self.session.update(cx, |session, _| std::mem::take(&mut session.comments));
        cx.emit(DiffPaneEvent::Prompt(review::comments_prompt(&comments)));
        cx.notify();
    }

    fn render_toolbar(&self, cx: &mut Context<DiffPane>) -> impl IntoElement {
        let range = self.worktree.as_ref().map(|worktree| self.render_range(worktree, cx));
        let theme = cx.theme();
        let files = self.state.read(cx).files();
        let (added, removed) = files.iter().fold((0, 0), |(added, removed), file| (added + file.additions(), removed + file.deletions()));
        let mut summary = match files.len() {
            0 => "No changes".to_string(),
            1 => format!("1 file +{added} -{removed}"),
            count => format!("{count} files +{added} -{removed}"),
        };
        if !self.conflicts.is_empty() {
            summary.push_str(&format!(", {} conflicted", self.conflicts.len()));
        }
        if self.omitted > 0 {
            summary.push_str(&format!(", {} untracked not shown: too many or too large", self.omitted));
        }
        let summary = SharedString::from(summary);
        let tip = summary.clone();
        let comments = self.session.read(cx).comments.len();
        let idle = self.can_act(cx);
        let pane = cx.entity().downgrade();
        let target = self.worktree.as_ref().map(|worktree| worktree.start_from.clone()).unwrap_or_default();
        let more = ui::icon_button("diff-more", Variant::Ghost, IconName::Ellipsis, "More actions").dropdown_menu(move |menu, _, _| {
            let (merge, discard) = (pane.clone(), pane.clone());
            menu.item(PopupMenuItem::new(format!("Merge into {target}, then remove the worktree")).icon(AppIcon::GitMerge).disabled(!idle).on_click(move |_, window, cx| {
                let _ = merge.update(cx, |pane, cx| pane.merge(window, cx));
            }))
            .item(PopupMenuItem::new("Discard the worktree").icon(IconName::Delete).danger().disabled(!idle).on_click(move |_, window, cx| {
                let _ = discard.update(cx, |pane, cx| pane.discard(false, window, cx));
            }))
        });
        // As T3 Code's diff toolbar: what is compared, then the view toggles as icons.
        h_flex()
            .flex_wrap()
            .min_h(TOOLBAR)
            .gap_1()
            .px_2()
            .text_size(TEXT)
            .child(
                div()
                    .id("diff-summary")
                    .test_support()
                    .flex_none()
                    .min_w(SUMMARY_MIN)
                    .max_w(SUMMARY_MAX)
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                    .child(summary),
            )
            .map(|this| match range {
                Some(range) => this.child(range),
                None => this.child(div().flex_1()),
            })
            .when(comments > 0, |this| {
                this.child(
                    ui::button("diff-send-comments", Variant::Primary, if comments == 1 { "Send 1 comment".to_string() } else { format!("Send {comments} comments") })
                        .disabled(!idle)
                        .on_click(cx.listener(|this, _, _, cx| this.send_comments(cx))),
                )
            })
            .child(self.render_view_toggles(more, cx))
    }

    /// The toolbar's icon buttons side by side without a gap, so five 36 px buttons keep the toolbar on one line in a 400 pt panel.
    fn render_view_toggles(&self, more: impl IntoElement, cx: &mut Context<DiffPane>) -> impl IntoElement {
        let made_by_ade = self.worktree.as_ref().is_some_and(Worktree::made_by_ade);
        let split = self.state.read(cx).mode() == DiffMode::Split;
        h_flex()
            .flex_none()
            .child(ui::icon_button("diff-find", Variant::Ghost, IconName::Search, "Find in diff").selected(self.finding).on_click(cx.listener(|this, _, window, cx| {
                this.finding = !this.finding;
                if this.finding {
                    this.find.update(cx, |find, cx| find.focus(window, cx));
                }
                cx.notify();
            })))
            .child(ui::icon_button("diff-refresh", Variant::Ghost, IconName::RefreshCw, "Refresh").disabled(self.reading).on_click(cx.listener(|this, _, _, cx| this.refresh(cx))))
            .child(ui::icon_button("diff-split", Variant::Ghost, IconName::PanelRight, "Side by side").selected(split).on_click(cx.listener(move |this, _, _, cx| {
                let mode = if split { DiffMode::Unified } else { DiffMode::Split };
                this.state.update(cx, |state, cx| state.set_mode(mode, cx));
            })))
            .child(ui::icon_button("diff-whitespace", Variant::Ghost, IconName::Eye, "Mark tabs and trailing whitespace").selected(self.whitespace).on_click(cx.listener(|this, _, _, cx| {
                this.whitespace = !this.whitespace;
                cx.notify();
            })))
            .when(made_by_ade, |this| this.child(more))
    }

    /// The base picker, an arrow and the branch it is compared with, as T3 Code's `main -> origin/main`.
    fn render_range(&self, worktree: &Worktree, cx: &mut Context<DiffPane>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let label = self.against.clone().unwrap_or_else(|| "start".into());
        let (against, refs, pane) = (self.against.clone(), self.refs.clone(), cx.entity().downgrade());
        // Small, as the toolbar's icon buttons: @rokartur/ui's sm control, 36 px with 10 px padding.
        let base = ui::button("diff-base", Variant::Ghost, label).h(CONTROL_SMALL).px_2p5().tooltip("The ref the diff is taken against; by default the commit the session started from").dropdown_menu(
            move |menu, _, _| {
                let pick = |label: String, choice: Option<String>| {
                    let pane = pane.clone();
                    PopupMenuItem::new(label).checked(against == choice).on_click(move |_, _, cx| {
                        let _ = pane.update(cx, |pane, cx| pane.set_base(choice.clone(), cx));
                    })
                };
                let mut menu = menu.item(pick("Start commit".into(), None)).separator();
                for reference in refs.iter().take(BASE_REFS) {
                    menu = menu.item(pick(reference.clone(), Some(reference.clone())));
                }
                menu
            },
        );
        let head = if worktree.branch.is_empty() {
            div().id("detached-head").test_support().child(ui::Badge::new(Tone::Warning, "Detached HEAD")).into_any_element()
        } else {
            div().id("diff-target").test_support().flex_1().min_w_0().truncate().child(worktree.branch.clone()).into_any_element()
        };
        // A zero basis, so the toolbar keeps one line in a 400 pt panel and the branch truncates instead.
        h_flex()
            .flex_1()
            .min_w(RANGE_MIN)
            .overflow_hidden()
            .gap_1()
            .text_color(theme.muted_foreground)
            .child(div().flex_none().child(base))
            .child(Icon::new(IconName::ArrowRight).size_3().flex_none())
            .child(head)
    }

    /// Find in the diff, shown from the toolbar's search button or while it holds text.
    fn render_find(&self, cx: &mut Context<DiffPane>) -> impl IntoElement {
        let theme = cx.theme();
        let found = match (self.current, self.matches.len()) {
            (_, 0) => String::new(),
            (Some(at), count) => format!("{}/{count}", at + 1),
            (None, count) => format!("{count}"),
        };
        h_flex()
            .gap_1()
            .px_2()
            .pb_1()
            .text_size(TEXT)
            .child(div().flex_1().min_w_0().child(ui::input(&self.find)))
            .child(div().id("diff-found").test_support().flex_none().w(FOUND_WIDTH).text_right().text_xs().text_color(theme.muted_foreground).child(found))
    }

    /// The changed files as a tree: status, lines added and removed, and a box that stages or unstages all of a file's
    /// uncommitted changes. A click on a file scrolls the diff to it.
    fn render_tree(&self, cx: &mut Context<DiffPane>) -> impl IntoElement {
        let idle = self.can_act(cx);
        let theme = cx.theme().clone();
        let changed = Rc::new(self.changed.clone());
        let pane = cx.entity().downgrade();
        let files = tree(&self.tree, move |ix, entry, selected, _, _| {
            let item = entry.item();
            let row = ListItem::new(ix).selected(selected).h(TREE_ROW).pl(px(10. + 18. * entry.depth() as f32));
            let label = div().flex_1().min_w_0().truncate().child(item.label.clone());
            let Some(file) = changed.get(item.id.as_str()) else {
                let icon = if entry.is_expanded() { IconName::FolderOpen } else { IconName::FolderClosed };
                return row.child(h_flex().w_full().gap_1p5().text_size(TEXT).child(Icon::new(icon).size_4().text_color(theme.muted_foreground)).child(label));
            };
            let (letter, color) = match file.status {
                _ if file.conflict => ("U", theme.danger),
                DiffFileStatus::Added => ("A", theme.success),
                DiffFileStatus::Deleted => ("D", theme.danger),
                DiffFileStatus::Renamed => ("R", theme.info),
                _ => ("M", theme.warning),
            };
            let path = item.id.to_string();
            let mut content = h_flex()
                .w_full()
                .gap_1p5()
                .text_size(TEXT)
                .child(div().w_3().flex_none().text_xs().font_weight(FontWeight::MEDIUM).text_color(color).child(letter))
                .child(label)
                .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(format!("+{} -{}", file.added, file.removed)));
            if let Some((ix, staged)) = file.stage {
                let (pane, path) = (pane.clone(), path.clone());
                content = content.child(Checkbox::new(("stage", ix)).checked(staged).disabled(!idle).accessibility_label(format!("Stage {path}")).on_click(move |checked, window, cx| {
                    let (path, checked) = (path.clone(), *checked);
                    let _ = pane.update(cx, |pane, cx| pane.run(move |worktree, _| workspace::stage(worktree, &path, checked).map(|()| Done::Refresh), window, cx));
                }));
            }
            let pane = pane.clone();
            row.child(content).on_click(move |_, _, cx| {
                let _ = pane.update(cx, |pane, cx| pane.state.update(cx, |state, cx| state.scroll_to_file(&path, cx)));
            })
        });
        div().id("diff-files").flex_none().h(TREE_ROW * self.tree_rows.min(TREE_ROWS) as f32).child(files)
    }

    /// The message, Write, and one split button whose main action follows the state: commit, then push, then open a
    /// pull request; its menu holds every git action.
    fn render_git(&self, cx: &mut Context<DiffPane>) -> impl IntoElement {
        let has_branch = self.worktree.as_ref().is_some_and(|worktree| !worktree.branch.is_empty());
        let protected = self.worktree.as_ref().is_some_and(|worktree| workspace::protected(&worktree.branch));
        let idle = self.can_act(cx);
        let staged = self.files.iter().any(|(_, staged)| *staged);
        let changed = !self.files.is_empty();
        let can_push = has_branch && !protected;
        let can_open_pr = self.pushed && self.pr.is_none();
        let main = if changed {
            let all = !staged;
            ui::button("diff-commit", Variant::Secondary, if all { "Commit all" } else { "Commit" }).on_click(cx.listener(move |this, _, window, cx| this.commit_with(all, window, cx)))
        } else if can_push && !self.pushed {
            ui::button("diff-push", Variant::Secondary, "Push").on_click(cx.listener(|this, _, window, cx| this.push(false, window, cx)))
        } else if can_open_pr {
            ui::button("diff-create-pr", Variant::Secondary, "Create PR").tooltip("The agent writes the title and body").on_click(cx.listener(|this, _, window, cx| this.create_pr(false, window, cx)))
        } else if let Some(url) = self.pr.clone() {
            ui::button("diff-open-pr", Variant::Secondary, "Open PR").tooltip(url.clone()).on_click(move |_, _, cx| cx.open_url(&url))
        } else {
            ui::button("diff-commit", Variant::Secondary, "Commit all").disabled(true)
        };
        let pane = cx.entity().downgrade();
        let git = DropdownButton::new("diff-git").button(main.disabled(!idle)).menu_accessibility_label("Git actions").dropdown_menu(move |menu, _, _| {
            let item = |label: &'static str, icon: Icon, enabled: bool, action: fn(&mut DiffPane, &mut Window, &mut Context<DiffPane>)| {
                let pane = pane.clone();
                PopupMenuItem::new(label).icon(icon).disabled(!idle || !enabled).on_click(move |_, window, cx| {
                    let _ = pane.update(cx, |pane, cx| action(pane, window, cx));
                })
            };
            menu.item(item("Commit staged", AppIcon::GitCommit.into(), staged, |pane, window, cx| pane.commit_with(false, window, cx)))
                .item(item("Commit all", AppIcon::GitCommit.into(), changed, |pane, window, cx| pane.commit_with(true, window, cx)))
                .item(item("Push", IconName::ArrowUp.into(), can_push, |pane, window, cx| pane.push(false, window, cx)))
                .item(item("Create PR", AppIcon::GitPullRequest.into(), can_open_pr, |pane, window, cx| pane.create_pr(false, window, cx)))
                .item(item("Create draft PR", AppIcon::GitPullRequest.into(), can_open_pr, |pane, window, cx| pane.create_pr(true, window, cx)))
        });
        h_flex()
            .gap_1()
            .px_2()
            .py_1()
            .child(div().flex_1().min_w_0().child(ui::input(&self.message)))
            .child(
                ui::button("diff-write-message", Variant::Ghost, "Write")
                    .tooltip("The agent writes the message")
                    .disabled(!idle || self.writing)
                    .on_click(cx.listener(|this, _, window, cx| this.write_message(window, cx))),
            )
            .child(git)
            .when(self.offer_force && !protected, |this| {
                this.child(
                    ui::danger_button("diff-force-push", "Force push", cx)
                        .disabled(!idle)
                        .tooltip("Replace the remote branch, unless it moved since the last fetch")
                        .on_click(cx.listener(|this, _, window, cx| this.push(true, window, cx))),
                )
            })
    }
}

/// The "Open in" menu: each editor and terminal installed, and the file manager, opened on `path`.
pub fn open_in(path: PathBuf) -> impl IntoElement {
    // 8 px, not the kit's 10: in the details card the label lines up with the rows that sit a `gap_2` after their icon.
    ui::button("diff-open-in", Variant::Ghost, "Open in").px_2().dropdown_menu(move |menu, _, _| {
        let mut menu = menu;
        for (label, command) in workspace::openers(&path, &workspace::application_dirs()) {
            menu = menu.item(PopupMenuItem::new(label).icon(IconName::ExternalLink).on_click(move |_, _, cx| {
                let command = command.clone();
                cx.background_spawn(async move {
                    if let Err(error) = workspace::launch(&command) {
                        eprintln!("ade: {error}");
                    }
                })
                .detach();
            }));
        }
        menu
    })
}

fn image(path: &str, bytes: Option<Vec<u8>>) -> Option<Arc<Image>> {
    let format = ImageFormat::from_mime_type(crate::session::image_mime(path)?)?;
    Some(Arc::new(Image::from_bytes(format, bytes?)))
}

impl Render for DiffPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<DiffPane>) -> impl IntoElement {
        if std::mem::take(&mut self.committed) {
            self.message.update(cx, |input, cx| input.set_value("", window, cx));
        }
        let theme = cx.theme().clone();
        let mut markers = Vec::new();
        for (path, lines) in &self.agent_lines {
            for line in lines {
                let id = SharedString::from(format!("agent-{path}-{line}"));
                markers.push(DiffGutterMarker::new(id, DiffLinePosition::new(path.clone(), DiffSide::Modified, *line)).with_label("Written by the agent"));
            }
        }
        let comments = self.session.read(cx).comments.clone();
        // A comment is annotation `ix`; the draft comes after them, at `comments.len()`.
        let mut annotations = Vec::new();
        for (ix, comment) in comments.iter().enumerate() {
            let side = if comment.removed { DiffSide::Original } else { DiffSide::Modified };
            annotations.push(DiffAnnotation::line(("comment", ix), DiffLinePosition::new(comment.path.clone(), side, comment.end)));
        }
        if let Some((range, ..)) = &self.draft {
            annotations.push(DiffAnnotation::line(("comment", comments.len()), DiffLinePosition::new(range.path().clone(), range.side(), range.end())));
        }
        let texts: Vec<SharedString> = comments.iter().map(|comment| comment.text.clone().into()).collect();
        let draft = self.draft.as_ref().map(|(_, input, _)| input.clone());
        let muted = theme.muted_foreground;
        let accent = theme.primary;
        let pane = cx.entity().downgrade();
        let mut highlights = Vec::new();
        if self.whitespace {
            for (position, span) in whitespace_spans(self.state.read(cx).files()) {
                highlights.push(DiffSpanHighlight::new(position, span).with_background(theme.danger.opacity(0.25)));
            }
        }
        for (ix, (position, span)) in self.matches.iter().enumerate() {
            let highlight = DiffSpanHighlight::new(position.clone(), span.clone());
            highlights.push(if self.current == Some(ix) { highlight.with_background(theme.warning.opacity(0.6)) } else { highlight });
        }
        let diff = Diff::new(&self.state)
            .flex_1()
            .min_h_0()
            .gutter_markers(markers)
            .span_highlights(highlights)
            .render_gutter_marker(move |marker, _, _| {
                div()
                    .id(marker.id().clone())
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("Written by the agent").build(window, cx))
                    .child(div().size(px(6.)).rounded_full().bg(accent))
            })
            .render_header_suffix(|file, _, _| {
                let path = file.path().clone();
                ui::button(SharedString::from(format!("diff-edit-{path}")), Variant::Ghost, "Edit")
                    .xsmall()
                    .tooltip("Edit the file in the Files tab")
                    .on_click(move |_, window, cx| window.dispatch_action(Box::new(crate::ui::files::OpenFile { path: path.clone(), line: 0 }), cx))
            })
            .annotations(annotations)
            .render_annotation(move |annotation, _, _| {
                let ElementId::NamedInteger(_, ix) = annotation.id() else { return div().into_any_element() };
                let ix = *ix as usize;
                let body = match (texts.get(ix), &draft) {
                    (Some(text), _) => div().text_size(TEXT).child(text.clone()).into_any_element(),
                    (None, Some(input)) => ui::input(input).into_any_element(),
                    (None, None) => div().into_any_element(),
                };
                let pane = pane.clone();
                h_flex()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .child(div().flex_1().min_w_0().child(body))
                    .child(ui::button(("remove-comment", ix), Variant::Ghost, "Remove").on_click(move |_, _, cx| {
                        let _ = pane.update(cx, |pane, cx| {
                            let removed = pane.session.update(cx, |session, _| (ix < session.comments.len()).then(|| session.comments.remove(ix)));
                            if removed.is_none() {
                                pane.draft = None;
                            }
                            cx.notify();
                        });
                    }))
                    .into_any_element()
            })
            .on_add_annotation(cx.listener(|this, range: &DiffLineRange, window, cx| this.add_comment(range.clone(), window, cx)));
        let images = self.images.iter().map(|(path, before, after)| {
            let side = |label: &'static str, image: &Option<Arc<Image>>| {
                v_flex().flex_1().min_w_0().gap_1().child(div().text_xs().text_color(muted).child(label)).child(match image {
                    Some(image) => img(image.clone()).max_h(px(200.)).into_any_element(),
                    None => div().text_xs().text_color(muted).child("None").into_any_element(),
                })
            };
            v_flex().gap_1().px_2().py_1().child(div().text_size(TEXT).child(path.clone())).child(h_flex().gap_2().child(side("Before", before)).child(side("After", after)))
        });
        if self.outside_repo {
            let empty = ui::EmptyState::new("diff-no-repo", IconName::Folder, "No repository").description("This folder is not in a git repository, so there is no diff.");
            return v_flex().id("diff-pane").size_full().justify_center().child(empty);
        }
        v_flex()
            .id("diff-pane")
            .size_full()
            .child(self.render_toolbar(cx))
            .when(self.finding || !self.find.read(cx).value().is_empty(), |this| this.child(self.render_find(cx)))
            .when_some(self.error.clone(), |this, error| this.child(div().px_2().py_1().child(ui::Alert::new("diff-error", Tone::Danger, error))))
            .when(!self.changed.is_empty(), |this| this.child(self.render_tree(cx)))
            .child(diff)
            .children(images)
            .when(self.worktree.is_some(), |this| this.child(self.render_git(cx)))
    }
}

/// A character span on one line of the diff: the unit of a span highlight.
type Span = (DiffLinePosition, Range<usize>);

/// The whitespace a reader cannot see: each tab, and each run of spaces or tabs that ends a line.
fn whitespace_spans(files: &[DiffFile]) -> Vec<Span> {
    let mut spans = Vec::new();
    for file in files {
        for (position, text) in file.source_lines() {
            let trailing = text.trim_end_matches([' ', '\t']).len();
            for (at, _) in text[..trailing].match_indices('\t') {
                spans.push((position.clone(), at..at + 1));
            }
            if trailing < text.len() {
                spans.push((position, trailing..text.len()));
            }
        }
    }
    spans
}

/// Each place `query` occurs in the diff's lines, ASCII letters matched in either case, in diff order.
fn find_spans(files: &[DiffFile], query: &str) -> Vec<Span> {
    if query.is_empty() {
        return Vec::new();
    }
    // ASCII-only lowering keeps every byte offset, so a match in the lowered line is a span of the line itself.
    let query = query.to_ascii_lowercase();
    let mut spans = Vec::new();
    for file in files {
        for (position, text) in file.source_lines() {
            for (at, _) in text.to_ascii_lowercase().match_indices(&query) {
                spans.push((position.clone(), at..at + query.len()));
            }
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui_kit::component::WindowExt as _;
    use gpui_kit::component::diff::DiffFileStatus;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, Entity, TestAppContext, px, size};

    use super::{DiffFile, DiffPane, Span, find_spans, whitespace_spans};
    use crate::event::Event;
    use crate::review::{self, Comment};
    use crate::session::Session;
    use crate::store::Store;
    use crate::workspace;
    use crate::workspace::test_support::{app_root, new_worktree, repo, wait_for};

    /// A pane in a window on a session working in `cwd`, read once.
    fn pane_on(repo: &Path, cwd: &Path, cx: &mut TestAppContext) -> (Entity<DiffPane>, Entity<Session>, gpui_kit::AnyWindowHandle) {
        pane_in(Rc::new(RefCell::new(Store::open(&repo.parent().unwrap().join("store")).unwrap())), repo, cwd, cx)
    }

    fn pane_in(store: Rc<RefCell<Store>>, repo: &Path, cwd: &Path, cx: &mut TestAppContext) -> (Entity<DiffPane>, Entity<Session>, gpui_kit::AnyWindowHandle) {
        let meta = Session::new_meta(&cwd.to_string_lossy(), vec!["/nonexistent/agent".into()]);
        let (mut pane, mut session) = (None, None);
        let root = app_root(repo);
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let opened = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let view = cx.new(|cx| DiffPane::new(opened.clone(), root, window, cx));
            (pane, session) = (Some(view.clone()), Some(opened));
            gpui_kit::base::Root::new(view, window, cx)
        });
        let pane = pane.unwrap();
        settle(&pane, cx);
        (pane, session.unwrap(), window.into())
    }

    fn settle(pane: &Entity<DiffPane>, cx: &mut TestAppContext) {
        wait_for("the pane", || {
            cx.run_until_parked();
            pane.read_with(cx, |pane, _| !pane.reading && !pane.acting)
        });
    }

    #[test]
    fn whitespace_marks_tabs_and_trailing_runs_and_find_matches_either_case() {
        let patch = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,2 @@\n-Old line\n+\tnew Line  \n+old\n";
        let files = DiffFile::parse(patch).unwrap();
        let shown = |spans: Vec<Span>| -> Vec<(bool, usize, std::ops::Range<usize>)> {
            spans.into_iter().map(|(position, span)| (position.side() == gpui_kit::component::diff::DiffSide::Modified, position.line(), span)).collect()
        };
        assert_eq!(shown(whitespace_spans(&files)), [(true, 1, 0..1), (true, 1, 9..11)]);
        assert_eq!(shown(find_spans(&files, "LINE")), [(false, 1, 4..8), (true, 1, 5..9)]);
        assert_eq!(shown(find_spans(&files, "old")), [(false, 1, 0..3), (true, 2, 0..3)]);
        assert!(find_spans(&files, "").is_empty());
    }

    #[gpui_kit::test]
    fn a_folder_outside_any_repository_shows_no_error(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-no-repo");
        let folder = repo.parent().unwrap().join("plain");
        std::fs::create_dir_all(&folder).unwrap();
        let (pane, _, _) = pane_on(&repo, &folder, cx);
        pane.read_with(cx, |pane, _| assert!(pane.outside_repo && pane.error.is_none(), "{:?}", pane.error));
    }

    #[gpui_kit::test]
    fn the_pane_lists_the_worktrees_changes_and_marks_the_agents_lines(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("README.md"), "one\nagent\ntwo\n").unwrap();
        let (pane, session, _) = pane_on(&repo, &worktree.path, cx);
        session.update(cx, |session, cx| session.push(vec![review::wrote(&worktree.path.join("README.md"), "one\ntwo\n", "one\nagent\ntwo\n")], cx));
        settle(&pane, cx);
        pane.read_with(cx, |pane, cx| {
            let paths: Vec<String> = pane.state.read(cx).files().iter().map(|file| file.path().to_string()).collect();
            assert_eq!(paths, ["README.md"]);
            assert_eq!(pane.agent_lines["README.md"], [2]);
        });
    }

    #[gpui_kit::test]
    fn nothing_is_merged_discarded_or_sent_while_the_agents_turn_runs(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-working");
        let worktree = new_worktree(&repo, "s1");
        let (pane, session, window) = pane_on(&repo, &worktree.path, cx);
        session.update(cx, |session, cx| {
            session.comments.push(Comment { path: "README.md".into(), start: 1, end: 1, removed: false, text: "x".into() });
            session.push(vec![Event::TurnStart], cx);
        });
        cx.update_window(window, |_, window, cx| {
            pane.update(cx, |pane, cx| {
                pane.discard(false, window, cx);
                pane.merge(window, cx);
                pane.send_comments(cx);
            })
        })
        .unwrap();
        settle(&pane, cx);
        assert!(worktree.path.exists());
        assert_eq!(session.read_with(cx, |session, _| session.comments.len()), 1);
    }

    #[gpui_kit::test]
    fn a_dirty_merge_is_refused_before_the_cleanup_script_is_asked_about(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-merge-dirty");
        std::fs::write(repo.join("agent.json"), r#"{"scripts": {"cleanup": "true"}}"#).unwrap();
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("dirty.txt"), "x").unwrap();
        let (pane, _, window) = pane_on(&repo, &worktree.path, cx);
        cx.update_window(window, |_, window, cx| pane.update(cx, |pane, cx| pane.merge(window, cx))).unwrap();
        settle(&pane, cx);
        assert!(!cx.update_window(window, |_, window, cx| window.has_active_dialog(cx)).unwrap());
        assert!(pane.read_with(cx, |pane, _| pane.error.as_ref().is_some_and(|error| error.contains("uncommitted"))));
    }

    #[gpui_kit::test]
    fn a_discard_asks_first_when_it_would_delete_ignored_files(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("ade-m3-pane-ignored");
        std::fs::write(repo.join(".gitignore"), ".env\n").unwrap();
        workspace::test_support::commit_all(&repo, "ignore");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join(".env"), "KEY=1").unwrap();
        let (pane, _, window) = pane_on(&repo, &worktree.path, cx);
        cx.update_window(window, |_, window, cx| pane.update(cx, |pane, cx| pane.discard(false, window, cx))).unwrap();
        settle(&pane, cx);
        assert!(cx.update_window(window, |_, window, cx| window.has_active_dialog(cx)).unwrap(), "the discard did not ask");
        assert!(worktree.path.join(".env").exists());
    }

    #[gpui_kit::test]
    fn escape_on_the_cleanup_question_cancels_the_discard(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-escape");
        std::fs::write(repo.join("agent.json"), r#"{"scripts": {"cleanup": "true"}}"#).unwrap();
        let worktree = new_worktree(&repo, "s1");
        let (pane, _, window) = pane_on(&repo, &worktree.path, cx);
        cx.update_window(window, |_, window, cx| pane.update(cx, |pane, cx| pane.discard(false, window, cx))).unwrap();
        settle(&pane, cx);
        cx.update_window(window, |_, window, cx| {
            assert!(window.has_active_dialog(cx));
            window.render_frame(cx);
            window.press("escape", cx);
        })
        .unwrap();
        settle(&pane, cx);
        assert!(!cx.update_window(window, |_, window, cx| window.has_active_dialog(cx)).unwrap());
        assert!(worktree.path.exists(), "Escape went on with the discard");
        assert!(!workspace::approved(&app_root(&repo), &repo, "true").unwrap());
    }

    #[gpui_kit::test]
    fn a_failed_approval_shows_in_the_pane(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-approval-fails");
        std::fs::write(repo.join("agent.json"), r#"{"scripts": {"cleanup": "true"}}"#).unwrap();
        let worktree = new_worktree(&repo, "s1");
        let (pane, _, window) = pane_on(&repo, &worktree.path, cx);
        cx.update_window(window, |_, window, cx| pane.update(cx, |pane, cx| pane.discard(false, window, cx))).unwrap();
        settle(&pane, cx);
        // The approvals file cannot be written: its place is a directory.
        std::fs::create_dir_all(app_root(&repo).join("script-approvals.json.tmp")).unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-run", cx);
        })
        .unwrap();
        settle(&pane, cx);
        let error = pane.read_with(cx, |pane, _| pane.error.clone()).unwrap_or_default();
        assert!(error.contains("script-approvals.json"), "{error}");
        assert!(worktree.path.exists());
    }

    #[gpui_kit::test]
    fn refreshes_asked_for_during_a_read_run_once_after_it_and_an_action_stays_guarded(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-acting");
        let worktree = new_worktree(&repo, "s1");
        let (pane, _, _) = pane_on(&repo, &worktree.path, cx);
        pane.update(cx, |pane, cx| {
            pane.acting = true;
            for _ in 0..3 {
                pane.refresh(cx);
            }
            assert!(pane.reading && pane.pending, "a refresh during a read started a second read");
        });
        std::fs::write(worktree.path.join("late.txt"), "x").unwrap();
        wait_for("the refreshes", || {
            cx.run_until_parked();
            pane.read_with(cx, |pane, _| !pane.reading && !pane.pending)
        });
        assert!(pane.read_with(cx, |pane, _| pane.acting), "the refresh ended the action's guard");
        assert!(pane.read_with(cx, |pane, cx| pane.state.read(cx).files().iter().any(|file| file.path() == "late.txt")), "the pending refresh did not run");
    }

    #[gpui_kit::test]
    fn comments_live_on_the_session_and_keep_the_side_they_were_made_on(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-comments");
        let worktree = new_worktree(&repo, "s1");
        let (pane, session, window) = pane_on(&repo, &worktree.path, cx);
        let range = gpui_kit::component::diff::DiffLineRange::new("README.md", gpui_kit::component::diff::DiffSide::Original, 2, 2);
        cx.update_window(window, |_, window, cx| {
            pane.update(cx, |pane, cx| pane.add_comment(range, window, cx));
            let input = pane.read(cx).draft.as_ref().unwrap().1.clone();
            input.update(cx, |input, cx| {
                input.set_value("keep it", window, cx);
                cx.emit(gpui_kit::component::input::InputEvent::PressEnter { secondary: false, shift: false });
            });
        })
        .unwrap();
        cx.run_until_parked();
        let comments = session.read_with(cx, |session, _| session.comments.clone());
        assert_eq!(comments, [Comment { path: "README.md".into(), start: 2, end: 2, removed: true, text: "keep it".into() }]);
    }
    #[gpui_kit::test]
    fn a_session_moved_to_another_folder_shows_its_changes(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-moved");
        let (pane, session, _) = pane_on(&repo, &repo.parent().unwrap().join("gone"), cx);
        assert!(pane.read_with(cx, |pane, _| pane.worktree.is_none() && pane.error.as_ref().is_some_and(|error| error.contains("missing"))));
        session.update(cx, |session, cx| session.move_to(repo.to_string_lossy().into_owned(), cx));
        settle(&pane, cx);
        assert!(pane.read_with(cx, |pane, _| pane.worktree.is_some() && pane.error.is_none()));
    }

    #[gpui_kit::test]
    fn a_worktree_another_sessions_turn_runs_in_is_not_discarded_but_a_stale_index_flag_does_not_block(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-busy");
        let worktree = new_worktree(&repo, "s1");
        let cwd = worktree.path.to_string_lossy().into_owned();
        let store = Rc::new(RefCell::new(Store::open(&repo.parent().unwrap().join("store")).unwrap()));
        let crashed = crate::store::SessionMeta { id: "crashed".into(), working: true, ..Session::new_meta(&cwd, Vec::new()) };
        store.borrow_mut().save_session(crashed).unwrap();
        let other = crate::store::SessionMeta { id: "other".into(), ..Session::new_meta(&cwd, Vec::new()) };
        let other = cx.new(|cx| Session::open(store.clone(), other, cx).unwrap());
        other.update(cx, |session, cx| session.push(vec![Event::TurnStart], cx));
        let (pane, _, window) = pane_in(store, &repo, &worktree.path, cx);
        let discard = |cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| pane.update(cx, |pane, cx| pane.discard(false, window, cx))).unwrap();
            settle(&pane, cx);
        };
        discard(cx);
        assert!(worktree.path.exists());
        let error = pane.read_with(cx, |pane, _| pane.error.clone()).unwrap_or_default();
        assert!(error.contains("Another session"), "{error}");

        other.update(cx, |session, cx| session.push(vec![Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }], cx));
        discard(cx);
        assert!(!worktree.path.exists(), "{:?}", pane.read_with(cx, |pane, _| pane.error.clone()));
    }
    #[gpui_kit::test]
    fn write_fills_the_commit_message_from_a_side_turn(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-write");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("new.txt"), "x").unwrap();
        let (pane, session, window) = pane_on(&repo, &worktree.path, cx);
        session.update(cx, |session, _| session.meta.command = crate::fake::command());
        cx.update_window(window, |_, window, cx| pane.update(cx, |pane, cx| pane.write_message(window, cx))).unwrap();
        wait_for("the side turn", || {
            cx.run_until_parked();
            pane.read_with(cx, |pane, _| !pane.writing)
        });
        let message = pane.read_with(cx, |pane, cx| pane.message.read(cx).value().to_string());
        assert_eq!(message, "chunk 0 chunk 1 chunk 2");
        assert!(session.read_with(cx, |session, _| session.records.is_empty()), "the side turn reached the thread");
    }
    #[cfg(unix)]
    #[gpui_kit::test]
    fn create_pr_sends_the_title_and_body_the_side_turn_wrote_to_gh(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-pr");
        let dir = repo.parent().unwrap().to_path_buf();
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("new.txt"), "x").unwrap();
        workspace::test_support::commit_all(&worktree.path, "Add new.txt");
        let agent = dir.join("pr-agent.sh");
        std::fs::write(
            &agent,
            r##"read -r line; printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r line; printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"fake"}}'
read -r line; printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"fake","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"# Add new.txt\n\n--why it is needed"}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
cat > /dev/null
"##,
        )
        .unwrap();
        let gh = dir.join("gh");
        std::fs::write(&gh, "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$(dirname \"$0\")/gh.argv\"\ncat > \"$(dirname \"$0\")/gh.stdin\"\necho https://example.test/pull/1\n").unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (pane, session, window) = pane_on(&repo, &worktree.path, cx);
        session.update(cx, |session, _| session.meta.command = vec!["sh".into(), agent.to_string_lossy().into_owned()]);
        pane.update(cx, |pane, _| (pane.pushed, pane.gh) = (true, gh.to_string_lossy().into_owned()));
        cx.update_window(window, |_, window, cx| pane.update(cx, |pane, cx| pane.create_pr(true, window, cx))).unwrap();
        wait_for("the pull request", || {
            cx.run_until_parked();
            pane.read_with(cx, |pane, _| !pane.acting)
        });
        let (pr, error) = pane.read_with(cx, |pane, _| (pane.pr.clone(), pane.error.clone()));
        assert_eq!(pr.as_deref(), Some("https://example.test/pull/1"), "{error:?}");
        let argv = std::fs::read_to_string(dir.join("gh.argv")).unwrap();
        assert_eq!(argv, "pr\ncreate\n--head=ade/s1\n--title=Add new.txt\n--body-file=-\n--draft\n");
        assert_eq!(std::fs::read_to_string(dir.join("gh.stdin")).unwrap(), format!("--why it is needed\n\n{}", workspace::open_in_ade("ade/s1")));
        assert!(session.read_with(cx, |session, _| session.records.is_empty()), "the side turn reached the thread");
    }
    #[gpui_kit::test]
    fn the_tree_lists_each_changed_file_under_its_folder_with_status_and_line_counts(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-tree");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(
            worktree.path.join("README.md"),
            "one
",
        )
        .unwrap();
        std::fs::create_dir_all(worktree.path.join("src")).unwrap();
        std::fs::write(
            worktree.path.join("src/new.rs"),
            "a
b
",
        )
        .unwrap();
        let (pane, _, _) = pane_on(&repo, &worktree.path, cx);
        pane.read_with(cx, |pane, _| {
            let readme = &pane.changed["README.md"];
            assert_eq!((readme.status, readme.added, readme.removed), (DiffFileStatus::Modified, 0, 1));
            let new = &pane.changed["src/new.rs"];
            assert_eq!((new.status, new.added, new.removed), (DiffFileStatus::Added, 2, 0));
            assert_eq!(pane.tree_rows, 3, "two files and the src folder");
        });
    }

    #[gpui_kit::test]
    fn a_merge_conflict_marks_the_conflicted_files_in_the_tree(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("m10-pane-conflict");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(repo.join("README.md"), "one\nmain\n").unwrap();
        workspace::test_support::commit_all(&repo, "on main");
        std::fs::write(worktree.path.join("README.md"), "one\nbranch\n").unwrap();
        workspace::test_support::commit_all(&worktree.path, "on the branch");
        std::fs::write(worktree.path.join("clean.txt"), "x\n").unwrap();
        assert!(workspace::git(&worktree.path, &["-c", "user.name=ade", "-c", "user.email=ade@localhost", "merge", "main"]).is_err(), "the merge conflicts");
        let (pane, _, _) = pane_on(&repo, &worktree.path, cx);
        pane.read_with(cx, |pane, _| {
            assert_eq!(pane.conflicts, ["README.md"]);
            assert!(pane.changed["README.md"].conflict && !pane.changed["clean.txt"].conflict);
            assert!(pane.changed["README.md"].stage.is_none() && pane.changed["clean.txt"].stage.is_some(), "a conflicted file has no stage checkbox");
        });
    }

    #[gpui_kit::test]
    fn a_picked_base_leaves_out_what_it_already_has_and_a_detached_head_shows_a_badge(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-base");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(
            worktree.path.join("a.txt"),
            "a
",
        )
        .unwrap();
        workspace::test_support::commit_all(&worktree.path, "a");
        let (pane, _, window) = pane_on(&repo, &worktree.path, cx);
        let paths = |cx: &mut TestAppContext| pane.read_with(cx, |pane, cx| pane.state.read(cx).files().iter().map(|file| file.path().to_string()).collect::<Vec<_>>());
        assert_eq!(paths(cx), ["a.txt"]);
        assert!(pane.read_with(cx, |pane, _| pane.refs.contains(&"ade/s1".to_string())));
        pane.update(cx, |pane, cx| pane.set_base(Some("ade/s1".into()), cx));
        settle(&pane, cx);
        assert!(paths(cx).is_empty());
        let detached = |cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("detached-head").is_some()
            })
            .unwrap()
        };
        assert!(!detached(cx));
        workspace::git(&worktree.path, &["checkout", "--quiet", "--detach"]).unwrap();
        pane.update(cx, |pane, cx| pane.refresh(cx));
        settle(&pane, cx);
        assert!(detached(cx));
    }

    #[gpui_kit::test]
    fn find_in_the_diff_counts_matches_in_either_case_and_steps_through_them(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-find");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(
            worktree.path.join("README.md"),
            "one
Agent
agent
",
        )
        .unwrap();
        let (pane, _, window) = pane_on(&repo, &worktree.path, cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("diff-find", cx);
        })
        .unwrap();
        cx.simulate_input(window, "agent");
        cx.run_until_parked();
        assert_eq!(pane.read_with(cx, |pane, _| pane.matches.len()), 2);
        pane.update(cx, |pane, cx| pane.step_find(false, cx));
        assert_eq!(pane.read_with(cx, |pane, _| pane.current), Some(1));
    }

    #[gpui_kit::test]
    fn a_narrow_pane_keeps_the_summary_beside_send_comments_and_the_find_counter_at_its_width(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("ade-m3-pane-narrow");
        let worktree = new_worktree(&repo, "s1a25f0d1e43f5c9");
        std::fs::write(worktree.path.join("README.md"), "one\ntwo\nthree\n").unwrap();
        let (pane, session, window) = pane_on(&repo, &worktree.path, cx);
        cx.simulate_window_resize(window, size(px(400.), px(600.)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let (summary, more) = (window.find("diff-summary").bounds(), window.find("diff-more").bounds());
            assert!(more.top() < summary.bottom(), "the toolbar wrapped at 400: {more:?} under {summary:?}");
            assert!(window.find("diff-target").bounds().size.width > px(40.), "the branch has no room");
        })
        .unwrap();
        let comment = Comment { path: "README.md".into(), start: 3, end: 3, removed: false, text: "x".into() };
        session.update(cx, |session, _| session.comments.extend([comment.clone(), comment]));
        cx.update_window(window, |_, window, cx| {
            pane.update(cx, |pane, cx| {
                pane.find.update(cx, |find, cx| find.set_value("t", window, cx));
                pane.update_matches(cx);
            })
        })
        .unwrap();
        let width = px(300.);
        cx.simulate_window_resize(window, size(width, px(600.)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("diff-summary").bounds().size.width >= super::SUMMARY_MIN, "the summary was pushed out");
            for button in ["diff-send-comments", "diff-more"] {
                assert!(window.find(button).bounds().right() <= width, "{button} is cut off");
            }
            assert_eq!(window.find("diff-found").bounds().size.width, super::FOUND_WIDTH);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn a_file_ticked_in_the_pane_is_staged(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-stage");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("a.txt"), "a").unwrap();
        std::fs::write(worktree.path.join("b.txt"), "b").unwrap();
        let (pane, _, window) = pane_on(&repo, &worktree.path, cx);
        assert_eq!(pane.read_with(cx, |pane, _| pane.files.clone()), [("a.txt".to_string(), false), ("b.txt".to_string(), false)]);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click(("stage", 1usize), cx);
        })
        .unwrap();
        settle(&pane, cx);
        assert_eq!(workspace::files(&worktree.path).unwrap(), [("a.txt".to_string(), false), ("b.txt".to_string(), true)]);
        assert_eq!(pane.read_with(cx, |pane, _| pane.files.clone())[1], ("b.txt".to_string(), true));
    }

    #[gpui_kit::test]
    fn commit_all_empties_the_message_once_the_commit_is_made(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pane-commit");
        workspace::git(&repo, &["config", "user.name", "ade"]).unwrap();
        workspace::git(&repo, &["config", "user.email", "ade@localhost"]).unwrap();
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("a.txt"), "a").unwrap();
        let (pane, _, window) = pane_on(&repo, &worktree.path, cx);
        cx.update_window(window, |_, window, cx| {
            pane.update(cx, |pane, cx| pane.message.update(cx, |input, cx| input.set_value("Add a", window, cx)));
            window.render_frame(cx);
            window.click("diff-commit", cx);
        })
        .unwrap();
        settle(&pane, cx);
        cx.update_window(window, |_, window, cx| window.render_frame(cx)).unwrap();
        assert_eq!(workspace::git(&worktree.path, &["log", "-1", "--format=%s"]).unwrap(), "Add a");
        assert_eq!(pane.read_with(cx, |pane, cx| pane.message.read(cx).value().to_string()), "");
        let main = |cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                ["diff-commit", "diff-push", "diff-create-pr", "diff-open-pr"].into_iter().find_map(|id| window.try_find(id)).and_then(|button| button.label().map(String::from))
            })
            .unwrap()
        };
        assert_eq!(main(cx).as_deref(), Some("Push"), "the split button's main action after a commit");
        pane.update(cx, |pane, cx| {
            pane.pushed = true;
            cx.notify();
        });
        assert_eq!(main(cx).as_deref(), Some("Create PR"), "after a push");
    }
}
