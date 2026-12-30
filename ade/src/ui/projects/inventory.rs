//! The worktrees of a project: those left behind, removing and taking them over, the rules of their cleanup, and the
//! scripts the user approved (`WorktreeInventory` and its parts in `worktrees.tsx`).

use std::collections::BTreeMap;
use std::future::Future;

use ade_core::workspace::job::ScriptStatus;
use ade_core::workspace::plan::Options;
use ade_core::workspace::recover::{Entry, Keep, Rules, Verdict};
use ade_host::shell::AppHandle;
use ade_host::worktrees as api;
use ade_host::worktrees::SweepEntry;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, SharedString, Subscription, Window, div, px};

use super::cleanup::CleanupRules;
use super::picker;
use super::raw::{Details, alert, footer, list, mono, note, pre, small, small_button, status};
use super::script_form::visible_script;
use super::worktrees::{EntryAction, actions_for, kind_label, pruned_message, relative_time, removal_message, short_hash, sort_entries, tail};
use crate::host;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::button::Variant;
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tooltip::tip;

pub struct Inventory {
    project: String,
    options: Held<Options>,
    /// Asked for once the folder is known to be a repository.
    entries: Option<Held<Vec<Entry>>>,
    approvals: Held<Vec<ScriptStatus>>,
    rules: Entity<CleanupRules>,
    /// The repositories of a folder that holds several, once each was opened.
    nested: BTreeMap<String, Entity<Inventory>>,
    message: Option<SharedString>,
    busy: bool,
    _watching: Vec<Subscription>,
}

pub fn approvals(project: &str, cx: &mut App) -> Held<Vec<ScriptStatus>> {
    let of = project.to_string();
    query::query(format!("worktree-approvals/{project}"), move |app| api::worktree_approvals(app, of.clone()), cx)
}

impl Inventory {
    pub fn new(project: String, cx: &mut Context<Inventory>) -> Inventory {
        for key in ["worktree-options", "worktree-inventory", "worktree-approvals"] {
            query::invalidate(&format!("{key}/{project}"), cx);
        }
        let (options, approvals) = (picker::options(&project, cx), approvals(&project, cx));
        let watching = vec![
            cx.observe(&*options, |inventory, _, cx| {
                inventory.list(cx);
                cx.notify();
            }),
            query::watch(&approvals, cx),
        ];
        let rules = cx.new(|cx| CleanupRules::new(project.clone(), cx));
        let mut inventory = Inventory { project, options, entries: None, approvals, rules, nested: BTreeMap::new(), message: None, busy: false, _watching: watching };
        inventory.list(cx);
        inventory
    }

    fn list(&mut self, cx: &mut Context<Inventory>) {
        if self.entries.is_some() || self.options.data(cx).is_none_or(|options| options.repo.is_empty()) {
            return;
        }
        let of = self.project.clone();
        let entries = query::query(format!("worktree-inventory/{}", self.project), move |app| api::worktree_inventory(app, of.clone()), cx);
        self._watching.push(query::watch(&entries, cx));
        self.entries = Some(entries);
    }

    fn refresh(&self, cx: &mut Context<Inventory>) {
        query::invalidate(&format!("worktree-inventory/{}", self.project), cx);
        query::invalidate(&format!("worktree-options/{}", self.project), cx);
    }

