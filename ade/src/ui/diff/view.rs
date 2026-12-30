//! The Diff tab (`diff-tab.tsx`): `/changes`, what the agent edited in a turn or the session, and `/git`, the
//! repository and its worktrees, with staging, commits, comments and finding.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ade_core::event::Event as Said;
use ade_core::layout::Tab;
use ade_core::review::git::{CheckoutInfo, DiffScope, ReviewMode, ReviewSnapshot};
use ade_core::review::hunks::HunkAction;
use ade_host::ipc::{SessionAction, Update, send_prompt, session_action};
use ade_host::review::commands::{review_apply_hunk, review_checkouts, review_discard_file, review_snapshot, review_stage_all, review_stage_file};
use ade_host::shell::AppHandle;
use ade_host::window::SessionInfo;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Focusable, SharedString, Subscription, Task, Window, canvas, div, px};

use super::bars::mode_of;
use super::commit::{CommitBar, Done};
use super::files::Doubt;
use super::finish::{Finish, Removed};
use super::image::{self, Pair};
use super::model::{Changes, changes, default_scope, is_long, is_picture, queued, scope_key, shown};
use super::request::review_path;
use crate::host;
use crate::prefs::{self, DiffColors, DiffLayout};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::files::comments::{self, Key};
use crate::ui::kit::diff_review::{DiffFile, DiffReview, Event, File, Marks, Match, Options, Slots, View, find, is_test_file, parse_git_patch, relocate};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::side_column::SideColumn;
use crate::ui::nav::{self, DiffRequest, Go};
use crate::ui::tabs::{Ask, TabContent};

/// Whether the tree of the files is open.
const TREE: &str = "ade.diff.fileTree";

/// Whitespace, folded files, colors and layout.
type Dressed = (bool, bool, DiffColors, DiffLayout);
type Snapshot = Rc<Option<ReviewSnapshot>>;

/// The changes of a session's folder. `own` is the panel of one conversation, else the tab that follows the chat.
pub struct Diff {
    pub(super) session: String,
    pub(super) own: bool,
    pub(super) focus: FocusHandle,
    sessions: Held<Vec<SessionInfo>>,
    pub(super) mode: ReviewMode,
    pub(super) scope: DiffScope,
    pub(super) checkout: Option<String>,
    /// An edit of the conversation to be shown, until its file is in the diff.
    pub(super) opening: Option<DiffRequest>,
    pub(super) snapshot: Held<Option<ReviewSnapshot>>,
    pub(super) checkouts: Held<Vec<CheckoutInfo>>,
    /// The preferences the review was dressed with.
    dressed: Option<Dressed>,
    /// The folder the two were asked for, and whether without whitespace.
    asked: (String, bool),
    /// The answer the review shows now, and how many came before it.
    pub(super) taken: Option<Snapshot>,
    revision: usize,
    all: Vec<DiffFile>,
    pub(super) changes: HashMap<String, Changes>,
    pub(super) hidden: usize,
    pub(super) hide_tests: bool,
    pub(super) mark_whitespace: bool,
    pub(super) finding: bool,
    pub(super) query: Entity<InputState>,
    pub(super) matches: Vec<Match>,
    pub(super) match_at: usize,
    pub(super) problem: Option<SharedString>,
    /// Git changes the checkout.
    pub(super) busy: Option<Task<()>>,
    pub(super) commanding: Option<Task<()>>,
    /// A refresh that was asked for while the changes were being read.
    again: bool,
    pub(super) review: Entity<DiffReview>,
    commit: Entity<CommitBar>,
    pub(super) finish: Entity<Finish>,
    /// The tree of the files, beside the review while it is open.
    pub(super) column: Entity<SideColumn>,
    pub(super) tree_open: bool,
    /// The widths of the toolbar and of the names in it, 0 until they are drawn.
    pub(super) widths: [f32; 2],
    pub(super) doubt: Option<Doubt>,
    pub(super) closed: HashSet<String>,
    pub(super) copied: Option<(String, Task<()>)>,
    pictures: HashMap<String, (Held<Pair>, Subscription)>,
    watches: [Subscription; 2],
    _heard: Vec<Subscription>,
}

