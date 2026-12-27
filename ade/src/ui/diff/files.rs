//! The files of the checkout with what is staged, and the strip over each file and change of the review
//! (`review-git-panel.tsx`).

use std::rc::Rc;
use std::time::Duration;

use ade_core::review::git::{DiffScope, FileStatusEntry, ReviewSnapshot};
use ade_core::review::hunks::HunkAction;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, ClickEvent, ClipboardItem, Context, Div, Empty, FontWeight, Hsla, Role, SharedString, Stateful, Window, div, px, white};

use super::Diff;
use super::model::{Node, tree};
use super::parts::tiny;
use crate::look::{fade, look, mono_family, text};
use crate::ui::forge::parts::{check, pressable, xs};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::diff_review::{File, Status, is_test_file};
use crate::ui::kit::tooltip::tip;

/// What was asked about and is not answered yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Doubt {
    File(String),
    Change(String, usize),
}

impl Diff {
    /// The staged and unstaged files, each under its folder.
    pub(super) fn checkout_files(&mut self, window: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let Some(snapshot) = self.shown(cx) else { return Empty.into_any_element() };
        let filtered = self.hide_tests && snapshot.files.iter().any(|file| is_test_file(&file.path));
        let files: Vec<FileStatusEntry> = snapshot.files.iter().filter(|file| !self.hide_tests || !is_test_file(&file.path)).cloned().collect();
        let (staged, unstaged): (Vec<_>, Vec<_>) =
            (files.iter().filter(|file| file.staged).cloned().collect(), files.iter().filter(|file| file.unstaged || file.untracked || file.conflicted).cloned().collect());
        let secondary = look(cx).text_secondary;
        let all = (!filtered && !files.is_empty()).then(|| {
            let button = |id: &'static str, label: &'static str, none: bool, stage: bool| {
                Button::new(id)
                    .variant(Variant::Ghost)
                    .size_of(Size::Sm)
                    .label(label)
                    .disabled(self.busy.is_some() || none)
                    .on_click(cx.listener(move |diff, _: &ClickEvent, _, cx| diff.stage_all(stage, cx)))
            };
            div().flex().items_center().gap(px(4.)).px(px(4.)).child(button("stage-all", "Stage all", unstaged.is_empty(), true)).child(button("unstage-all", "Unstage all", staged.is_empty(), false))
        });
        let mut groups = Vec::new();
        for (name, label, files, is_staged) in [("Staged", "Staged files", staged, true), ("Unstaged", "Unstaged files", unstaged, false)] {
            if files.is_empty() {
                continue;
            }
            let nodes = tree(&files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>());
            let head = tiny(div()).flex().items_center().justify_between().px(px(4.)).py(px(2.)).font_weight(FontWeight::MEDIUM).text_color(secondary).child(name).child(files.len().to_string());
            let rows = self.nodes(&nodes, &files, is_staged, window, cx);
            groups.push(div().id(label).role(Role::Region).aria_label(label).flex().flex_col().gap(px(2.)).child(head).children(rows));
        }
        let none = files.is_empty().then(|| div().px(px(8.)).py(px(12.)).text_color(secondary).child(if filtered { "All changed files are hidden." } else { "Working tree is clean." }));
        xs(div()).id("checkout-files").data("testid", "review-git-sidebar").flex().flex_col().gap(px(8.)).children(all).children(groups).children(none).into_any_element()
    }

