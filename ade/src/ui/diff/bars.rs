//! What the Diff tab shows around the review: the mode and its scopes, the review's tools, finding, and the comments
//! that wait to be sent (`diff-tab.tsx`, `diff-find.tsx`, `ReviewCheckout`).

use ade_core::review::git::{CheckoutInfo, DiffScope, ReviewMode, ReviewSnapshot};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, ClickEvent, Context, Div, Empty, Focusable as _, FontWeight, KeyDownEvent, Role, SharedString, Stateful, Window, div, px};

use super::Diff;
use super::model::{counts, default_scope, eval_builder, reach};
use super::parts::{hint, small_pick};
use super::recorded;
use crate::look::{fade, look, mono_family, page_width, radius, text};
use crate::prefs;
use crate::ui::files::comments;
use crate::ui::forge::parts::{pressable, sm, xs};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dropdown_menu::{self, dropdown_menu};
use crate::ui::kit::input::Input;
use crate::ui::kit::menu::Item;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::Choice;
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::{Keys, tip};

fn quiet(id: &'static str) -> Button {
    Button::new(id).variant(Variant::Ghost).size_of(Size::Sm)
}

/// "name (branch) [worktree] · 3", as a checkout is listed.
fn checkout_name(checkout: &CheckoutInfo) -> String {
    let branch = match (checkout.detached, checkout.branch.as_str()) {
        (true, _) => "detached",
        (_, "") => "HEAD",
        (_, branch) => branch,
    };
    let count = if checkout.changed_count > 0 { format!(" · {}", checkout.changed_count) } else { String::new() };
    format!("{} ({branch}){}{count}", checkout.repo_name, if checkout.linked { " [worktree]" } else { "" })
}

/// The list's word for a scope.
fn kind(scope: &DiffScope) -> &'static str {
    match scope {
        DiffScope::Turn { .. } => "turn",
        DiffScope::Session => "session",
        DiffScope::Unstaged => "unstaged",
        DiffScope::Staged => "staged",
        DiffScope::Uncommitted => "uncommitted",
        DiffScope::Branch { .. } => "branch",
        DiffScope::Commit { .. } => "commit",
    }
}

fn scope_of(kind: &str, snapshot: &ReviewSnapshot) -> Option<DiffScope> {
    Some(match kind {
        "turn" => DiffScope::Turn { turn_index: None },
        "session" => DiffScope::Session,
        "unstaged" => DiffScope::Unstaged,
        "staged" => DiffScope::Staged,
        "uncommitted" => DiffScope::Uncommitted,
        "branch" => DiffScope::Branch { against: None },
        _ => DiffScope::Commit { sha: snapshot.commits.first()?.sha.clone() },
    })
}

