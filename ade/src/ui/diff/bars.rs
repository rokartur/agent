//! What the Diff tab shows around the review: the mode and its scopes, the review's tools, finding, and the comments
//! that wait to be sent (`diff-tab.tsx`, `diff-find.tsx`, `ReviewCheckout`).

use std::rc::Rc;

use ade_core::review::git::{CheckoutInfo, CommitSummary, DiffScope, ReviewMode, ReviewSnapshot, TurnSummary};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, ClickEvent, Context, Div, Empty, Focusable as _, FontWeight, Hsla, KeyDownEvent, Pixels, Role, SharedString, Stateful, Toggled, Window, canvas, div, px};

use super::Diff;
use super::model::{default_scope, eval_builder, reach};
use super::parts::{hint, tiny};
use super::recorded;
use crate::look::{fade, look, mono_family, page_width, radius, text};
use crate::prefs;
use crate::ui::composer::limits::grouped;
use crate::ui::files::comments;
use crate::ui::forge::parts::{pressable, sm, xs};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::diff_review::{View, plural};
use crate::ui::kit::dropdown_menu::{self, dropdown_menu};
use crate::ui::kit::input::Input;
use crate::ui::kit::menu::{Align, Item};
use crate::ui::kit::scroll_area::ScrollArea;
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

/// What a scope is called.
fn scope_name(scope: &DiffScope, snapshot: &ReviewSnapshot) -> SharedString {
    match scope {
        DiffScope::Turn { turn_index: None } => "Latest turn".into(),
        DiffScope::Turn { turn_index: Some(index) } => format!("Turn {}", index + 1).into(),
        DiffScope::Session => "This thread".into(),
        DiffScope::Unstaged => "Unstaged".into(),
        DiffScope::Staged => "Staged".into(),
        DiffScope::Uncommitted => "Uncommitted".into(),
        DiffScope::Branch { .. } => "Changes".into(),
        DiffScope::Commit { sha } => snapshot.commits.iter().find(|commit| commit.sha == *sha).map_or_else(|| "Commit".into(), |commit| commit.subject.clone().into()),
    }
}

/// Changes of the agent and those of Git are read in different ways.
pub(super) fn mode_of(scope: &DiffScope) -> ReviewMode {
    if matches!(scope, DiffScope::Turn { .. } | DiffScope::Session) { ReviewMode::Changes } else { ReviewMode::Git }
}

/// What cannot be seen in the diff itself.
fn notes(snapshot: &ReviewSnapshot) -> Vec<String> {
    let mut notes = Vec::new();
    if snapshot.detached {
        notes.push("Detached HEAD.".into());
    }
    if !snapshot.conflicts.is_empty() {
        notes.push(format!("{} conflicted.", plural(snapshot.conflicts.len(), "file")));
    }
    if snapshot.truncated {
        notes.push("This preview exceeds the size limit. Changes shown are incomplete.".into());
    }
    if snapshot.omitted > 0 {
        notes.push(format!("{} left out.", plural(snapshot.omitted as usize, "untracked file")));
    }
    notes
}

/// A button of the header, 28 px, pressed while what it stands for is on.
fn toggle(id: &'static str, glyph: &str, name: &'static str, on: bool) -> Button {
    tool(id, glyph, name).pressed(on)
}

fn tool(id: &'static str, glyph: &str, name: &'static str) -> Button {
    quiet(id).size(px(28.)).min_h_0().p_0().icon(glyph, 14.).name(name).tooltip(name)
}

impl Diff {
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

    /// A row of the scope menu.
    fn scope_item(&self, scope: DiffScope, name: impl Into<SharedString>, cx: &mut Context<Diff>) -> Item {
        let (this, chosen) = (cx.weak_entity(), self.scope == scope);
        Item::new(name).chosen(chosen).on_select(move |_, cx| drop(this.update(cx, |diff, cx| diff.pick(scope.clone(), cx))))
    }