    /// Does one change at a time, shows how it went and reads the list again.
    fn run<T, F>(
        &mut self,
        work: impl FnOnce(AppHandle) -> F + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Inventory>,
        done: impl FnOnce(&mut Inventory, T, &mut Window, &mut Context<Inventory>) + 'static,
    ) where
        T: Send + 'static,
        F: Future<Output = Result<T, String>> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let work = host::call(work, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |inventory, window, cx| {
                inventory.busy = false;
                match result {
                    Ok(result) => done(inventory, result, window, cx),
                    Err(error) => inventory.message = Some(error.into()),
                }
                inventory.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The first call asks what would be lost, the second carries the user's yes. A script that has to be approved is
    /// never run from here: it is skipped, and the message says so.
    fn remove(&mut self, entry: Entry, confirmed: Vec<String>, window: &mut Window, cx: &mut Context<Inventory>) {
        let (project, path) = (self.project.clone(), entry.path.clone());
        self.run(
            move |app| api::worktree_remove(app, project, path, confirmed, None),
            window,
            cx,
            move |inventory, removal, window, cx| {
                if removal.removed || removal.confirm.is_empty() {
                    inventory.message = Some(removal_message(&removal).into());
                    return;
                }
                let (this, of, risk) = (cx.weak_entity(), entry.clone(), removal.confirm.clone());
                confirm_removal(&entry, removal.confirm, window, cx, move |window, cx| {
                    let _ = this.update(cx, |inventory, cx| inventory.remove(of.clone(), risk.clone(), window, cx));
                });
            },
        );
    }

    fn adopt(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Inventory>) {
        // The branch it was started from is not recorded: the project's default base stands in for it.
        let base = self.options.data(cx).map(|options| options.start_from.clone()).unwrap_or_default();
        let project = self.project.clone();
        self.run(move |app| api::worktree_adopt(app, project, entry.path, base), window, cx, |inventory, _, _, _| inventory.message = Some("Took over the worktree.".into()));
    }

    fn prune(&mut self, window: &mut Window, cx: &mut Context<Inventory>) {
        let project = self.project.clone();
        self.run(move |_| api::worktree_prune(project), window, cx, |inventory, pruned, _, _| inventory.message = Some(pruned_message(&pruned).into()));
    }

    /// One row for each worktree, with the actions its kind allows.
    fn entries(&self, entries: &[Entry], cx: &mut Context<Inventory>) -> AnyElement {
        if entries.is_empty() {
            return small(div()).p(px(8.)).text_color(look(cx).text_secondary).child("No worktrees besides the main checkout.").into_any_element();
        }
        let (now, border, busy) = (ade_core::store::now_ms(), look(cx).border, self.busy);
        let prunable = entries.iter().any(|entry| actions_for(entry).contains(&EntryAction::Prune));
        let rows: Vec<_> = sort_entries(entries)
            .into_iter()
            .enumerate()
            .map(|(at, entry)| {
                let mut about = kind_label(entry.kind).to_string();
                if entry.modified > 0 {
                    about += &format!(" · {}", relative_time(entry.modified, now));
                }
                if !entry.risk.is_empty() {
                    about += &format!(" · {} thing{} would be lost", entry.risk.len(), if entry.risk.len() == 1 { "" } else { "s" });
                }
                let title = if entry.branch.is_empty() { tail(&entry.path).to_string() } else { entry.branch.clone() };
                let title = tip(mono(div().id(("entry-title", at)).truncate(), cx).child(title), entry.path.clone().into());
                let actions = actions_for(&entry);
                let adopt = actions.contains(&EntryAction::Adopt).then(|| {
                    let entry = entry.clone();
                    small_button(("adopt", at), "Take over", Variant::Secondary).disabled(busy).on_click(cx.listener(move |inventory, _, window, cx| inventory.adopt(entry.clone(), window, cx)))
                });
                let remove = actions.contains(&EntryAction::Remove).then(|| {
                    let entry = entry.clone();
                    small_button(("remove", at), "Remove", Variant::Ghost).disabled(busy).on_click(cx.listener(move |inventory, _, window, cx| inventory.remove(entry.clone(), Vec::new(), window, cx)))
                });
                small(div())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .rounded(radius::MD)
                    .border_1()
                    .border_color(border)
                    .p(px(8.))
                    .child(div().min_w_0().child(title).child(note(about, cx)))
                    .child(div().flex().flex_none().gap(px(4.)).children(adopt).children(remove))
            })
            .collect();
        let forget = prunable.then(|| {
            let forget = small_button("prune", "Forget missing worktrees", Variant::Secondary).disabled(busy).on_click(cx.listener(|inventory, _, window, cx| inventory.prune(window, cx)));
            div().flex().child(forget)
        });
        div().flex().flex_col().gap(px(8.)).child(list("Worktrees", div().flex().flex_col().gap(px(4.)), rows)).children(forget).into_any_element()
    }
}

impl Render for Inventory {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Inventory>) -> impl IntoElement {
        let secondary = look(cx).text_secondary;
        let options = self.options.data(cx).cloned();
        let entries = self.entries.clone();
        let reading = options.is_none() && self.options.error(cx).is_none() || entries.as_ref().is_some_and(|held| held.data(cx).is_none() && held.read(cx).loading);
        let mut page = div().flex().flex_col().gap(px(12.)).children(self.message.clone().map(|message| status("message", message)));
        if reading {
            page = page.child(small(div()).text_color(secondary).child("Reading worktrees…"));
        }
        page = page.children(self.options.error(cx).cloned().map(|error| alert("options-failed", error, cx)));
        if let Some(options) = &options {
            page = page.children(options.blocked.clone().map(|blocked| small(div()).text_color(secondary).child(blocked)));
            for (at, repository) in options.repositories.iter().enumerate() {
                let (this, path) = (cx.entity(), repository.path.clone());
                page = page.child(Details::new(("repository", at), repository.name.clone(), move |_, cx| {
                    this.update(cx, |inventory, cx| inventory.nested.entry(path.clone()).or_insert_with(|| cx.new(|cx| Inventory::new(path.clone(), cx))).clone())
                }));
            }
        }
        if let Some(entries) = entries {
            page = page.children(entries.error(cx).cloned().map(|error| alert("entries-failed", error, cx)));
            let list = entries.data(cx).cloned();
            page = page.children(list.as_ref().map(|list| self.entries(list, cx))).child(self.rules.clone());
            if list.is_some_and(|list| !list.is_empty()) && self.rules.read(cx).allows_review(cx) {
                let project = self.project.clone();
                let this = cx.weak_entity();
                page = page.child(div().flex().child(small_button("sweep", "Delete now…", Variant::Secondary).disabled(self.busy).on_click(move |_, window, cx| {
                    let this = this.clone();
                    review(project.clone(), window, cx, move |cx| {
                        let _ = this.update(cx, |inventory, cx| inventory.refresh(cx));
                    });
                })));
            }
        } else {
            page = page.child(self.rules.clone());
        }
        let scripts = self.approvals.data(cx).cloned().filter(|scripts| !scripts.is_empty());
        page.children(scripts.map(|scripts| {
            let project = self.project.clone();
            Details::new("scripts", "Repository scripts", move |_, cx| approvals_view(&project, &scripts, cx))
        }))
    }
}

/// The scripts of a project with their approvals; revoking asks again at the next run.
pub fn approvals_view(project: &str, scripts: &[ScriptStatus], cx: &App) -> AnyElement {
    if scripts.is_empty() {
        return small(div()).p(px(8.)).text_color(look(cx).text_secondary).child("This project has no scripts.").into_any_element();
    }
    let rows = scripts.iter().enumerate().map(|(at, script)| {
        let (project, of) = (project.to_string(), script.clone());
        let change = move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            let (asked, of) = (project.clone(), of.clone());
            let key = format!("worktree-approvals/{project}");
            let work = host::call(
                move |app| async move {
                    if of.approved { api::worktree_revoke(app, asked, of.script, Some(of.kind)).await.map(drop) } else { api::worktree_approve(app, asked, of.script, Some(of.kind)).await }
                },
                cx,
            );
            cx.spawn(async move |cx| {
                let _ = work.await;
                cx.update(|cx| query::invalidate(&key, cx));
            })
            .detach();
        };
        let button = if script.approved { small_button(("revoke", at), "Revoke approval", Variant::Ghost) } else { small_button(("approve", at), "Approve", Variant::Secondary) };
        let heading = div().flex().items_center().gap(px(4.)).child(script.name.clone()).child(note(format!("({})", script.kind), cx));
        small(div())
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(radius::MD)
            .border_1()
            .border_color(look(cx).border)
            .p(px(8.))
            .child(div().flex().items_center().justify_between().gap(px(8.)).child(heading).child(button.on_click(change)))
            .child(pre(("approval", at), script.name.clone(), visible_script(&script.script), 128., cx))
            .child(note(format!("{} · {} · {}", script.file, short_hash(&script.hash), if script.approved { "approved" } else { "not approved" }), cx))
    });
    list("Repository scripts", div().flex().flex_col().gap(px(8.)), rows).into_any_element()
}