fn ask_snapshot(session: &str, cwd: &str, scope: &DiffScope, checkout: &Option<String>, whitespace: bool, cx: &mut App) -> Held<Option<ReviewSnapshot>> {
    let named = serde_json::to_string(&(cwd, scope, checkout, whitespace)).unwrap_or_default();
    let (id, scope, checkout) = (session.to_string(), scope.clone(), checkout.clone());
    let fetch = move |app: AppHandle| {
        let (id, scope, checkout) = (id.clone(), scope.clone(), checkout.clone());
        async move { review_snapshot(app.state(), app.state(), id, scope, checkout, Some(whitespace)).await }
    };
    query::query(format!("review-snapshot/{session}/{named}"), fetch, cx)
}

fn ask_checkouts(session: &str, cwd: &str, cx: &mut App) -> Held<Vec<CheckoutInfo>> {
    let id = session.to_string();
    let fetch = move |app: AppHandle| {
        let id = id.clone();
        async move { review_checkouts(app.state(), id).await }
    };
    query::query(format!("review-checkouts/{session}/{cwd}"), fetch, cx)
}

impl Diff {
    pub fn new(session: String, own: bool, window: &mut Window, cx: &mut Context<Diff>) -> Diff {
        let mode = ReviewMode::Git;
        let scope = default_scope(mode);
        let whitespace = prefs::get(cx).diff_ignore_whitespace;
        let sessions = data::sessions(cx);
        let cwd = folder(&sessions, &session, cx);
        let snapshot = ask_snapshot(&session, &cwd, &scope, &None, whitespace, cx);
        let checkouts = ask_checkouts(&session, &cwd, cx);
        let query = cx.new(|cx| InputState::new(window, cx));
        let options = Options { read_only: true, comments: true, large: usize::MAX, alone: true, ..Options::default() };
        let review = cx.new(|cx| DiffReview::new(options, cx));
        let commit = cx.new(|cx| CommitBar::new(session.clone(), window, cx));
        let finish = cx.new(|_| Finish::new(session.clone()));
        let this = cx.weak_entity();
        let column = cx.new(|cx| {
            let inside = move |window: &mut Window, cx: &mut App| this.update(cx, |diff, cx| diff.tree(window, cx)).unwrap_or_else(|_| gpui_kit::Empty.into_any_element());
            SideColumn::new("ade.diff.fileTreeWidth", "Resize changed files", 0.4, inside, cx)
        });
        let heard = vec![
            cx.observe(&finish, |_, _, cx| cx.notify()),
            cx.observe(&*sessions, |diff: &mut Diff, _, cx| {
                diff.ask(cx);
                cx.notify();
            }),
            comments::observe(cx, |diff, cx| {
                diff.show_comments(cx);
                cx.notify();
            }),
            crate::live::on_every(cx, |diff, updates, cx| diff.heard(updates, cx)),
            cx.subscribe(&review, |diff, _, event: &Event, cx| diff.reviewed(event, cx)),
            cx.subscribe(&commit, |diff, _, done: &Done, cx| match done {
                Done::Committed => diff.changed(cx),
                Done::Refresh => diff.refresh_all(cx),
            }),
            cx.subscribe_in(&finish, window, |diff, _, Removed(repository), window, cx| {
                let tab = if diff.own { Tab::ReviewDiff { session: diff.session.clone() } } else { Tab::Diff };
                let to = Go::WorktreeRemoved { tab, repository: repository.clone() };
                window.defer(cx, move |window, cx| nav::go(to, window, cx));
            }),
            cx.subscribe_in(&query, window, |diff, _, event: &InputEvent, _, cx| match event {
                InputEvent::Change => {
                    diff.match_at = 0;
                    diff.look_for(cx);
                }
                InputEvent::PressEnter { shift, .. } => diff.step(!shift, cx),
                _ => {}
            }),
        ];
        let watches = [cx.observe(&*snapshot, |diff: &mut Diff, _, cx| diff.read(cx)), query::watch(&checkouts, cx)];
        let mut diff = Diff {
            session,
            own,
            focus: cx.focus_handle(),
            sessions,
            mode,
            scope,
            checkout: None,
            opening: None,
            snapshot,
            checkouts,
            dressed: None,
            asked: (cwd, whitespace),
            taken: None,
            revision: 0,
            all: Vec::new(),
            changes: HashMap::new(),
            hidden: 0,
            hide_tests: false,
            mark_whitespace: false,
            finding: false,
            query,
            matches: Vec::new(),
            match_at: 0,
            problem: None,
            busy: None,
            commanding: None,
            again: false,
            review,
            commit,
            finish,
            column,
            tree_open: crate::storage::get(TREE, cx).as_deref() == Some("true"),
            widths: [0.; 2],
            doubt: None,
            closed: HashSet::new(),
            copied: None,
            pictures: HashMap::new(),
            watches,
            _heard: heard,
        };
        diff.renew(cx);
        diff.read(cx);
        diff
    }