    fn scope_menu(&self, snapshot: &ReviewSnapshot, shrinks: bool, cx: &mut Context<Diff>) -> impl IntoElement + use<> {
        let name = scope_name(&self.scope, snapshot);
        let (this, turns, commits) = (cx.weak_entity(), Rc::new(snapshot.turns.clone()), Rc::new(snapshot.commits.clone()));
        let ground = look(cx).surface_muted;
        dropdown_menu("diff-scope")
            .align(Align::Start)
            .trigger(move |trigger| {
                let label = format!("Diff scope: {name}");
                text(dropdown_menu::Button::new("scope", label, trigger), 500, 12., 16.)
                    .h(px(24.))
                    .min_h_0()
                    .min_w(px(56.))
                    .when(!shrinks, |button| button.flex_none())
                    .px(px(7.))
                    .gap(px(6.))
                    .bg(ground)
                    .child(div().min_w_0().truncate().child(name))
                    .child(chevron())
            })
            .content(move |items, _, cx| {
                let Some(diff) = this.upgrade() else { return items };
                diff.update(cx, |diff, cx| {
                    let base = if let DiffScope::Branch { against } = &diff.scope { against.clone() } else { None };
                    let items = items
                        .item(diff.scope_item(DiffScope::Branch { against: base }, "Changes", cx))
                        .item(diff.scope_item(DiffScope::Uncommitted, "Uncommitted", cx))
                        .item(diff.scope_item(DiffScope::Unstaged, "Unstaged", cx))
                        .item(diff.scope_item(DiffScope::Staged, "Staged", cx))
                        .item(diff.scope_item(DiffScope::Turn { turn_index: None }, "Latest turn", cx))
                        .item(diff.scope_item(DiffScope::Session, "This thread", cx));
                    let (of, listed) = (this.clone(), turns.clone());
                    let items = items.submenu(Item::new("Turn").disabled(turns.is_empty()), move |items, _, cx| {
                        let rows = of.update(cx, |diff, cx| listed.iter().map(|turn| diff.scope_item(DiffScope::Turn { turn_index: Some(turn.index) }, turn_name(turn), cx)).collect::<Vec<_>>());
                        items.max_h(px(320.)).max_w(px(384.)).items(rows.unwrap_or_default())
                    });
                    let (of, listed) = (this.clone(), commits.clone());
                    items.submenu(Item::new("Commits").disabled(commits.is_empty()), move |items, _, cx| {
                        let rows = of.update(cx, |diff, cx| {
                            let muted = look(cx).text_muted;
                            let row = |commit: &CommitSummary, cx: &mut Context<Diff>| {
                                let sha = div().flex_none().font_family(mono_family(cx)).text_size(px(12.)).text_color(muted).child(commit.short_sha.clone());
                                let row = div().flex().flex_1().min_w_0().items_center().gap(px(12.)).child(div().flex_1().min_w_0().truncate().child(commit.subject.clone())).child(sha);
                                diff.scope_item(DiffScope::Commit { sha: commit.sha.clone() }, format!("{} {}", commit.short_sha, commit.subject), cx).child(row)
                            };
                            listed.iter().map(|commit| row(commit, cx)).collect::<Vec<_>>()
                        });
                        items.max_h(px(320.)).w(px(384.)).items(rows.unwrap_or_default())
                    })
                })
            })
    }