/// Asks before anything with unsaved work goes: it lists what would be lost, and keeping it is the default.
fn confirm_removal(entry: &Entry, risk: Vec<String>, window: &mut Window, cx: &mut App, remove: impl Fn(&mut Window, &mut App) + 'static) {
    let of = SharedString::from(if entry.branch.is_empty() { tail(&entry.path).to_string() } else { entry.branch.clone() });
    let remove = std::rc::Rc::new(remove);
    Dialog::new(move |handle, _, cx| {
        // The page forgets the worktree as the dialog closes.
        let open = handle.is_open(cx);
        let lost = risk.iter().filter(|_| open).map(|item| div().flex().gap(px(8.)).child("•").child(div().min_w_0().child(item.clone())));
        let list =
            ScrollArea::plain("lost", ScrollbarAxis::Vertical).name("What would be lost").max_h(px(240.)).child(mono(text(div(), 400, 12., 16.), cx).flex().flex_col().pl(px(8.)).children(lost));
        let (stay, go, remove) = (handle.clone(), handle.clone(), remove.clone());
        let buttons = footer().child(small_button("keep", "Keep it", Variant::Primary).on_click(move |_, window, cx| stay.close(window, cx))).child(
            small_button("lose", "Remove and lose these", Variant::Ghost).on_click(move |_, window, cx| {
                go.close(window, cx);
                remove(window, cx);
            }),
        );
        let content = div().flex().flex_col().gap(px(12.)).child(small(div()).child("Removing it also deletes the following. This cannot be undone.")).child(list).child(buttons);
        div().child(Header::new(handle).title("Remove this worktree?").description(if open { of.clone() } else { "".into() })).child(body().child(content))
    })
    .name("Remove this worktree?")
    .fades()
    .w(px(512.))
    .open(window, cx);
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Review,
    Confirm,
    Done,
}