impl Diff {
    pub(super) fn filters(&mut self, _: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let ignore = prefs::get(cx).diff_ignore_whitespace;
        let whitespace = quiet("whitespace").label(if ignore { "Whitespace ignored" } else { "Ignore whitespace" }).name("Ignore whitespace on server").pressed(ignore);
        let whitespace = whitespace.on_click(move |_, _, cx| prefs::change(cx, |prefs| prefs.diff_ignore_whitespace = !ignore));
        let hidden = if self.hide_tests && self.hidden > 0 { format!("Tests hidden ({})", self.hidden) } else { "Hide tests".into() };
        let tests = quiet("tests").label(hidden).name("Hide test files").pressed(self.hide_tests).on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.hide_tests(cx)));
        div().flex().flex_wrap().items_center().gap(px(4.)).child(whitespace).child(tests).into_any_element()
    }

    pub(super) fn tools(&mut self, _: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let marks = quiet("marks").label("¶").name("Mark tabs and trailing whitespace").pressed(self.mark_whitespace).on_click(cx.listener(|diff, _: &ClickEvent, _, cx| {
            diff.mark_whitespace = !diff.mark_whitespace;
            diff.look_for(cx);
        }));
        let find = quiet("find")
            .name("Find in diff")
            .pressed(self.finding)
            .icon("search", 14.)
            .track_focus(&self.find_button)
            .on_click(cx.listener(|diff, _: &ClickEvent, window, cx| diff.find(!diff.finding, window, cx)));
        let refresh = quiet("refresh").name("Refresh diff").icon("refresh-cw", 14.).disabled(self.snapshot.read(cx).loading).on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.refresh_all(cx)));
        div().flex().items_center().gap(px(4.)).child(marks).child(find).child(refresh).into_any_element()
    }

    pub(super) fn find_bar(&mut self, window: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let none = self.matches.is_empty();
        let counter = match (self.query.read(cx).value().trim().is_empty(), none) {
            (true, _) => String::new(),
            (_, true) => "0 matches".into(),
            _ => format!("{}/{}", self.match_at + 1, self.matches.len()),
        };
        let place = self.matches.get(self.match_at).filter(|_| page_width(window, cx) >= 768.).map(|found| {
            let line = found.line.map(|line| format!(":{line}")).unwrap_or_default();
            tip(div().id("place").max_w(px(176.)).truncate().text_color(look.text_muted).child(format!("{}{line}", found.file)), found.file.clone())
        });
        let step = |id: &'static str, name: &'static str, image: &str, keys: &'static str, forward: bool| {
            quiet(id).name(name).tooltip(name).tip_keys(Keys::Pressed(keys.into())).icon(image, 14.).disabled(none).on_click(cx.listener(move |diff, _: &ClickEvent, _, cx| diff.step(forward, cx)))
        };
        let edge = if self.query.focus_handle(cx).is_focused(window) { fade(look.foreground, 0.4) } else { look.border };
        let field = xs(Input::new(&self.query, "Search diff lines")).h(px(26.)).min_h(px(26.)).rounded(radius::SM).border_1().border_color(edge).bg(look.background).px(px(8.)).py(px(4.));
        let leave = cx.listener(|diff, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                diff.find(false, window, cx);
            }
        });
        xs(div())
            .id("find-bar")
            .role(Role::Search)
            .aria_label("Find in diff")
            .on_key_down(leave)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(look.border)
            .bg(look.surface)
            .px(px(12.))
            .py(px(6.))
            .child(icon("search", 14.).flex_none().text_color(look.text_muted))
            .child(div().relative().flex_1().min_w_0().child(field).when(self.query.read(cx).value().is_empty(), |field| field.child(hint("Find in diff…", cx).left(px(9.)).top(px(5.)))))
            .child(div().id("counter").role(Role::Status).aria_label(counter.clone()).flex_none().font_features(tabular()).text_color(look.text_secondary).child(counter))
            .children(place)
            .child(step("previous", "Previous match", "chevron-up", "shift+enter", false))
            .child(step("next", "Next match", "chevron-down", "enter", true))
            .child(
                quiet("close")
                    .name("Close find")
                    .tooltip("Close find")
                    .tip_keys(Keys::Pressed("escape".into()))
                    .icon("close", 14.)
                    .on_click(cx.listener(|diff, _: &ClickEvent, window, cx| diff.find(false, window, cx))),
            )
            .into_any_element()
    }

    /// What was recorded of an edit whose file the diff does not have.
    fn recorded(&self, cx: &mut Context<Diff>) -> Option<AnyElement> {
        let opening = self.opening.as_ref()?;
        let words = "Showing the change recorded in this conversation. The file isn’t in the current diff.";
        let dismiss = quiet("dismiss-recorded").label("Dismiss").on_click(cx.listener(|diff, _: &ClickEvent, _, cx| {
            diff.opening = None;
            cx.notify();
        }));
        let head = div().mb(px(4.)).flex().items_center().justify_between().gap(px(8.)).child(div().id("told").role(Role::Status).aria_label(words).min_w_0().child(words)).child(dismiss);
        let inside = xs(div()).p(px(8.)).child(head).child(recorded::view(opening, cx));
        let list = ScrollArea::plain("recorded-change", gpui_kit::base::ScrollbarAxis::Vertical).name("Recorded change").max_h(px(256.)).child(inside);
        Some(div().flex_none().border_b_1().border_color(look(cx).border).child(list).into_any_element())
    }

    fn failed(&self, error: SharedString, cx: &mut Context<Diff>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let back = |id: &'static str, label: &'static str, scope: DiffScope| {
            Button::new(id).size_of(Size::Sm).label(label).on_click(cx.listener(move |diff, _: &ClickEvent, _, cx| diff.choose(diff.mode, scope.clone(), diff.checkout.clone(), cx)))
        };
        let reset = match &self.scope {
            DiffScope::Branch { against: Some(_) } => Some(back("reset", "Compare with start commit", DiffScope::Branch { against: None })),
            DiffScope::Commit { .. } => Some(back("reset", "Back to uncommitted changes", DiffScope::Uncommitted)),
            _ => None,
        };
        let retry = quiet("retry").label("Retry").on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.refresh_all(cx)));
        sm(div())
            .id("review-error")
            .role(Role::Alert)
            .aria_label(error.clone())
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(look.danger).child(error))
            .children(self.recorded(cx))
            .child(xs(div()).text_color(look.text_secondary).child("Your draft review comments were preserved. Reset the comparison base or refresh to recover."))
            .child(div().flex().flex_wrap().items_center().gap(px(8.)).children(reset).child(retry))
            .into_any_element()
    }

    fn no_repository(&self, cx: &mut Context<Diff>) -> AnyElement {
        let look = look(cx).tokens.clone();
        sm(div())
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .p(px(24.))
            .text_center()
            .child(icon("git-branch", 24.).mb(px(4.)).text_color(look.text_muted))
            .child(div().font_weight(FontWeight::MEDIUM).child("No repository"))
            .children(self.recorded(cx))
            .child(text(div(), 400, 12., 20.).max_w(px(208.)).text_color(look.text_secondary).child(crate::ui::kit::label::Label::new("Open a Git project to review changes here.").pretty()))
            .into_any_element()
    }

    fn mode_tab(&self, mode: ReviewMode, window: &mut Window, cx: &mut Context<Diff>) -> Stateful<Div> {
        let (label, own) = (if mode == ReviewMode::Changes { "/changes" } else { "/git" }, self.mode == mode);
        let (tab, _) = pressable(label, label, (px(0.), 0.), false, cx.listener(move |diff, _: &ClickEvent, _, cx| diff.switch(mode, cx)), window, cx);
        let look = look(cx);
        let strong = look.foreground;
        let tab = tab.role(Role::Tab).aria_selected(own).px(px(8.)).py(px(2.)).font_weight(FontWeight::MEDIUM).child(label);
        if own { tab.bg(look.surface_muted).text_color(strong) } else { tab.text_color(look.text_secondary).hover(move |tab| tab.text_color(strong)) }
    }

    fn scopes(&self, snapshot: &ReviewSnapshot, cx: &mut Context<Diff>) -> Div {
        let this = cx.weak_entity();
        let set = move |scope: Option<DiffScope>, cx: &mut gpui_kit::App| {
            let Some(scope) = scope else { return };
            let _ = this.update(cx, |diff, cx| diff.choose(diff.mode, scope, diff.checkout.clone(), cx));
        };
        let of = snapshot.clone();
        let pick = {
            let set = set.clone();
            move |value: &SharedString, _: &mut Window, cx: &mut gpui_kit::App| set(scope_of(value, &of), cx)
        };
        let first = if self.mode == ReviewMode::Changes {
            let choices = [Choice::new("turn", "Turn changes"), Choice::new("session", "Session changes"), Choice::new("branch", "Branch vs base")];
            small_pick("changes-scope", "Changes scope", kind(&self.scope), choices, pick, cx)
        } else {
            let counts = counts(&snapshot.files);
            let choices = [
                Choice::new("uncommitted", format!("Uncommitted ({})", counts.total)),
                Choice::new("unstaged", format!("Unstaged ({})", counts.unstaged + counts.untracked)),
                Choice::new("staged", format!("Staged ({})", counts.staged)),
                Choice::new("branch", "Branch vs base"),
                Choice::new("commit", format!("Commits ({})", snapshot.commits.len())).disabled(snapshot.commits.is_empty()),
            ];
            small_pick("git-scope", "Git scope", kind(&self.scope), choices, pick, cx)
        };
        let second = match &self.scope {
            DiffScope::Turn { turn_index } if !snapshot.turns.is_empty() => {
                let turns = snapshot.turns.iter().map(|turn| {
                    let prompt = if turn.prompt.is_empty() { String::new() } else { format!(" · {}", turn.prompt) };
                    Choice::new(turn.index.to_string(), format!("Turn {}{prompt} ({})", turn.index + 1, turn.files.len()))
                });
                let value = turn_index.map(|index| index.to_string()).unwrap_or_default();
                let choices = std::iter::once(Choice::new("", "Latest turn")).chain(turns);
                Some(small_pick("turn", "Turn selector", value, choices, move |value, _, cx| set(Some(DiffScope::Turn { turn_index: value.parse().ok() }), cx), cx).max_w(px(224.)))
            }
            DiffScope::Branch { against } => {
                let choices = std::iter::once(Choice::new("", "Start commit")).chain(snapshot.refs.iter().map(|name| Choice::new(name.clone(), name.clone())));
                let change =
                    move |value: &SharedString, _: &mut Window, cx: &mut gpui_kit::App| set(Some(DiffScope::Branch { against: Some(value.to_string()).filter(|value| !value.is_empty()) }), cx);
                Some(small_pick("base", "Diff base", against.clone().unwrap_or_default(), choices, change, cx))
            }
            DiffScope::Commit { sha } if !snapshot.commits.is_empty() => {
                let choices = snapshot.commits.iter().map(|commit| Choice::new(commit.sha.clone(), format!("{} · {}", commit.short_sha, commit.subject)));
                Some(small_pick("commit", "Commit selector", sha.clone(), choices, move |value, _, cx| set(Some(DiffScope::Commit { sha: value.to_string() }), cx), cx).max_w(px(256.)))
            }
            _ => None,
        };
        div().flex().flex_wrap().min_w_0().max_w_full().items_center().gap(px(6.)).child(first).children(second)
    }

    fn mode_bar(&mut self, snapshot: &ReviewSnapshot, window: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let git = self.mode == ReviewMode::Git;
        let info = self.info(cx);
        let reach = info.as_ref().map(reach);
        let (served, remote) = reach.map_or((false, false), |reach| (reach.served, reach.remote));
        let checkouts = self.checkouts.data(cx).cloned().unwrap_or_default();
        let current = self.checkout.as_ref().is_none_or(|own| checkouts.iter().any(|checkout| checkout.path == *own && checkout.is_current));
        let tabs = div().id("mode").role(Role::TabList).aria_label("Review mode").flex().border_1().border_color(look.border).bg(look.background).p(px(2.));
        let tabs = tabs.child(self.mode_tab(ReviewMode::Changes, window, cx)).child(self.mode_tab(ReviewMode::Git, window, cx));
        let ends = info.as_ref().is_some_and(|info| {
            info.remote_cwd.as_deref().is_none_or(str::is_empty) && info.branch.as_ref().is_some_and(|branch| !branch.is_empty()) && !info.project.is_empty() && info.project != info.cwd
        });
        let finish = (git && current && !remote && ends).then(|| self.finish.clone());
        let checkout = (git && checkouts.len() > 1).then(|| {
            let this = cx.weak_entity();
            let own = self.checkout.clone().or_else(|| checkouts.iter().find(|checkout| checkout.is_current).map(|checkout| checkout.path.clone())).unwrap_or_default();
            let choices = checkouts.iter().map(|checkout| Choice::new(checkout.path.clone(), checkout_name(checkout)));
            let change = move |value: &SharedString, _: &mut Window, cx: &mut gpui_kit::App| {
                let _ = this.update(cx, |diff, cx| {
                    diff.problem = None;
                    diff.choose(diff.mode, diff.scope.clone(), Some(value.to_string()), cx);
                });
            };
            small_pick("checkout", "Repository checkout", own, choices, change, cx).h(px(26.)).min_h(px(26.)).max_w(px(208.))
        });
        let badge = |ground| div().flex_none().px(px(6.)).py(px(2.)).font_weight(FontWeight::MEDIUM).bg(ground);
        let branch: SharedString = if snapshot.branch.is_empty() { "HEAD".into() } else { snapshot.branch.clone().into() };
        let on = if snapshot.detached {
            badge(look.surface_muted).text_color(look.warning).child("detached HEAD").into_any_element()
        } else {
            tip(div().id("branch").min_w_0().truncate().font_family(mono_family(cx)).text_color(look.foreground).child(branch.clone()), branch).into_any_element()
        };
        let from: SharedString = snapshot.start_from.clone().into();
        let about = div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .max_w_full()
            .items_center()
            .gap(px(4.))
            .text_color(look.text_secondary)
            .child("→")
            .child(on)
            .when(!from.is_empty(), |about| about.child(tip(div().id("from").min_w_0().truncate().child(format!("from {from}")), from.clone())))
            .when(!snapshot.conflicts.is_empty(), |about| about.child(badge(fade(look.danger, 0.15)).text_color(look.danger).child(format!("{} conflicted", snapshot.conflicts.len()))))
            .when(snapshot.truncated, |about| about.child("· cut at 3 MiB"))
            .when(snapshot.omitted > 0, |about| about.child(format!("· {} untracked omitted", snapshot.omitted)));
        let running = self.commanding.is_some();
        let start = (served && !remote && self.scope == default_scope(ReviewMode::Git)).then(|| {
            Button::new("review-changes")
                .variant(Variant::Secondary)
                .size_of(Size::Sm)
                .label("Review changes")
                .tooltip(if current { "Run /code-review on uncommitted changes" } else { "Select this session’s checkout to start a review" })
                .disabled(running || !current || snapshot.files.is_empty())
                .on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.command("/code-review".into(), true, cx)))
        });
        let (this, base) = (cx.weak_entity(), snapshot.base_ref.clone());
        let refused = running || served && (remote || !current);
        let build = dropdown_menu("eval-builder")
            .disabled(refused)
            .trigger(move |trigger| dropdown_menu::Button::new("open", "Eval Builder", trigger).disabled(refused).icon("wand-sparkles", 14.))
            .content(move |items, _, _| {
                let run = |label: &'static str, reviewer: bool| {
                    let (this, command) = (this.clone(), eval_builder(reviewer, &base));
                    Item::new(label).on_select(move |_, cx| drop(this.update(cx, |diff, cx| diff.command(command.clone(), served, cx))))
                };
                items.item(run("Run /eval-builder (code review)", false)).item(run("Run /eval-builder reviewer (auto-mode)", true))
            });
        xs(div())
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(look.border)
            .bg(fade(look.surface, 0.5))
            .px(px(12.))
            .py(px(6.))
            .child(tabs)
            .child(self.scopes(snapshot, cx))
            .children(finish)
            .children(checkout)
            .child(about)
            .child(div().flex_1())
            .children(start)
            .child(build)
            .into_any_element()
    }

    fn problem_bar(&self, cx: &mut Context<Diff>) -> Option<AnyElement> {
        let problem = self.problem.clone()?;
        let danger = look(cx).danger;
        let bar = xs(div()).id("review-action-error").debug_selector(|| "review-action-error".into()).role(Role::Alert).aria_label(problem.clone());
        let bar = bar.flex().flex_none().items_center().gap(px(8.)).border_b_1().border_color(fade(danger, 0.3)).bg(fade(danger, 0.1)).px(px(12.)).py(px(6.)).text_color(danger);
        let refresh = quiet("refresh-error").label("Refresh").on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.refresh_all(cx)));
        let dismiss = quiet("dismiss-error").label("Dismiss").on_click(cx.listener(|diff, _: &ClickEvent, _, cx| {
            diff.problem = None;
            cx.notify();
        }));
        Some(bar.child(icon("circle-alert", 14.).flex_none()).child(div().min_w_0().flex_1().child(problem)).child(refresh).child(dismiss).into_any_element())
    }

    fn comments_bar(&self, cx: &mut Context<Diff>) -> Option<AnyElement> {
        let key = self.key();
        let count = comments::read(&key, cx).len();
        if count == 0 {
            return None;
        }
        let look = look(cx).tokens.clone();
        let problem = comments::problem(&key, cx);
        let send = match (problem.is_some(), count) {
            (true, _) => "Retry send".to_string(),
            (_, 1) => "Send 1 comment".into(),
            _ => format!("Send {count} comments"),
        };
        let (color, words) = match problem {
            Some(problem) => (look.danger, format!("Could not send comments ({problem}). Your draft comments were preserved.")),
            None => (look.text_secondary, "The agent receives every comment in one prompt.".into()),
        };
        let busy = comments::busy(&key, cx);
        let clear = quiet("clear-comments").label("Clear").on_click(cx.listener(|diff, _: &ClickEvent, _, cx| comments::set(diff.key(), Vec::new(), cx)));
        let send = Button::new("send-comments").size_of(Size::Sm).label(send).disabled(busy).on_click(cx.listener(|diff, _: &ClickEvent, _, cx| comments::send(diff.key(), cx)));
        let bar = xs(div()).id("comments-bar").data("testid", "review-comments-bar").debug_selector(|| "review-comments-bar".into()).flex().flex_none().flex_wrap().items_center().gap(px(8.));
        let bar = bar.border_t_1().border_color(look.border_subtle).bg(look.surface).px(px(12.)).py(px(8.));
        Some(bar.child(div().min_w_0().flex_1().text_color(color).child(words)).child(clear).child(send).into_any_element())
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Diff>) {
        let stroke = &event.keystroke;
        let held = if cfg!(target_os = "macos") { stroke.modifiers.platform } else { stroke.modifiers.control };
        match (held && !stroke.modifiers.alt, stroke.modifiers.shift, stroke.key.as_str()) {
            (true, false, "f") => self.find(true, window, cx),
            (true, true, "r") => self.refresh_all(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Diff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Diff>) -> impl IntoElement {
        let name = if self.own { "review_diff" } else { "diff" };
        div().id("diff-tab").key_context("Diff").data("testid", name).size_full().child(self.page(window, cx))
    }
}

impl Diff {
    fn page(&mut self, window: &mut Window, cx: &mut Context<Diff>) -> Stateful<Div> {
        self.follow(cx);
        let colors = if prefs::get(cx).diff_color_scheme == prefs::DiffColors::BlueOrange { "blue-orange" } else { "red-green" };
        let root =
            div().id("review-root").data("diff-colors", colors).debug_selector(|| "review-root".into()).track_focus(&self.focus).flex().flex_col().size_full().on_key_down(cx.listener(Diff::key_down));
        if let Some(error) = self.snapshot.error(cx).cloned() {
            return root.child(self.failed(error, cx));
        }
        let Some(taken) = self.taken.clone() else { return root.child(Empty) };
        let Some(snapshot) = taken.as_ref() else { return root.child(self.no_repository(cx)) };
        let commit = self.commit_bar(cx);
        root.child(self.mode_bar(snapshot, window, cx))
            .children(self.problem_bar(cx))
            .children(self.recorded(cx))
            .child(div().flex_1().min_h_0().child(self.review.clone()))
            .children(self.comments_bar(cx))
            .children(commit)
    }
}