    /// What was read for another view may have changed since.
    fn renew(&mut self, cx: &mut Context<Diff>) {
        if self.snapshot.data(cx).is_some() && !self.snapshot.read(cx).loading {
            self.snapshot.update(cx, |query, cx| query.refetch(cx));
        }
    }

    /// A changed preference draws every window again and tells nobody else.
    pub(super) fn follow(&mut self, cx: &mut Context<Diff>) {
        let prefs = prefs::get(cx);
        let now = (prefs.diff_ignore_whitespace, prefs.diff_files_collapsed, prefs.diff_color_scheme, prefs.diff_layout);
        if self.dressed != Some(now) {
            self.dressed = Some(now);
            self.ask(cx);
            self.dress(cx);
        }
    }

    pub(super) fn info(&self, cx: &App) -> Option<SessionInfo> {
        self.sessions.data(cx)?.iter().find(|session| session.id == self.session).cloned()
    }

    /// What Git said last, None while it is read for the first time and where there is no repository.
    pub(super) fn shown(&self, _: &App) -> Option<Rc<ReviewSnapshot>> {
        self.taken.as_ref().and_then(|taken| (**taken).clone()).map(Rc::new)
    }

    pub(super) fn key(&self) -> Key {
        (self.session.clone(), scope_key(&self.scope, self.mode, self.checkout.as_deref()))
    }

    /// Reads the scope, the checkout and the folder that are chosen now.
    fn ask(&mut self, cx: &mut Context<Diff>) {
        let whitespace = prefs::get(cx).diff_ignore_whitespace;
        let asked = (folder(&self.sessions, &self.session, cx), whitespace);
        if asked != self.asked {
            self.asked = asked;
            self.checkouts = ask_checkouts(&self.session, &self.asked.0, cx);
            self.watches[1] = query::watch(&self.checkouts, cx);
        }
        let snapshot = ask_snapshot(&self.session, &self.asked.0, &self.scope, &self.checkout, whitespace, cx);
        if snapshot.entity_id() != self.snapshot.entity_id() {
            self.snapshot = snapshot;
            self.watches[0] = cx.observe(&*self.snapshot, |diff: &mut Diff, _, cx| diff.read(cx));
            self.renew(cx);
            self.taken = None;
            self.read(cx);
        }
    }

    pub(super) fn choose(&mut self, mode: ReviewMode, scope: DiffScope, checkout: Option<String>, cx: &mut Context<Diff>) {
        (self.opening, self.doubt) = (None, None);
        (self.mode, self.scope, self.checkout) = (mode, scope, checkout);
        self.ask(cx);
        self.dress(cx);
        cx.notify();
    }

    /// A person chose what to look at; what the agent changed is read in the thread's own folder.
    pub(super) fn pick(&mut self, scope: DiffScope, cx: &mut Context<Diff>) {
        self.problem = None;
        let mode = mode_of(&scope);
        let checkout = self.checkout.clone().filter(|_| mode == ReviewMode::Git);
        self.choose(mode, scope, checkout, cx);
    }