/// Which worktrees the rules would remove: the user ticks some, confirms them, and sees what became of each.
struct Review {
    project: String,
    stage: Stage,
    rows: Vec<SweepEntry>,
    selected: Vec<String>,
    pending: bool,
    error: Option<SharedString>,
    handle: Option<Handle>,
    swept: Box<dyn Fn(&mut App)>,
}

fn review(project: String, window: &mut Window, cx: &mut App, swept: impl Fn(&mut App) + 'static) {
    let review = cx.new(|cx| {
        let mut review = Review { project, stage: Stage::Review, rows: Vec::new(), selected: Vec::new(), pending: false, error: None, handle: None, swept: Box::new(swept) };
        review.sweep(Vec::new(), cx);
        review
    });
    let (view, asked) = (review.clone(), review.clone());
    let handle = Dialog::new(move |handle, _, cx| {
        let stage = view.read(cx).stage;
        let title = stage.title();
        let about = match stage {
            Stage::Done | Stage::Review => REVIEW,
            Stage::Confirm => "The selected checkouts and branches will be deleted after a final check. Approved cleanup scripts may run.",
        };
        div().child(Header::new(handle).title(title).description(about)).child(body().child(view.clone()))
    })
    .name(Stage::Review.title())
    .fades()
    .on_ask(move |_, _, cx| !asked.read(cx).pending)
    .open(window, cx);
    review.update(cx, |review, _| review.handle = Some(handle));
}

const REVIEW: &str = "Only clean, settled or merged checkouts with one inactive session can be deleted. Orphans are listed for separate review.";

