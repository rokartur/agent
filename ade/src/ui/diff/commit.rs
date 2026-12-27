//! The bar under a review that commits: what goes in, the message, the question before a commit where it is unusual, and
//! what to do after one that failed (`review-commit-bar.tsx`). A failure keeps the message and what was staged.

use std::collections::BTreeSet;
use std::rc::Rc;

use ade_core::review::git::{CommitError, CommitErrorKind, CommitMode, CommitOutcome, CommitRequest, ReviewSnapshot};
use ade_host::review::commands::{ReviewCommitResponse, review_commit};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, CursorStyle, Entity, EventEmitter, Focusable as _, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Role,
    SharedString, Subscription, Task, WeakEntity, Window, black, canvas, div, point, px, white,
};

use super::model::{Counts, Question, Reason, commit_question, counts};
use super::parts::{hint as ghost, small_pick, tiny};
use crate::host;
use crate::i18n::tr;
use crate::look::{fade, look, mono_family, page_width};
use crate::ui::forge::parts::{labelled_check, plain, xs};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::Choice;
use crate::ui::kit::textarea::Textarea;

/// What the review does after the bar did something.
pub enum Done {
    Committed,
    /// The state of the checkout is to be read again.
    Refresh,
}

#[derive(Clone, Copy, PartialEq)]
enum Chosen {
    Auto,
    Staged,
    All,
    Paths,
}

pub struct CommitBar {
    session: String,
    checkout: Option<String>,
    snapshot: Option<Rc<Option<ReviewSnapshot>>>,
    /// The review changes the checkout.
    busy: bool,
    message: Entity<TextareaState>,
    chosen: Chosen,
    picked: BTreeSet<String>,
    submitting: Option<Task<()>>,
    error: Option<CommitError>,
    detail: bool,
    outcome: Option<CommitOutcome>,
    /// How high the message's field was dragged, and how far under its top and the pointer its end is while it is.
    tall: f32,
    held: Option<f32>,
    _typed: Subscription,
}

impl EventEmitter<Done> for CommitBar {}

/// The commit's mode for what was chosen; by itself it takes what is staged, or everything when nothing is.
fn mode_of(chosen: Chosen, picked: &BTreeSet<String>, snapshot: &ReviewSnapshot) -> CommitMode {
    match chosen {
        Chosen::Paths => {
            let mut paths: Vec<String> = Vec::new();
            for file in &snapshot.files {
                if picked.contains(&file.path) && !paths.contains(&file.path) {
                    paths.push(file.path.clone());
                }
            }
            CommitMode::Paths { paths }
        }
        Chosen::Staged => CommitMode::Staged,
        Chosen::Auto if counts(&snapshot.files).staged > 0 => CommitMode::Staged,
        _ => CommitMode::All,
    }
}

fn can_commit(mode: &CommitMode, counts: Counts) -> bool {
    counts.total > 0
        && counts.conflicted == 0
        && match mode {
            CommitMode::Paths { paths } => !paths.is_empty(),
            CommitMode::Staged => counts.staged > 0,
            CommitMode::All => true,
        }
}

fn failed(kind: CommitErrorKind, snapshot: &ReviewSnapshot, [message, detail, preserved, hint]: [String; 4], conflicted_files: Vec<String>) -> CommitError {
    let branch = Some(snapshot.branch.clone()).filter(|branch| !branch.is_empty());
    CommitError { kind, message, detail, preserved, recovery_hint: hint, current_branch: branch, conflicted_files }
}