    pub(super) fn toggle_tree(&mut self, cx: &mut Context<Diff>) {
        self.tree_open = !self.tree_open;
        crate::storage::set(TREE, self.tree_open.to_string(), cx);
        cx.notify();
    }

    /// The files of the checkout where they can be staged, else those of the diff.
    fn tree(&mut self, window: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let list = if self.mode == ReviewMode::Git { self.checkout_files(window, cx) } else { self.review.update(cx, |review, cx| review.tree(window, cx)).into_any_element() };
        ScrollArea::plain("file-tree", gpui_kit::base::ScrollbarAxis::Vertical).name("Changed files").size_full().child(div().p(px(6.)).child(list)).into_any_element()
    }

    /// The tree may not take the diff's room, and that is known only once the row has its width.
    pub(super) fn measure(&self) -> impl IntoElement + use<> {
        let column = self.column.clone();
        canvas(
            move |bounds, window, cx| {
                let room = f32::from(bounds.size.width);
                if column.read(cx).room != room {
                    window.on_next_frame(move |_, cx| {
                        column.update(cx, |column, cx| {
                            column.room = room;
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_full()
    }

    pub(super) fn has_tests(&self) -> bool {
        self.all.iter().any(|file| is_test_file(&file.path))
    }

    /// The query changed: a new answer goes to the review.
    fn read(&mut self, cx: &mut Context<Diff>) {
        cx.notify();
        if self.again && !self.snapshot.read(cx).loading {
            self.again = false;
            // The query still tells of its answer.
            let this = cx.weak_entity();
            cx.defer(move |cx| drop(this.update(cx, |diff: &mut Diff, cx| diff.reload(cx))));
        }
        let Some(snapshot) = self.snapshot.data(cx).cloned() else { return };
        if self.taken.as_ref().is_some_and(|taken| Rc::ptr_eq(taken, &snapshot)) {
            return;
        }
        self.taken = Some(snapshot.clone());
        self.revision += 1;
        self.pictures.clear();
        query::invalidate(&image::key(&self.session), cx);
        let patch = snapshot.as_ref().as_ref().map_or("", |snapshot| &snapshot.patch);
        (self.all, self.changes) = (parse_git_patch(patch), changes(patch));
        self.show_files(cx);
    }

    /// Gives the files that are not hidden to the review.
    fn show_files(&mut self, cx: &mut Context<Diff>) {
        let files: Vec<DiffFile> = self.all.iter().filter(|file| !self.hide_tests || !is_test_file(&file.path)).cloned().collect();
        self.hidden = self.all.len() - files.len();
        self.review.update(cx, |review, cx| review.set_files(files, cx));
        self.dress(cx);
        self.show_comments(cx);
        self.look_for(cx);
        self.reveal(cx);
    }

    /// The options that follow the scope, the files and the preferences.
    fn dress(&mut self, cx: &mut Context<Diff>) {
        let prefs = prefs::get(cx);
        let (folded, blue_orange) = (prefs.diff_files_collapsed, prefs.diff_color_scheme == DiffColors::BlueOrange);
        let view = if prefs.diff_layout == DiffLayout::Split { View::Split } else { View::Unified };
        let files = self.review.read(cx).files();
        let long = !files.is_empty() && (folded || is_long(files) || files.iter().any(|file| is_picture(file)));
        let empty = match (self.mode, &self.scope) {
            (ReviewMode::Changes, DiffScope::Turn { .. }) => {
                ("No agent changes in this scope", "This turn did not edit any tracked or untracked files. Choose This thread or Uncommitted to inspect the repository.")
            }
            (ReviewMode::Changes, _) => ("No agent changes in this scope", "No agent-authored edits recorded in this session yet. Choose Uncommitted to inspect the changes of the repository."),
            (_, DiffScope::Staged) => ("No staged changes", "Stage files or changes from Unstaged to prepare your commit."),
            _ => ("No changes", "Working tree matches the selected base."),
        };
        let slots = self.slots(cx);
        self.review.update(cx, |review, cx| {
            review.set_options(
                |options| {
                    (options.folded, options.bare, options.blue_orange) = (folded, long, blue_orange);
                    options.empty = (empty.0.into(), empty.1.into());
                },
                cx,
            );
            review.set_view(Some(view), cx);
            review.set_slots(slots, cx);
        });
    }

    fn slots(&self, cx: &mut Context<Diff>) -> Slots {
        let (strips, pictures) = (cx.weak_entity(), cx.weak_entity());
        let strip = move |file: &Rc<File>, change: Option<usize>, _: bool, window: &mut Window, cx: &mut App| {
            strips.update(cx, |diff, cx| diff.strip(file, change, window, cx)).unwrap_or_else(|_| gpui_kit::Empty.into_any_element())
        };
        let picture = move |file: &Rc<File>, _: Option<usize>, _: bool, _: &mut Window, cx: &mut App| {
            pictures.update(cx, |diff, cx| diff.picture(file, cx)).unwrap_or_else(|_| gpui_kit::Empty.into_any_element())
        };
        Slots { strip: Some(Rc::new(strip)), instead: Some((is_picture, Rc::new(picture))), microphone: Some(Rc::new(super::voice::comment)) }
    }

    fn picture(&mut self, file: &Rc<File>, cx: &mut Context<Diff>) -> AnyElement {
        let path = file.path.to_string();
        if !self.pictures.contains_key(&path) {
            let old = file.old_path.as_ref().map(|old| old.to_string());
            let pair = image::pair(&self.session, self.revision, self.scope.clone(), self.checkout.clone(), &path, old, cx);
            let watch = cx.observe(&*pair, |diff: &mut Diff, _, cx| diff.redraw(cx));
            self.pictures.insert(path.clone(), (pair, watch));
        }
        image::view(&path, &self.pictures[&path].0, cx)
    }

    /// Draws again, with what the review draws for this view.
    pub(super) fn redraw(&mut self, cx: &mut Context<Diff>) {
        self.review.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn show_comments(&mut self, cx: &mut Context<Diff>) {
        let kept: Vec<_> = comments::read(&self.key(), cx).iter().map(shown).collect();
        self.review.update(cx, |review, cx| {
            let moved = relocate(&kept, review.files());
            review.set_comments(moved, cx);
        });
    }

    fn reviewed(&mut self, event: &Event, cx: &mut Context<Diff>) {
        match event {
            Event::Comments(list) => {
                let list = list.iter().map(|comment| queued(comment, || comments::new_id(cx))).collect();
                comments::set(self.key(), list, cx);
            }
            Event::View(view) => {
                let layout = if *view == View::Split { DiffLayout::Split } else { DiffLayout::Stacked };
                prefs::change(cx, |prefs| prefs.diff_layout = layout);
            }
        }
    }

    /// Finds the lines again and marks them, with the blanks and the lines the agent wrote.
    pub(super) fn look_for(&mut self, cx: &mut Context<Diff>) {
        let needle = if self.finding { self.query.read(cx).value().trim().to_string() } else { String::new() };
        self.matches = find(self.review.read(cx).files(), &needle);
        self.match_at = if self.matches.is_empty() { 0 } else { self.match_at % self.matches.len() };
        let written = self.shown(cx).map(|snapshot| {
            let lines = |lines: &Vec<u32>| lines.iter().map(|line| *line as usize).collect();
            snapshot.agent_lines.iter().map(|(path, of)| (SharedString::from(path.clone()), lines(of))).collect()
        });
        let marks = Marks { needle: needle.into(), current: self.matches.get(self.match_at).cloned(), whitespace: self.mark_whitespace, written: written.unwrap_or_default() };
        self.review.update(cx, |review, cx| review.set_marks(marks, cx));
        self.redraw(cx);
    }

    pub(super) fn step(&mut self, forward: bool, cx: &mut Context<Diff>) {
        let count = self.matches.len();
        if count > 0 {
            self.match_at = if forward { self.match_at + 1 } else { self.match_at + count - 1 } % count;
            self.look_for(cx);
        }
    }

    pub(super) fn find(&mut self, open: bool, window: &mut Window, cx: &mut Context<Diff>) {
        let opened = open && !self.finding;
        (self.finding, self.match_at) = (open, if open && !opened { self.match_at } else { 0 });
        if open {
            self.query.update(cx, |query, cx| {
                query.focus(window, cx);
                query.select_all(window, cx);
            });
        } else {
            self.focus.focus(window, cx);
        }
        self.dress(cx);
        self.look_for(cx);
    }

    pub(super) fn hide_tests(&mut self, cx: &mut Context<Diff>) {
        self.hide_tests = !self.hide_tests;
        self.show_files(cx);
        cx.notify();
    }

    /// The file of the edit that is being opened, when the diff has it.
    fn target(&self, cx: &App) -> Option<String> {
        let (opening, snapshot, info) = (self.opening.as_ref()?, self.shown(cx)?, self.info(cx)?);
        if self.mode != ReviewMode::Changes || self.scope != DiffScope::Session || self.checkout.is_some() {
            return None;
        }
        let root = if snapshot.checkout_path.is_empty() { &snapshot.repo_root } else { &snapshot.checkout_path };
        let files: Vec<String> = self.review.read(cx).files().iter().map(|file| file.path.to_string()).collect();
        review_path(&opening.path, info.remote_cwd.as_deref().unwrap_or(&info.cwd), root, &files)
    }

    fn reveal(&mut self, cx: &mut Context<Diff>) {
        if let Some(path) = self.target(cx) {
            self.opening = None;
            self.show_file(&path, cx);
        }
    }

    pub(super) fn show_file(&mut self, path: &str, cx: &mut Context<Diff>) {
        self.review.update(cx, |review, cx| {
            let Some(id) = review.files().iter().find(|file| file.path == path).map(|file| file.id.clone()) else { return };
            review.set_open(&id, true, cx);
            review.select_file(&id, cx);
        });
    }

    fn open(&mut self, request: DiffRequest, cx: &mut Context<Diff>) {
        let already = self.mode == ReviewMode::Changes && self.scope == DiffScope::Session && self.checkout.is_none();
        (self.hide_tests, self.finding, self.problem) = (false, false, None);
        self.choose(ReviewMode::Changes, DiffScope::Session, None, cx);
        self.opening = Some(request);
        if already {
            self.show_files(cx);
            self.renew(cx);
        } else {
            self.reveal(cx);
        }
    }

    /// A turn that ends has changed files; so has a tool, which only matters while an edit waits for its file.
    fn heard(&mut self, updates: &[Update], cx: &mut Context<Diff>) {
        let waiting = self.opening.is_some();
        let changed = updates.iter().filter(|update| update.session == self.session).any(|update| match &update.record.event {
            Said::TurnEnd { .. } => true,
            Said::ToolUpdate { status, content, .. } => waiting && (status.as_deref() == Some("completed") || content.as_ref().is_some_and(|content| !content.is_empty())),
            Said::ToolCall { status, content, .. } => waiting && (status == "completed" || !content.is_empty()),
            _ => false,
        });
        if changed {
            self.refresh(cx);
        }
    }

    /// Reads again, once the reading that runs has ended: it may have started before what changed.
    pub(super) fn refresh(&mut self, cx: &mut Context<Diff>) {
        if self.snapshot.read(cx).loading { self.again = true } else { self.reload(cx) }
    }

    fn reload(&mut self, cx: &mut Context<Diff>) {
        query::invalidate(&format!("review-snapshot/{}/", self.session), cx);
        query::invalidate(&format!("review-checkouts/{}/", self.session), cx);
    }

    pub(super) fn refresh_all(&mut self, cx: &mut Context<Diff>) {
        self.problem = None;
        self.refresh(cx);
        query::invalidate(data::SESSIONS, cx);
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Diff>) {
        (self.problem, self.doubt) = (None, None);
        self.reload(cx);
        self.redraw(cx);
    }

    /// Lets Git change the checkout, one thing at a time.
    fn work(&mut self, asked: Task<Result<(), String>>, cx: &mut Context<Diff>) {
        self.busy = Some(cx.spawn(async move |this, cx| {
            let answer = asked.await;
            let _ = this.update(cx, |diff, cx| {
                diff.busy = None;
                match answer {
                    Ok(()) => diff.changed(cx),
                    Err(problem) => {
                        diff.problem = Some(problem.into());
                        diff.redraw(cx);
                    }
                }
            });
        }));
        self.redraw(cx);
    }

    pub(super) fn stage(&mut self, path: String, staged: bool, cx: &mut Context<Diff>) {
        let (id, checkout) = (self.session.clone(), self.checkout.clone());
        self.work(host::call(move |app| async move { review_stage_file(app.state(), id, checkout, path, staged).await }, cx), cx);
    }

    pub(super) fn stage_all(&mut self, staged: bool, cx: &mut Context<Diff>) {
        let (id, checkout) = (self.session.clone(), self.checkout.clone());
        self.work(host::call(move |app| async move { review_stage_all(app.state(), id, checkout, staged).await }, cx), cx);
    }

    pub(super) fn discard(&mut self, path: String, untracked: bool, cx: &mut Context<Diff>) {
        self.doubt = None;
        let (id, checkout) = (self.session.clone(), self.checkout.clone());
        self.work(host::call(move |app| async move { review_discard_file(app.state(), id, checkout, path, untracked).await }, cx), cx);
    }

    pub(super) fn apply(&mut self, path: &str, change: usize, action: HunkAction, cx: &mut Context<Diff>) {
        let Some(patch) = self.changes.get(path).and_then(|of| of.changes.get(change)).map(|change| change.patch.clone()) else { return };
        self.doubt = None;
        let (id, checkout) = (self.session.clone(), self.checkout.clone());
        self.work(host::call(move |app| async move { review_apply_hunk(app.state(), id, checkout, patch, action).await }, cx), cx);
    }

    /// Runs a command of the agent. The CLI expands its own and keeps them in its history, which a prompt cannot do.
    pub(super) fn command(&mut self, text: String, served: bool, cx: &mut Context<Diff>) {
        if self.commanding.is_some() {
            return;
        }
        self.problem = None;
        let (id, asked) = (self.session.clone(), text.clone());
        let run = host::call(
            move |app| async move {
                if !served {
                    return send_prompt(app, id, asked, Vec::new()).await.map(drop);
                }
                let reply = session_action(app, id, SessionAction::Command, asked).await?;
                let told = if reply.text.is_empty() { "The session did not start a review.".to_string() } else { reply.text };
                if reply.started { Ok(()) } else { Err(told) }
            },
            cx,
        );
        self.commanding = Some(cx.spawn(async move |this, cx| {
            let answer = run.await;
            let _ = this.update(cx, |diff, cx| {
                diff.commanding = None;
                diff.problem = answer.err().map(|error| format!("Could not run {text}: {error}").into());
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn commit_bar(&mut self, cx: &mut Context<Diff>) -> Option<Entity<CommitBar>> {
        let commits = self.mode == ReviewMode::Git && !matches!(self.scope, DiffScope::Commit { .. });
        let (snapshot, checkout, busy) = (self.taken.clone(), self.checkout.clone(), self.busy.is_some());
        self.commit.update(cx, |bar, cx| bar.follow(snapshot, checkout, busy, cx));
        commits.then(|| self.commit.clone())
    }
}

/// The folder a session's changes are read in, here or on its own computer.
fn folder(sessions: &Held<Vec<SessionInfo>>, id: &str, cx: &App) -> String {
    let info = sessions.data(cx).and_then(|list| list.iter().find(|session| session.id == id));
    info.map(|info| format!("{}\n{}", info.cwd, info.remote_cwd.as_deref().unwrap_or_default())).unwrap_or_default()
}

impl Focusable for Diff {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TabContent for Diff {
    fn ask(&mut self, ask: Ask, _: &mut Window, cx: &mut Context<Diff>) -> bool {
        match ask {
            Ask::Diff(request) if request.owner == self.session => {
                self.open(request, cx);
                true
            }
            _ => false,
        }
    }
}