impl Stage {
    fn title(self) -> &'static str {
        match self {
            Stage::Review => "Review worktrees",
            Stage::Confirm => "Delete selected worktrees?",
            Stage::Done => "Cleanup report",
        }
    }
}

impl Review {
    fn enter(&mut self, stage: Stage, cx: &mut Context<Review>) {
        self.stage = stage;
        if let Some(handle) = &self.handle {
            handle.rename(stage.title(), cx);
        }
        cx.notify();
    }

    fn sweep(&mut self, tokens: Vec<String>, cx: &mut Context<Review>) {
        (self.pending, self.error) = (true, None);
        cx.notify();
        let (project, apply) = (self.project.clone(), !tokens.is_empty());
        let rules = Rules { settled_days: Some(0), inactive_days: None, merged: true, keep: Keep::AnyLocal };
        let work = host::call(move |app| api::worktree_sweep(app, project, rules, apply, Some(tokens)), cx);
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |review, cx| {
                review.pending = false;
                match result {
                    Ok(rows) => {
                        review.rows = rows;
                        if apply {
                            review.enter(Stage::Done, cx);
                            (review.swept)(cx);
                        }
                    }
                    Err(error) => (review.rows, review.error) = (Vec::new(), Some(error.into())),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Review>) -> impl IntoElement {
        let count = |status: &str| self.rows.iter().filter(|row| row.status == status).count();
        let waiting = self.pending.then(|| status("sweeping", if self.stage == Stage::Review { "Checking worktrees…" } else { "Rechecking selected worktrees…" }));
        let report =
            (self.stage == Stage::Done).then(|| status("report", format!("Removed {} · Kept {} · Failed {} · Orphaned {}", count("removed"), count("kept"), count("failed"), count("orphan"))));
        let shown = self.rows.iter().filter(|row| self.stage != Stage::Confirm || row.confirmation.as_ref().is_some_and(|token| self.selected.contains(token)));
        let rows: Vec<_> = shown
            .enumerate()
            .filter(|_| !self.pending || self.stage == Stage::Confirm)
            .map(|(at, row)| {
                let path = div().min_w_0().child(row.path.clone());
                let first = match &row.confirmation {
                    Some(token) if self.stage == Stage::Review => {
                        let of = token.clone();
                        let change = cx.processor(move |review: &mut Review, on: bool, _, cx| {
                            review.selected.retain(|token| *token != of);
                            if on {
                                review.selected.push(of.clone());
                            }
                            cx.notify();
                        });
                        NativeCheck::new(("sweep", at), row.path.clone(), self.selected.contains(token), change).inline().label(path).into_any_element()
                    }
                    _ => path.into_any_element(),
                };
                let (Verdict::Remove { reason } | Verdict::Keep { reason }) = &row.verdict;
                div().child(first).child(note(format!("{} · {reason}", row.status), cx))
            })
            .collect();
        let close = small_button("close", if self.stage == Stage::Done || self.error.is_some() { "Close" } else { "Cancel" }, Variant::Secondary).disabled(self.pending).on_click(cx.listener(
            |review, _, window, cx| {
                if let Some(handle) = review.handle.clone() {
                    handle.close(window, cx);
                }
            },
        ));
        let next = match self.stage {
            Stage::Review => Some(small_button("next", format!("Review selected ({})", self.selected.len()), Variant::Primary).disabled(self.selected.is_empty() || self.pending).on_click(
                cx.listener(|review, _, _, cx| {
                    review.enter(Stage::Confirm, cx);
                }),
            )),
            Stage::Confirm if self.error.is_none() => {
                Some(small_button("delete", "Delete selected", Variant::Primary).disabled(self.pending).on_click(cx.listener(|review, _, _, cx| review.sweep(review.selected.clone(), cx))))
            }
            _ => None,
        };
        small(div())
            .children(waiting)
            .children(self.error.clone().map(|error| div().id("sweep-failed").role(gpui_kit::Role::Alert).child(error)))
            .children(report)
            .child(div().flex().flex_col().gap(px(12.)).children(rows))
            .child(footer().child(close).children(next))
    }
}