impl CommitBar {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<CommitBar>) -> CommitBar {
        let message = cx.new(|cx| TextareaState::new(window, cx).rows(2));
        let typed = cx.subscribe_in(&message, window, |bar, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                if bar.error.as_ref().is_some_and(|error| error.kind == CommitErrorKind::EmptyMessage) {
                    bar.error = None;
                }
                cx.notify();
            }
            InputEvent::PressEnter { secondary: true, .. } => bar.press(window, cx),
            _ => {}
        });
        CommitBar {
            session,
            checkout: None,
            snapshot: None,
            busy: false,
            message,
            chosen: Chosen::Auto,
            picked: BTreeSet::new(),
            submitting: None,
            error: None,
            detail: false,
            outcome: None,
            tall: 0.,
            held: None,
            _typed: typed,
        }
    }

    /// What the review shows now.
    pub fn follow(&mut self, snapshot: Option<Rc<Option<ReviewSnapshot>>>, checkout: Option<String>, busy: bool, cx: &mut Context<CommitBar>) {
        let same = match (&self.snapshot, &snapshot) {
            (Some(own), Some(new)) => Rc::ptr_eq(own, new),
            (own, new) => own.is_none() && new.is_none(),
        };
        if !same || self.busy != busy || self.checkout != checkout {
            (self.snapshot, self.checkout, self.busy) = (snapshot, checkout, busy);
            cx.notify();
        }
    }

    fn shown(&self) -> Option<ReviewSnapshot> {
        self.snapshot.as_ref().and_then(|snapshot| (**snapshot).clone())
    }

    fn press(&mut self, window: &mut Window, cx: &mut Context<CommitBar>) {
        let Some(snapshot) = self.shown() else { return };
        let mode = mode_of(self.chosen, &self.picked, &snapshot);
        if self.busy || self.submitting.is_some() || !can_commit(&mode, counts(&snapshot.files)) {
            return;
        }
        if self.message.read(cx).value().trim().is_empty() {
            let told = ["Write a commit message before committing.", "", "Your staged and unstaged changes were not modified.", "Add a summary line above, then click Commit."].map(String::from);
            self.error = Some(failed(CommitErrorKind::EmptyMessage, &snapshot, told, Vec::new()));
            return cx.notify();
        }
        match commit_question(&snapshot, &mode) {
            Some(question) => self.ask(question, window, cx),
            None => self.commit(None, window, cx),
        }
    }

    fn ask(&mut self, question: Question, window: &mut Window, cx: &mut Context<CommitBar>) {
        let (bar, message) = (cx.weak_entity(), SharedString::from(self.message.read(cx).value().trim().to_string()));
        // Its own update is still running, and the dialog reads the window.
        window.defer(cx, move |window, cx| confirm(bar, question, message, window, cx));
    }

    fn commit(&mut self, confirmed: Option<Reason>, window: &mut Window, cx: &mut Context<CommitBar>) {
        let Some(snapshot) = self.shown() else { return };
        (self.error, self.outcome) = (None, None);
        let request = CommitRequest {
            message: self.message.read(cx).value().to_string(),
            mode: mode_of(self.chosen, &self.picked, &snapshot),
            expected_branch: Some(snapshot.branch.clone()).filter(|branch| !snapshot.detached && !branch.is_empty()),
            allow_protected_branch: confirmed == Some(Reason::Protected),
            allow_detached_head: confirmed == Some(Reason::Detached),
        };
        let (session, checkout) = (self.session.clone(), self.checkout.clone());
        let committing = host::call(move |app| async move { review_commit(app.state(), session, checkout, request).await }, cx);
        self.submitting = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = committing.await;
            let _ = this.update_in(cx, |bar, window, cx| {
                bar.submitting = None;
                bar.answered(answer, &snapshot, window, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn answered(&mut self, answer: Result<ReviewCommitResponse, String>, snapshot: &ReviewSnapshot, window: &mut Window, cx: &mut Context<CommitBar>) {
        let error = match answer {
            Ok(ReviewCommitResponse::Committed(outcome)) => {
                self.message.update(cx, |message, cx| message.set_value("", window, cx));
                self.picked.clear();
                (self.outcome, self.detail) = (Some(outcome), false);
                return cx.emit(Done::Committed);
            }
            Ok(ReviewCommitResponse::Error(error)) => error,
            Err(error) => {
                let told = [
                    "Commit request failed.".into(),
                    error,
                    "Your commit message and staged changes were preserved.".into(),
                    "Check that the repository is accessible, refresh status, and retry.".into(),
                ];
                self.error = Some(failed(CommitErrorKind::GitFailed, snapshot, told, snapshot.conflicts.clone()));
                return;
            }
        };
        match error.kind {
            // The branch may have changed since the snapshot was read.
            CommitErrorKind::ProtectedBranchConfirmationRequired => {
                let branch = error.current_branch.filter(|branch| !branch.is_empty()).unwrap_or_else(|| snapshot.branch.clone());
                self.ask(Question::protected(&branch, error.message), window, cx);
            }
            CommitErrorKind::DetachedHeadConfirmationRequired => self.ask(Question::detached(error.message), window, cx),
            _ => {
                self.detail = matches!(error.kind, CommitErrorKind::HookFailed | CommitErrorKind::UnresolvedConflicts);
                self.error = Some(error);
            }
        }
    }

    fn refused(&mut self, error: CommitError, window: &mut Window, cx: &mut Context<CommitBar>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let line = |line: String| div().mt(px(2.)).text_color(look.text_secondary).child(line);
        let words = div()
            .min_w_0()
            .flex_1()
            .child(div().font_weight(FontWeight::MEDIUM).text_color(look.danger).child(error.message.clone()))
            .child(line(error.preserved.clone()))
            .child(line(error.recovery_hint.clone()));
        let files = error.conflicted_files.iter().map(|file| div().flex().gap(px(6.)).child("•").child(file.clone()));
        let files = (!error.conflicted_files.is_empty()).then(|| tiny(div()).pl(px(12.)).font_family(mono_family(cx)).text_color(look.danger).children(files));
        let detail = (!error.detail.is_empty()).then(|| {
            let word = if self.detail { "Hide git output" } else { "Show git output" };
            let toggle = plain(
                "detail",
                word,
                cx.listener(|bar, _, _, cx| {
                    bar.detail = !bar.detail;
                    cx.notify();
                }),
                window,
                cx,
            );
            let output = self.detail.then(|| {
                let text = tiny(div()).p(px(8.)).font_family(mono_family(cx)).child(error.detail.clone());
                ScrollArea::plain("output", ScrollbarAxis::Vertical).name("Git output").focusable().mt(px(4.)).max_h(px(128.)).bg(look.background).child(text)
            });
            div().child(div().flex().child(tiny(toggle).font_weight(FontWeight::MEDIUM).text_color(look.text_secondary).underline().child(word))).children(output)
        });
        let first = if error.kind == CommitErrorKind::BranchMismatch {
            let on = error.current_branch.clone().filter(|branch| !branch.is_empty()).unwrap_or_else(|| "current HEAD".into());
            Button::new("refresh-on").size_of(Size::Sm).label(format!("Refresh on {on}")).on_click(cx.listener(|bar, _, _, cx| {
                bar.error = None;
                cx.emit(Done::Refresh);
                cx.notify();
            }))
        } else {
            Button::new("retry").size_of(Size::Sm).label("Retry commit").disabled(self.submitting.is_some()).on_click(cx.listener(|bar, _, window, cx| bar.press(window, cx)))
        };
        let quiet = |id: &'static str, label: &'static str| Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).label(label);
        let buttons =
            div().flex().flex_wrap().items_center().gap(px(6.)).pt(px(2.)).child(first).child(quiet("refresh", "Refresh status").on_click(cx.listener(|_, _, _, cx| cx.emit(Done::Refresh)))).child(
                quiet("dismiss", "Dismiss").on_click(cx.listener(|bar, _, _, cx| {
                    bar.error = None;
                    cx.notify();
                })),
            );
        div()
            .id("commit-error")
            .data("testid", "review-commit-error")
            .role(Role::Alert)
            .aria_label(error.message.clone())
            .flex()
            .flex_col()
            .gap(px(6.))
            .border_1()
            .border_color(fade(look.danger, 0.4))
            .bg(fade(look.danger, 0.1))
            .p(px(10.))
            .child(div().flex().items_start().gap(px(8.)).child(icon("circle-alert", 16.).mt(px(2.)).text_color(look.danger)).child(words))
            .children(files)
            .children(detail)
            .child(buttons)
            .into_any_element()
    }

    fn made(&self, outcome: &CommitOutcome, window: &mut Window, cx: &mut Context<CommitBar>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let dismiss = plain(
            "dismiss-notice",
            "Dismiss commit notice",
            cx.listener(|bar, _, _, cx| {
                bar.outcome = None;
                cx.notify();
            }),
            window,
            cx,
        );
        let words = div()
            .flex()
            .min_w_0()
            .child(div().flex_none().child("Committed "))
            .child(div().flex_none().font_family(mono_family(cx)).font_weight(FontWeight::MEDIUM).child(outcome.short_sha.clone()))
            .child(div().min_w_0().truncate().child(format!(": {}", outcome.subject)));
        div()
            .id("committed")
            .data("testid", "review-commit-success")
            .role(Role::Status)
            .aria_label(format!("Committed {}: {}", outcome.short_sha, outcome.subject))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_1()
            .border_color(look.border)
            .bg(look.background)
            .px(px(10.))
            .py(px(6.))
            .child(icon("circle-check", 14.).text_color(look.success))
            .child(words)
            .child(dismiss.ml_auto().text_color(look.text_secondary).hover(move |button| button.text_color(look.foreground)).child(icon("close", 12.)))
            .into_any_element()
    }

    /// The corner that drags the message's field higher, as a page's `resize-y` gives it.
    fn grip(&self, cx: &mut Context<CommitBar>) -> impl IntoElement + use<> {
        let bar = cx.weak_entity();
        let color = fade(if look(cx).dark { white() } else { black() }, 0.6);
        let follow = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let (held, moved, let_go) = (bar.clone(), bar.clone(), bar);
            window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                let from = bounds.bottom_right() - event.position;
                if phase.capture() && event.button == MouseButton::Left && [from.x, from.y].iter().all(|off| (px(0.)..px(16.)).contains(off)) {
                    let _ = held.update(cx, |bar, _| bar.held = Some(from.y.into()));
                    cx.stop_propagation();
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() {
                    let _ = moved.update(cx, |bar, cx| {
                        let Some(under) = bar.held else { return };
                        bar.tall = (f32::from(event.position.y - bounds.top()) + under).max(48.);
                        cx.notify();
                    });
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                let _ = let_go.update(cx, |bar, _| bar.held = None);
            });
            // Two strokes across the corner, inside the border.
            let at = |x: f32, y: f32| bounds.bottom_right() - point(px(1. + x), px(1. + y));
            for (from, to) in [((8.8, 2.), (1.8, 9.)), ((5.3, 2.), (1.8, 5.5))] {
                let mut path = PathBuilder::stroke(px(0.7));
                path.move_to(at(from.0, from.1));
                path.line_to(at(to.0, to.1));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        };
        let corner = div().absolute().right(px(1.)).bottom(px(1.)).size(px(15.)).occlude().cursor(CursorStyle::ResizeUpDown);
        div().absolute().inset_0().child(canvas(|_, _, _| (), follow).size_full()).child(corner)
    }

    fn files(&self, snapshot: &ReviewSnapshot, window: &mut Window, cx: &mut Context<CommitBar>) -> AnyElement {
        let mut paths: Vec<&String> = Vec::new();
        for file in &snapshot.files {
            if !paths.contains(&&file.path) {
                paths.push(&file.path);
            }
        }
        let disabled = self.busy || self.submitting.is_some();
        let mut rows = Vec::new();
        for path in paths {
            let (this, of) = (cx.weak_entity(), path.clone());
            let pick = move |on: bool, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |bar, cx| {
                    if on {
                        bar.picked.insert(of.clone())
                    } else {
                        bar.picked.remove(&of)
                    };
                    cx.notify();
                });
            };
            let label = div().min_w_0().truncate().child(path.clone());
            rows.push(labelled_check(SharedString::from(path.clone()), path.clone(), self.picked.contains(path), disabled, label, pick, window, cx).gap(px(8.)));
        }
        let list = div().id("files").role(Role::Group).aria_label("Files to commit").flex().flex_col().child("Files to commit").children(rows);
        ScrollArea::plain("files-to-commit", ScrollbarAxis::Vertical).max_h(px(128.)).child(list).into_any_element()
    }
}