    /// "feature -> main", whose second name chooses another base.
    fn compared(&self, against: Option<&String>, snapshot: &ReviewSnapshot, cx: &mut Context<Diff>) -> AnyElement {
        let muted = look(cx).text_muted;
        let head: SharedString = if snapshot.branch.is_empty() { "HEAD".into() } else { snapshot.branch.clone().into() };
        let from = if snapshot.start_from.is_empty() { "Start commit" } else { snapshot.start_from.as_str() };
        let base: SharedString = against.map_or(from, String::as_str).to_string().into();
        let both = format!("{head} → {base}");
        let (this, refs, chosen) = (cx.weak_entity(), Rc::new(snapshot.refs.clone()), against.cloned());
        let picker = dropdown_menu("diff-base")
            .align(Align::Start)
            .trigger(move |trigger| {
                let label = format!("Change comparison target. Currently {base}");
                let button = text(dropdown_menu::Button::new("base", label, trigger), 500, 12., 16.).h(px(24.)).min_h_0().min_w(px(36.)).max_w(px(192.)).px(px(7.)).gap(px(6.));
                button.bg(gpui_kit::transparent_black()).text_color(muted).child(div().min_w_0().truncate().child(base)).child(chevron())
            })
            .content(move |items, _, cx| {
                let rows = this.update(cx, |diff, cx| {
                    let row = |against: Option<String>, name: String, cx: &mut Context<Diff>| {
                        let own = chosen == against;
                        diff.scope_item(DiffScope::Branch { against }, name, cx).chosen(own)
                    };
                    std::iter::once(row(None, "Automatic".into(), cx)).chain(refs.iter().map(|name| row(Some(name.clone()), name.clone(), cx))).collect::<Vec<_>>()
                });
                items.w(px(288.)).max_h(px(320.)).items(rows.unwrap_or_default())
            });
        let head = (!self.is_under(NAMES, 320.)).then(|| tip(div().id("head").min_w(px(48.)).max_w(px(192.)).truncate().child(head), both.into()));
        xs(div())
            .id("compared")
            .debug_selector(|| "compared".into())
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .overflow_hidden()
            .text_color(muted)
            .children(head.map(|head| div().flex().min_w_0().items_center().gap(px(8.)).child(head).child(icon("arrow-right", 14.).flex_none().opacity(0.7))))
            .child(picker)
            .into_any_element()
    }

    fn checkout_menu(&self, cx: &mut Context<Diff>) -> Option<AnyElement> {
        let checkouts = self.checkouts.data(cx).cloned().filter(|checkouts| self.mode == ReviewMode::Git && checkouts.len() > 1)?;
        let own = self.checkout.clone().or_else(|| checkouts.iter().find(|checkout| checkout.is_current).map(|checkout| checkout.path.clone())).unwrap_or_default();
        let name: SharedString = checkouts.iter().find(|checkout| checkout.path == own).map_or_else(|| "Checkout".into(), |checkout| checkout.repo_name.clone().into());
        let (this, muted) = (cx.weak_entity(), look(cx).text_muted);
        let menu = dropdown_menu("checkout")
            .align(Align::Start)
            .trigger(move |trigger| {
                let button =
                    text(dropdown_menu::Button::new("checkout", format!("Repository: {name}"), trigger), 500, 12., 16.).h(px(24.)).min_h_0().min_w(px(56.)).max_w(px(192.)).px(px(7.)).gap(px(6.));
                button.bg(gpui_kit::transparent_black()).text_color(muted).child(div().min_w_0().truncate().child(name)).child(chevron())
            })
            .content(move |items, _, _| {
                items.max_h(px(320.)).items(checkouts.iter().map(|checkout| {
                    let (this, path) = (this.clone(), checkout.path.clone());
                    Item::new(checkout_name(checkout)).chosen(path == own).on_select(move |_, cx| {
                        let _ = this.update(cx, |diff, cx| {
                            diff.problem = None;
                            diff.choose(diff.mode, diff.scope.clone(), Some(path.clone()), cx);
                        });
                    })
                }))
            });
        Some(menu.into_any_element())
    }