    fn nodes(&mut self, nodes: &[Node], files: &[FileStatusEntry], staged: bool, window: &mut Window, cx: &mut Context<Diff>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for node in nodes {
            match node {
                Node::File(at) => rows.push(self.file_row(&files[*at], staged, window, cx)),
                Node::Folder { path, name, children } => {
                    let key = format!("{}:{path}", if staged { "staged" } else { "unstaged" });
                    let open = !self.closed.contains(&key);
                    let (border, secondary) = (look(cx).border, look(cx).text_secondary);
                    let of = key.clone();
                    let toggle = cx.listener(move |diff, _: &ClickEvent, _, cx| {
                        if !diff.closed.remove(&of) {
                            diff.closed.insert(of.clone());
                        }
                        cx.notify();
                    });
                    let (summary, _) = pressable(SharedString::from(format!("folder-{key}")), name.clone(), (px(0.), 0.), false, toggle, window, cx);
                    let mark = icon(if open { "chevron-down" } else { "chevron-right" }, 12.);
                    let summary = summary
                        .data("tag", "summary")
                        .aria_expanded(open)
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(4.))
                        .px(px(4.))
                        .py(px(4.))
                        .text_color(secondary)
                        .child(mark)
                        .child(div().min_w_0().truncate().child(name.clone()));
                    let inside = if open { self.nodes(children, files, staged, window, cx) } else { Vec::new() };
                    rows.push(
                        div()
                            .child(tip(summary, name.clone().into()))
                            .when(open, |folder| folder.child(div().ml(px(8.)).border_l_1().border_color(border).pl(px(4.)).children(inside)))
                            .into_any_element(),
                    );
                }
            }
        }
        rows
    }

    fn file_row(&mut self, file: &FileStatusEntry, staged: bool, window: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let busy = self.busy.is_some();
        let id = |part: &str| SharedString::from(format!("{part}-{}-{}", if staged { "staged" } else { "unstaged" }, file.path));
        let letter = |status: &str| if status.trim().is_empty() { "M".to_string() } else { status.trim().to_string() };
        let (mark, color) = match (file.conflicted, file.untracked, staged) {
            (true, ..) => ("U".to_string(), look.danger),
            (_, true, _) => ("?".into(), look.text_secondary),
            (.., true) => (letter(&file.index_status), look.success),
            (.., false) => (letter(&file.worktree_status), look.warning),
        };
        let (path, page) = (file.path.clone(), cx.weak_entity());
        let stage = move |_: bool, _: &mut Window, cx: &mut gpui_kit::App| {
            let _ = page.update(cx, |diff, cx| diff.stage(path.clone(), !staged, cx));
        };
        let word = if staged { "Unstage" } else { "Stage" };
        let locked = busy || file.conflicted;
        let mut select = check(id("stage"), format!("{word} {}", file.path), staged, locked, stage, window, cx).size(px(14.));
        if staged {
            // Its fill is the text's color.
            select = select.bg(fade(look.foreground, if locked { 0.3 } else { 1. })).border_color(fade(look.foreground, if locked { 0.3 } else { 1. }));
        }
        let of = file.path.clone();
        let show = cx.listener(move |diff, _: &ClickEvent, _, cx| diff.show_file(&of, cx));
        let name = file.path.rsplit('/').next().unwrap_or_default().to_string();
        let (open, _) = pressable(id("open"), file.path.clone(), (px(0.), 0.), false, show, window, cx);
        let open = tip(open.min_w_0().flex_1().text_color(look.foreground).child(div().truncate().child(name)), file.path.clone().into());
        let (added, removed) = if staged { (file.staged_additions, file.staged_deletions) } else { (file.unstaged_additions, file.unstaged_deletions) };
        let sums = [(added, '+'), (removed, '-')].into_iter().filter(|(count, _)| *count > 0).map(|(count, sign)| format!("{sign}{count}")).collect::<Vec<_>>().join(" ");
        let asking = !staged && self.doubt == Some(Doubt::File(file.path.clone()));
        let group = id("row");
        let discard = (!staged && !file.conflicted && !asking).then(|| {
            let of = file.path.clone();
            let ask = cx.listener(move |diff, _: &ClickEvent, _, cx| {
                diff.doubt = Some(Doubt::File(of.clone()));
                cx.notify();
            });
            let (button, _) = pressable(id("discard"), format!("Discard {}", file.path), (px(0.), 0.), busy, ask, window, cx);
            let danger = look.danger;
            let button = button
                .flex_none()
                .p(px(2.))
                .text_color(look.text_muted)
                .opacity(0.)
                .group_hover(group.clone(), |button| button.opacity(1.))
                .focus(|button| button.opacity(1.))
                .hover(move |button| button.text_color(danger));
            tip(button.child(icon("undo-2", 12.)), if file.untracked { "Delete untracked file" } else { "Discard unstaged changes" }.into())
        });
        let line = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(select)
            .child(tiny(div()).w(px(12.)).flex_none().flex().justify_center().font_family(mono_family(cx)).text_color(color).child(mark))
            .child(open)
            .when(!sums.is_empty(), |line| line.child(text(div(), 400, 10., 15.).flex_none().font_family(mono_family(cx)).text_color(look.text_secondary).child(sums)))
            .children(discard);
        let question = asking.then(|| {
            let (of, untracked) = (file.path.clone(), file.untracked);
            let cancel = Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label("Cancel").on_click(cx.listener(|diff, _: &ClickEvent, _, cx| {
                diff.doubt = None;
                cx.notify();
            }));
            let confirm = Button::new("confirm")
                .variant(Variant::Danger)
                .size_of(Size::Sm)
                .label("Confirm")
                .disabled(busy)
                .on_click(cx.listener(move |diff, _: &ClickEvent, _, cx| diff.discard(of.clone(), untracked, cx)));
            let words = tiny(div()).mr_auto().text_color(look.danger).child(if untracked { "Delete file?" } else { "Discard changes?" });
            div().mt(px(4.)).flex().items_center().justify_end().gap(px(4.)).pl(px(20.)).child(words).child(cancel).child(confirm)
        });
        let over = look.surface_muted;
        div().id(group.clone()).group(group).flex().flex_col().px(px(4.)).py(px(4.)).hover(move |row| row.bg(over)).child(line).children(question).into_any_element()
    }

    /// The strip over a file, or over one of its changes: its name, what it is, and staging.
    pub(super) fn strip(&mut self, file: &Rc<File>, change: Option<usize>, open: bool, window: &mut Window, cx: &mut Context<Diff>) -> AnyElement {
        let Some(snapshot) = self.shown(cx) else { return Empty.into_any_element() };
        let long = self.long;
        let (path, first) = (file.path.to_string(), change.is_none_or(|change| change == 0));
        let status = snapshot.files.iter().find(|entry| entry.path == path).cloned();
        let parsed = self.changes.get(&path).cloned().unwrap_or_default();
        let (conflicted, untracked) = (status.as_ref().is_some_and(|file| file.conflicted), status.as_ref().is_some_and(|file| file.untracked));
        let stages = self.scope == DiffScope::Unstaged && !untracked && !parsed.binary;
        let unstages = self.scope == DiffScope::Staged && !parsed.binary;
        // In the long list each change has its own strip, and a closed file none.
        let range = match (long, change) {
            (false, _) => 0..parsed.changes.len(),
            (true, Some(change)) => change..(change + 1).min(parsed.changes.len()),
            (true, None) => 0..0,
        };
        let acts = (stages || unstages) && !range.is_empty();
        if !first && !acts {
            return Empty.into_any_element();
        }
        let look = look(cx).tokens.clone();
        let slot = if long && change.is_none() { "diff-review-file-header" } else { "review-strip" };
        let mut strip = xs(div())
            .id("strip")
            .data("slot", slot)
            .when(first, |strip| strip.data("testid", format!("review-file-actions-{path}")))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .border_t_1()
            .border_color(look.border)
            .bg(fade(look.surface, 0.6))
            .px(px(12.))
            .py(px(6.));
        if first {
            strip = strip.children(self.names(file, open, long, &snapshot, window, cx)).child(div().flex_1());
            if let Some(status) = status.filter(|_| !conflicted) {
                let whole = |id: &'static str, label: &'static str, staged: bool| {
                    let of = path.clone();
                    Button::new(id)
                        .variant(Variant::Ghost)
                        .size_of(Size::Sm)
                        .label(label)
                        .disabled(self.busy.is_some())
                        .on_click(cx.listener(move |diff, _: &ClickEvent, _, cx| diff.stage(of.clone(), staged, cx)))
                };
                let can_stage = matches!(self.scope, DiffScope::Unstaged | DiffScope::Uncommitted | DiffScope::Branch { .. }) && (status.unstaged || status.untracked);
                let can_unstage = matches!(self.scope, DiffScope::Staged | DiffScope::Uncommitted) && status.staged;
                strip = strip.children(can_stage.then(|| whole("stage", "Stage file", true))).children(can_unstage.then(|| whole("unstage", "Unstage file", false)));
            }
        }
        if acts {
            let mut row = div().id("changes").role(Role::Group).aria_label(format!("Hunk actions for {path}")).flex().flex_wrap().items_center().gap(px(4.));
            for at in range {
                let new_start = parsed.changes[at].new_start;
                row = row.child(self.change_actions(&path, at, new_start, stages, window, cx));
            }
            strip = strip.child(row);
        }
        strip.into_any_element()
    }

    /// The file's name, which opens and closes it in the long list, and what is said of it.
    fn names(&mut self, file: &Rc<File>, open: bool, long: bool, snapshot: &ReviewSnapshot, window: &mut Window, cx: &mut Context<Diff>) -> Vec<AnyElement> {
        let look = look(cx).tokens.clone();
        let path = file.path.to_string();
        let status = snapshot.files.iter().find(|entry| entry.path == path);
        // Half a pixel up, where the page's line stands.
        let mono = |words: String| tiny(div()).relative().top(px(-0.5)).min_w_0().truncate().font_family(mono_family(cx)).font_weight(FontWeight::MEDIUM).text_color(look.foreground).child(words);
        let mut shown = Vec::new();
        if long {
            let name = mono(file.old_path.as_ref().map(|old| format!("{old} → {path}")).unwrap_or_else(|| path.clone()));
            let id = file.id.clone();
            let toggle = cx.listener(move |diff, _: &ClickEvent, _, cx| diff.review.clone().update(cx, |review, cx| review.set_open(&id, !open, cx)));
            let word = if open { "Collapse" } else { "Expand" };
            let (button, _) = pressable("toggle", format!("{word} {path}"), (px(0.), 0.), false, toggle, window, cx);
            let over = look.surface_muted;
            let button = button
                .aria_expanded(open)
                .data("aria-controls", &file.id)
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(4.))
                .px(px(4.))
                .py(px(2.))
                .hover(move |button| button.bg(over))
                .child(icon(if open { "chevron-down" } else { "chevron-right" }, 14.))
                .child(name)
                .when(file.status == Status::Deleted, |button| button.child("Deleted"))
                .when(!file.binary, |button| button.child(div().text_color(look.success).child(format!("+{}", file.added))).child(div().text_color(look.danger).child(format!("−{}", file.removed))));
            shown.push(button.into_any_element());
        } else {
            shown.push(mono(path.clone()).into_any_element());
        }
        let copied = self.copied.as_ref().is_some_and(|(of, _)| *of == path);
        let of = path.clone();
        let copy = cx.listener(move |diff, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(of.clone()));
            let forgets = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                let _ = this.update(cx, |diff: &mut Diff, cx| {
                    diff.copied = None;
                    cx.notify();
                });
            });
            diff.copied = Some((of.clone(), forgets));
            cx.notify();
        });
        let (button, _) = pressable("copy", format!("Copy path {path}"), (px(0.), 0.), false, copy, window, cx);
        let (over, strong) = (look.surface_muted, look.foreground);
        let button = tiny(button).flex().flex_none().items_center().gap(px(4.)).px(px(6.)).py(px(2.)).text_color(look.text_secondary).hover(move |button| button.bg(over).text_color(strong));
        shown.push(button.child(icon("copy", 12.)).child(div().relative().top(px(-0.5)).child(if copied { "Copied" } else { "Copy" })).into_any_element());
        let badge = |ground: Hsla, color: Hsla| tiny(div()).flex_none().px(px(6.)).py(px(2.)).bg(ground).text_color(color);
        if status.is_some_and(|file| file.conflicted) {
            shown.push(badge(fade(look.danger, 0.15), look.danger).font_weight(FontWeight::MEDIUM).child("Conflicted").into_any_element());
        }
        if status.is_some_and(|file| file.staged && file.unstaged) {
            shown.push(badge(look.surface_muted, look.text_secondary).child("Partially staged").into_any_element());
        }
        if let Some(lines) = snapshot.agent_lines.get(&path).filter(|lines| !lines.is_empty()) {
            let count = if lines.len() == 1 { "Agent: 1 line".to_string() } else { format!("Agent: {} lines", lines.len()) };
            let all = lines.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
            shown.push(
                tip(
                    badge(look.surface_muted, look.text_secondary).id("agent").data("testid", format!("agent-attribution-{path}")).data("title", format!("Agent-authored lines: {all}")).child(count),
                    format!("Agent-authored lines: {all}").into(),
                )
                .into_any_element(),
            );
        }
        shown
    }

    fn change_actions(&mut self, path: &str, at: usize, new_start: usize, unstaged: bool, window: &mut Window, cx: &mut Context<Diff>) -> Div {
        let look = look(cx).tokens.clone();
        let busy = self.busy.is_some();
        let number = at + 1;
        let doubt = Doubt::Change(path.to_string(), at);
        let act = |action: HunkAction| {
            let of = path.to_string();
            cx.listener(move |diff: &mut Diff, _: &ClickEvent, _: &mut Window, cx: &mut Context<Diff>| diff.apply(&of, at, action, cx))
        };
        let (stage, discard) = (act(if unstaged { HunkAction::Stage } else { HunkAction::Unstage }), act(HunkAction::Discard));
        let asks = {
            let doubt = doubt.clone();
            cx.listener(move |diff, _: &ClickEvent, _, cx| {
                diff.doubt = Some(doubt.clone());
                cx.notify();
            })
        };
        let cancel = cx.listener(|diff, _: &ClickEvent, _, cx| {
            diff.doubt = None;
            cx.notify();
        });
        let look_of = |(button, _): (Stateful<Div>, gpui_kit::FocusHandle), color: Hsla, over: Hsla, disabled: bool| {
            tiny(button).px(px(6.)).py(px(2.)).text_color(color).when(disabled, |button| button.opacity(0.5)).when(!disabled, |button| button.hover(move |button| button.bg(over)))
        };
        let word = if unstaged { "Stage" } else { "Unstage" };
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .border_1()
            .border_color(look.border)
            .bg(look.background)
            .px(px(4.))
            .py(px(2.))
            .child(text(div(), 400, 10., 15.).px(px(4.)).font_family(mono_family(cx)).text_color(look.text_secondary).child(format!("H{number} (L{new_start})")))
            .child(look_of(pressable(("stage", at), format!("{word} hunk {number} in {path}"), (px(0.), 0.), busy, stage, window, cx), look.foreground, look.surface_muted, busy).child(word));
        if unstaged && self.doubt == Some(doubt) {
            let confirm = pressable(("confirm", at), format!("Confirm discard hunk {number} in {path}"), (px(0.), 0.), busy, discard, window, cx);
            let cancel = pressable(("cancel", at), "Cancel", (px(0.), 0.), false, cancel, window, cx);
            row = row
                .child(look_of(confirm, white(), look.danger, busy).bg(look.danger).child("Confirm"))
                .child(look_of(cancel, look.text_secondary, look.surface_muted, false).px(px(4.)).child("Cancel"));
        } else if unstaged {
            let ask = pressable(("discard", at), format!("Discard hunk {number} in {path}"), (px(0.), 0.), busy, asks, window, cx);
            row = row.child(look_of(ask, look.danger, fade(look.danger, 0.1), busy).child("Discard"));
        }
        row
    }
}