/// The question before a commit where it is unusual, over its message.
fn confirm(bar: WeakEntity<CommitBar>, question: Question, message: SharedString, window: &mut Window, cx: &mut App) {
    let title = question.title.clone();
    Dialog::new(move |dialog, _, cx| {
        let look = look(cx).tokens.clone();
        let (no, yes, bar, reason) = (dialog.clone(), dialog.clone(), bar.clone(), question.reason);
        let commit = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            yes.close(window, cx);
            let _ = bar.update(cx, |bar, cx| bar.commit(Some(reason), window, cx));
        };
        let buttons = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Cancel", cx)).on_click(move |_, window, cx| no.close(window, cx)))
            .child(Button::new("confirm").size_of(Size::Sm).label(question.confirm.clone()).on_click(commit));
        let text = xs(div()).border_1().border_color(look.border).bg(look.surface).p(px(8.)).font_family(mono_family(cx)).child(message.clone());
        div().child(Header::new(dialog).title(question.title.clone()).description(question.description.clone())).child(body().child(div().flex().flex_col().gap(px(12.)).child(text).child(buttons)))
    })
    .alert()
    .name(title)
    .w(px(448.))
    .open(window, cx);
}

impl Render for CommitBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<CommitBar>) -> impl IntoElement {
        let Some(snapshot) = self.shown() else { return gpui_kit::Empty.into_any_element() };
        let look = look(cx).tokens.clone();
        let counts = counts(&snapshot.files);
        let mode = mode_of(self.chosen, &self.picked, &snapshot);
        let submitting = self.submitting.is_some();
        let selected = if let CommitMode::Paths { paths } = mode_of(Chosen::Paths, &self.picked, &snapshot) { paths.len() } else { 0 };
        let (value, label) = match &mode {
            CommitMode::Paths { .. } => ("paths", format!("Commit selected ({selected})")),
            CommitMode::Staged => ("staged", format!("Commit staged ({})", counts.staged)),
            CommitMode::All => ("all", format!("Commit all ({})", counts.total)),
        };
        let hint = if counts.conflicted > 0 { "Resolve merge conflicts before committing…" } else { "Commit message (subject, blank line, optional body)…" };
        let error = self.error.clone().map(|error| self.refused(error, window, cx));
        let outcome = self.outcome.clone().map(|outcome| self.made(&outcome, window, cx));
        let files = matches!(mode, CommitMode::Paths { .. }).then(|| self.files(&snapshot, window, cx));
        let this = cx.weak_entity();
        let choices = [
            Choice::new("staged", format!("Staged ({})", counts.staged)).disabled(counts.staged == 0),
            Choice::new("paths", format!("Selected files ({selected})")),
            Choice::new("all", format!("All changes ({})", counts.total)),
        ];
        let scope = small_pick(
            "commit-scope",
            "Commit scope",
            value,
            choices,
            move |value, _, cx| {
                let _ = this.update(cx, |bar, cx| {
                    bar.chosen = match value.as_ref() {
                        "staged" => Chosen::Staged,
                        "paths" => Chosen::Paths,
                        _ => Chosen::All,
                    };
                    cx.notify();
                });
            },
            cx,
        );
        let commit = Button::new("commit")
            .size_of(Size::Sm)
            .icon("git-commit-horizontal", 14.)
            .label(if submitting { "Committing…".into() } else { label })
            .disabled(self.busy || submitting || !can_commit(&mode, counts))
            .on_click(cx.listener(|bar, _, window, cx| bar.press(window, cx)));
        let edge = if self.message.focus_handle(cx).is_focused(window) { fade(look.foreground, 0.4) } else { look.border };
        let field = xs(Textarea::new(&self.message, "Commit message")).w_full().h(px(self.tall.max(48.))).min_h(px(48.)).rounded(px(0.)).border_color(edge).bg(look.background).px(px(0.)).py(px(0.));
        let empty = self.message.read(cx).value().is_empty();
        // The engine counts the blank a line ends with, so the words get as much more room as it takes.
        let message = div().relative().overflow_hidden().child(field).when(empty, |field| field.child(ghost(hint, cx).left(px(11.)).right(px(7.5)).top(px(7.)))).child(self.grip(cx));
        let wide = page_width(window, cx) >= 640.;
        let row = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .when(wide, |row| row.flex_row().items_end())
            .child(div().min_w_0().when(wide, |field| field.flex_1()).child(message))
            .child(div().flex().flex_none().flex_wrap().items_center().gap(px(6.)).child(scope.h(px(30.)).min_h(px(30.)).disabled(submitting)).child(commit));
        xs(div())
            .id("commit-bar")
            .data("testid", "review-commit-bar")
            .debug_selector(|| "review-commit-bar".into())
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.))
            .border_t_1()
            .border_color(look.border)
            .bg(look.surface)
            .px(px(12.))
            .py(px(8.))
            .children(error)
            .children(outcome)
            .children(files)
            .child(row)
            .into_any_element()
    }
}