    /// What T3 Code has no button for: finding, the marks of blanks, the reviews of the agent and the end of a worktree.
    fn more_menu(&self, snapshot: &ReviewSnapshot, cx: &mut Context<Diff>) -> impl IntoElement + use<> {
        let git = self.mode == ReviewMode::Git;
        let info = self.info(cx);
        let (served, remote) = info.as_ref().map(reach).map_or((false, false), |reach| (reach.served, reach.remote));
        let current = self.checkout.as_ref().is_none_or(|own| self.checkouts.data(cx).is_some_and(|all| all.iter().any(|checkout| checkout.path == *own && checkout.is_current)));
        let ends = git
            && current
            && !remote
            && info.as_ref().is_some_and(|info| {
                info.remote_cwd.as_deref().is_none_or(str::is_empty) && info.branch.as_ref().is_some_and(|branch| !branch.is_empty()) && !info.project.is_empty() && info.project != info.cwd
            });
        let running = self.commanding.is_some();
        let review = (served && !remote && self.scope == default_scope(ReviewMode::Git)).then_some(running || !current || snapshot.files.is_empty());
        let refused = running || served && (remote || !current);
        let ending = self.busy.is_some() || self.finish.read(cx).is_pending();
        let (this, finish, base, marked) = (cx.weak_entity(), self.finish.clone(), snapshot.base_ref.clone(), self.mark_whitespace);
        dropdown_menu("diff-more").trigger(|trigger| tool("more", "ellipsis", "More diff actions").track_focus(&trigger.focus)).content(move |items, _, _| {
            let (find, marks, start) = (this.clone(), this.clone(), this.clone());
            let items = items
                .item(Item::new("Find in diff").icon("search").shortcut("mod+f").on_select(move |window, cx| {
                    let find = find.clone();
                    // The menu gives the focus back to its button first.
                    window.defer(cx, move |window, cx| drop(find.update(cx, |diff, cx| diff.find(true, window, cx))));
                }))
                .item(Item::new("Mark tabs and trailing whitespace").checked(marked).on_select(move |_, cx| {
                    let _ = marks.update(cx, |diff, cx| {
                        diff.mark_whitespace = !diff.mark_whitespace;
                        diff.look_for(cx);
                    });
                }))
                .separator();
            let items = match review {
                Some(off) => {
                    items.item(Item::new("Review changes").icon("wand-sparkles").disabled(off).on_select(move |_, cx| drop(start.update(cx, |diff, cx| diff.command("/code-review".into(), true, cx)))))
                }
                None => items,
            };
            let (this, base) = (this.clone(), base.clone());
            let items = items.submenu(Item::new("Eval Builder").icon("wand-sparkles").disabled(refused), move |items, _, _| {
                let run = |label: &'static str, reviewer: bool| {
                    let (this, command) = (this.clone(), eval_builder(reviewer, &base));
                    Item::new(label).on_select(move |_, cx| drop(this.update(cx, |diff, cx| diff.command(command.clone(), served, cx))))
                };
                items.item(run("Run /eval-builder (code review)", false)).item(run("Run /eval-builder reviewer (auto-mode)", true))
            });
            if !ends {
                return items;
            }
            let end = |label: &'static str, merge: bool| {
                let finish = finish.clone();
                Item::new(label).disabled(ending).on_select(move |window, cx| finish.update(cx, |finish, cx| finish.finish(merge, false, window, cx)))
            };
            items.separator().item(end("Merge worktree", true).icon("git-merge")).item(end("Discard worktree", false).icon("delete").danger())
        })
    }

    fn header(&mut self, snapshot: &ReviewSnapshot, window: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let compared = match &self.scope {
            DiffScope::Branch { against } => Some(self.compared(against.as_ref(), snapshot, cx)),
            _ => None,
        };
        let sha = match &self.scope {
            DiffScope::Commit { sha } => {
                let short: String = sha.chars().take(7).collect();
                Some(xs(div()).flex_none().font_family(mono_family(cx)).text_color(look(cx).text_muted).child(short))
            }
            _ => None,
        };
        let (totals, layout, wrapped, closed, none) = {
            let review = self.review.read(cx);
            (review.totals(), review.layout(), review.is_wrapped(), review.all_closed(), review.files().is_empty())
        };
        let loading = self.snapshot.read(cx).loading;
        let refresh =
            tool("refresh", "refresh-cw", if loading { "Refreshing diff" } else { "Refresh diff" }).disabled(loading).on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.refresh_all(cx)));
        let fold = tool("fold", if closed { "chevrons-up-down" } else { "chevrons-down-up" }, if closed { "Expand all files" } else { "Collapse all files" });
        let fold = fold.on_click(cx.listener(move |diff, _: &ClickEvent, _, cx| {
            diff.review.update(cx, |review, cx| review.open_all(closed, cx));
            cx.notify();
        }));
        let wrap = toggle("wrap", "text-wrap", if wrapped { "Disable diff line wrapping" } else { "Enable diff line wrapping" }, wrapped);
        let wrap = wrap.on_click(cx.listener(move |diff, _: &ClickEvent, _, cx| {
            diff.review.update(cx, |review, cx| review.wrap(!wrapped, cx));
            cx.notify();
        }));
        let ignore = prefs::get(cx).diff_ignore_whitespace;
        let blanks = toggle("whitespace", "pilcrow", if ignore { "Show whitespace changes" } else { "Hide whitespace changes" }, ignore);
        let blanks = blanks.on_click(move |_, _, cx| prefs::change(cx, |prefs| prefs.diff_ignore_whitespace = !ignore));
        let tests = self.has_tests().then(|| {
            let told: SharedString = if self.hide_tests { format!("Show {}", plural(self.hidden, "hidden test file")).into() } else { "Hide test files".into() };
            toggle("tests", "flask-conical", "Hide test files", self.hide_tests).tooltip(told).on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.hide_tests(cx)))
        });
        let open = self.tree_open;
        let tree = toggle("tree", "list-tree", if open { "Hide file tree" } else { "Show file tree" }, open).on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.toggle_tree(cx)));
        let more = self.more_menu(snapshot, cx);
        let checkouts = self.checkout_menu(cx);
        let scope = self.scope_menu(snapshot, sha.is_some() || checkouts.is_some(), cx);
        // T3 Code does so under 480 px and with several repositories; the menu at the end takes 32 px more here.
        let cramped = (checkouts.is_some() || compared.is_some()) && self.is_under(TOOLBAR, 520.);
        let layout = (!cramped).then(|| self.layout_group(layout, window, cx));
        let left = div().relative().child(measure(NAMES, cx)).flex().flex_1().min_w_0().items_center().gap(px(12.)).child(scope).children(sha).children(checkouts).children(compared);
        let right = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .children((!none && !cramped).then(|| stat(totals, cx)))
            .child(refresh)
            .children((!none).then_some(fold))
            .children(layout)
            .child(wrap)
            .child(blanks)
            .children(tests)
            .child(tree)
            .child(more);
        div()
            .id("diff-header")
            .data("slot", "diff-review-toolbar")
            .relative()
            .child(measure(TOOLBAR, cx))
            .flex()
            .flex_none()
            .h(px(28.))
            .mb(px(12.))
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(16.))
            .child(left)
            .child(right)
            .into_any_element()
    }

    fn is_under(&self, part: usize, width: f32) -> bool {
        self.widths[part] > 0. && self.widths[part] < width
    }

    fn layout_group(&self, layout: View, window: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let dark = look(cx).dark;
        let look = look(cx).tokens.clone();
        let own = if dark { fade(look.foreground, 0.12) } else { look.background };
        let options = [(View::Unified, "Stacked diff view", "rows-2"), (View::Split, "Split diff view", "columns-2")].map(|(view, name, glyph)| {
            let pick = cx.listener(move |diff, _: &ClickEvent, _, cx| {
                diff.review.update(cx, |review, cx| review.choose_view(view, cx));
                cx.notify();
            });
            let (option, _) = pressable(name, name, (radius::SM, 0.), false, pick, window, cx);
            let on = view == layout;
            let option = option.aria_toggled(if on { Toggled::True } else { Toggled::False }).flex().h(px(24.)).items_center().justify_center().px(px(9.)).rounded(radius::SM);
            let option = if on { option.bg(own).text_color(look.foreground) } else { option.text_color(look.text_muted).hover(|option| option.text_color(look.foreground)) };
            tip(option.child(icon(glyph, 14.)), name.into())
        });
        div()
            .id("diff-layout")
            .role(Role::Group)
            .aria_label("Diff layout")
            .flex()
            .flex_none()
            .gap(px(2.))
            .rounded(radius::MD)
            .bg(fade(look.surface_muted, 0.6))
            .p(px(2.))
            .children(options)
            .into_any_element()
    }

    fn problem_bar(&self, cx: &mut Context<Diff>) -> Option<AnyElement> {
        let problem = self.problem.clone().or_else(|| self.finish.read(cx).error())?;
        let danger = look(cx).danger;
        let bar = xs(div()).id("review-action-error").debug_selector(|| "review-action-error".into()).role(Role::Alert).aria_label(problem.clone());
        let bar = bar.flex().flex_none().items_center().gap(px(8.)).border_b_1().border_color(fade(danger, 0.3)).bg(fade(danger, 0.1)).px(px(12.)).py(px(6.)).text_color(danger);
        let refresh = quiet("refresh-error").label("Refresh").on_click(cx.listener(|diff, _: &ClickEvent, _, cx| diff.refresh_all(cx)));
        let dismiss = quiet("dismiss-error").label("Dismiss").on_click(cx.listener(|diff, _: &ClickEvent, _, cx| {
            diff.problem = None;
            diff.finish.update(cx, |finish, _| finish.forget());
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
        let header = self.header(snapshot, window, cx);
        let finding = self.finding.then(|| self.find_bar(window, cx));
        let column = self.tree_open.then(|| self.column.clone());
        let notes = notes(snapshot).join(" ");
        let told = (!notes.is_empty()).then(|| {
            let look = look(cx);
            let strip = tiny(div()).id("diff-notes").role(Role::Status).aria_label(notes.clone()).flex_none().border_b_1().border_color(fade(look.border, 0.7)).bg(fade(look.surface_muted, 0.4));
            strip.px(px(12.)).py(px(6.)).text_color(look.text_muted).child(notes)
        });
        root.child(header)
            .children(self.problem_bar(cx))
            .children(self.recorded(cx))
            .children(told)
            .children(finding)
            .child(div().relative().flex().flex_1().min_h_0().overflow_hidden().child(self.measure()).child(div().flex_1().min_w_0().h_full().child(self.review.clone())).children(column))
            .children(self.comments_bar(cx))
            .children(commit)
    }
}

const TOOLBAR: usize = 0;
const NAMES: usize = 1;

/// Tells the toolbar how wide this part of it is, for the next frame.
fn measure(part: usize, cx: &mut Context<Diff>) -> impl IntoElement + use<> {
    let this = cx.weak_entity();
    let watch = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let width = f32::from(bounds.size.width);
        if this.read_with(cx, |diff, _| diff.widths[part] != width).unwrap_or(false) {
            window.on_next_frame(move |_, cx| {
                let _ = this.update(cx, |diff, cx| {
                    diff.widths[part] = width;
                    cx.notify();
                });
            });
        }
    };
    canvas(watch, |_, (), _, _| ()).absolute().size_full()
}

/// The mark of a button that opens a menu.
fn chevron() -> AnyElement {
    icon("chevron-down", 14.).flex_none().opacity(0.7).into_any_element()
}

fn turn_name(turn: &TurnSummary) -> String {
    if turn.prompt.is_empty() { format!("Turn {}", turn.index + 1) } else { format!("Turn {} · {}", turn.index + 1, turn.prompt) }
}

/// "+12 -3" in the colors of the diff.
fn stat((added, removed): (usize, usize), cx: &App) -> Div {
    let look = look(cx);
    let of = |sign: &str, count: usize, color: Hsla| div().text_color(color).child(format!("{sign}{}", grouped(count)));
    tiny(div()).flex().flex_none().mr(px(4.)).gap(px(4.)).font_family(mono_family(cx)).font_features(tabular()).child(of("+", added, look.success)).child(of("−", removed, look.danger))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_is_read_from_the_agent_or_from_git() {
        assert_eq!([DiffScope::Session, DiffScope::Turn { turn_index: Some(1) }].map(|scope| mode_of(&scope)), [ReviewMode::Changes; 2]);
        assert_eq!([DiffScope::Staged, DiffScope::Branch { against: None }].map(|scope| mode_of(&scope)), [ReviewMode::Git; 2]);
    }
}
