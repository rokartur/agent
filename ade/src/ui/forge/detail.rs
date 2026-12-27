//! One pull request or issue: Summary, Timeline, Code, Artifacts and Guide, the checks with their logs, the stack, line
//! comments drafted on the diff until the review is sent, and the actions menu. The host asks before every action that
//! merges, closes, deletes or reverts; the bar under the header shows the question (`forge-detail.tsx`).

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use ade_core::forge::Stop;
use ade_host::forge::{self, ForgeAction, ForgeItem, ForgeOutcome, ForgeRow, ForgeSettings, ForgeStackOutcome};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Task, WeakEntity, Window, div, px};
use serde_json::Value;

use super::artifacts::Artifact;
use super::data::{self, Watching, text};
use super::drafts::{Place, drafts};
use super::model::is_web;
use super::page::Items;
use super::parts::{self, Confirmed, alert, boxed, confirm_bar, kind_tab, pick, sm, xs};
use super::tracker::heading;
use crate::host;
use crate::i18n::tr;
use crate::look::look;
use crate::query::{self, Held};
use crate::ui::data as shared;
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::diff_review::DiffReview;
use crate::ui::kit::dropdown_menu::{self, dropdown_menu};
use crate::ui::kit::menu::Item;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::textarea::Textarea;
use crate::ui::nav::Forge;
use crate::ui::repeat::{self, Repeat};

/// What another session needs to work on a pull request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PullRequestRef {
    pub revision: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head: String,
    pub base: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Summary,
    Timeline,
    Code,
    Artifacts,
    Guide,
}

/// A text being edited in place of what the host has.
pub type Edit = (Entity<TextareaState>, Subscription);

/// Runs once the host took an action, in whole or in part.
pub type Then = Box<dyn Fn(&ForgeOutcome, &mut Window, &mut App)>;

pub struct Detail {
    pub session: String,
    pub kind: Forge,
    pub number: u64,
    page: WeakEntity<Items>,
    /// The list beside it, for the pull request's stack.
    pub rows: Option<Rc<Vec<ForgeRow>>>,
    read: Held<ForgeItem>,
    /// What shows stays on the commit it was loaded at: a newer head waits behind "Load new commits".
    pub shown: Option<Rc<ForgeItem>>,
    settings: Held<ForgeSettings>,
    pub view: View,
    pub state: Entity<Confirmed>,
    pub stack: Entity<Confirmed>,
    pub stack_outcome: Option<ForgeStackOutcome>,
    /// The guide and the commit it was written for.
    pub tour: Option<(String, Vec<Stop>)>,
    pub stop: usize,
    pub writing: Option<Task<()>>,
    pub guide_error: SharedString,
    /// The log of a check, by its name.
    pub log: Option<(String, String)>,
    pub reading_log: Option<Task<()>>,
    /// The review's text; its draft outlives the page.
    pub review: Entity<TextareaState>,
    pub description: Option<Edit>,
    /// The comments being edited, by id.
    pub comments: BTreeMap<String, Edit>,
    pub artifacts: BTreeMap<String, Entity<Artifact>>,
    pub viewed_open: bool,
    pub diff: Option<(Entity<DiffReview>, Subscription)>,
    /// The item whose patch the diff shows, and the stop it stands at.
    pub patch: Option<Rc<ForgeItem>>,
    pub at_stop: Option<String>,
    watching: Entity<Watching>,
    _repeat: Repeat,
    _seen: Vec<Subscription>,
}

pub fn is_closed(shown: &ForgeItem) -> bool {
    shown.state == "MERGED" || shown.state == "CLOSED"
}

pub fn can(shown: &ForgeItem, what: &str) -> bool {
    shown.can.iter().any(|can| can == what)
}

/// The logins or names of a list of the host's JSON.
fn names(item: &Value, list: &str, field: &str) -> Vec<String> {
    data::list(item, list).iter().map(|each| text(each, field).to_string()).filter(|name| !name.is_empty()).collect()
}

impl Detail {
    pub fn new(session: String, kind: Forge, number: u64, page: WeakEntity<Items>, window: &mut Window, cx: &mut Context<Detail>) -> Detail {
        let (read, settings, watching) = (data::item(&session, kind, number, cx), data::settings(cx), data::watching(cx));
        let (state, stack) = (cx.new(|_| Confirmed::default()), cx.new(|_| Confirmed::default()));
        let review = cx.new(|cx| TextareaState::new(window, cx));
        let kept = drafts(cx);
        let seen = vec![
            cx.observe_in(&read, window, |detail, _, window, cx| detail.take(false, window, cx)),
            query::watch(&settings, cx),
            cx.observe(&watching, |_, _, cx| cx.notify()),
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.observe(&stack, |_, _, cx| cx.notify()),
            cx.observe_in(&kept, window, |detail, _, window, cx| detail.follow_draft(window, cx)),
            cx.subscribe(&review, |detail, review, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) && detail.shown.is_some() {
                    let typed = review.read(cx).value().to_string();
                    let place = detail.place(cx);
                    if place.draft(cx).text != typed {
                        place.change(cx, |draft| draft.text = typed);
                    }
                }
            }),
        ];
        // Read again every minute, so a push made while the review is open is noticed.
        let repeat = repeat::every(Duration::from_secs(60), cx, |detail: &mut Detail, cx| detail.read.update(cx, |read, cx| read.refetch(cx)));
        let mut detail = Detail {
            session,
            kind,
            number,
            page,
            rows: None,
            read,
            shown: None,
            settings,
            view: View::Summary,
            state,
            stack,
            stack_outcome: None,
            tour: None,
            stop: 0,
            writing: None,
            guide_error: SharedString::default(),
            log: None,
            reading_log: None,
            review,
            description: None,
            comments: BTreeMap::new(),
            artifacts: BTreeMap::new(),
            viewed_open: false,
            diff: None,
            patch: None,
            at_stop: None,
            watching,
            _repeat: repeat,
            _seen: seen,
        };
        detail.take(false, window, cx);
        detail
    }

    pub fn set_rows(&mut self, rows: Option<Rc<Vec<ForgeRow>>>, cx: &mut Context<Detail>) {
        self.rows = rows;
        cx.notify();
    }

    /// Shows what was read when it is of the same commit, or whatever it is when `newer` is wanted.
    fn take(&mut self, newer: bool, window: &mut Window, cx: &mut Context<Detail>) {
        if let Some(read) = self.read.data(cx).cloned()
            && (newer || self.shown.as_ref().is_none_or(|shown| shown.head == read.head))
        {
            self.shown = Some(read);
            self.follow_draft(window, cx);
        }
        cx.notify();
    }

    /// Whose draft the review is. A session the app does not know yet counts as private: the flag comes with the agent's
    /// start, the command before it.
    pub fn place(&self, cx: &mut App) -> Place {
        let url = self.shown.as_ref().map(|shown| text(&shown.item, "url").to_string()).filter(|url| !url.is_empty());
        let ordinary = shared::session(&self.session, cx).is_some_and(|session| !session.private.unwrap_or_default() && !session.command.iter().any(|arg| arg == "--no-session"));
        Place { page: url.unwrap_or_else(|| format!("{}#{}", self.session, self.number)), private_to: (!ordinary).then(|| self.session.clone()) }
    }

    fn follow_draft(&mut self, window: &mut Window, cx: &mut Context<Detail>) {
        if self.shown.is_none() {
            return;
        }
        let text = self.place(cx).draft(cx).text;
        if self.review.read(cx).value() != text {
            self.review.update(cx, |field, cx| field.set_value(text, window, cx));
        }
        self.follow_code(cx);
        cx.notify();
    }

    pub fn refresh(&self, cx: &mut App) {
        for key in [data::item_key(&self.session, self.kind, self.number), data::lists_key(&self.session), data::links_key(&self.session)] {
            query::invalidate(&key, cx);
        }
    }

    pub fn act(&mut self, action: ForgeAction, window: &mut Window, cx: &mut Context<Detail>) {
        self.act_then(action, Box::new(|_, _, _| {}), window, cx);
    }

    /// Does `action`; `then` runs once the host took it, never when it failed or was not confirmed.
    pub fn act_then(&mut self, action: ForgeAction, then: Then, window: &mut Window, cx: &mut Context<Detail>) {
        let (session, kind, number) = (self.session.clone(), data::host_kind(self.kind), self.number);
        let key = data::item_key(&self.session, self.kind, number);
        let call = move |token: Option<String>, cx: &mut App| {
            let (session, action, key) = (session.clone(), action.clone(), key.clone());
            let asked = host::call(move |app| async move { forge::forge_act(app.state(), session, kind, number, action, token).await }, cx);
            cx.spawn(async move |cx| {
                let answer = asked.await;
                if answer.is_err() {
                    // A refusal may be news, as a push that came in meanwhile: read it now, so "Load new commits" is there.
                    cx.update(|cx| query::invalidate(&key, cx));
                }
                answer
            })
        };
        let this = cx.weak_entity();
        let after = move |outcome: &ForgeOutcome, window: &mut Window, cx: &mut App| {
            if outcome.done || outcome.posted > 0 {
                then(outcome, window, cx);
            }
            let _ = this.update(cx, |detail, cx| detail.refresh(cx));
        };
        self.state.update(cx, |state, cx| state.run(call, after, window, cx));
    }

    /// The host refuses a watch it cannot keep, with why: the bar shows that, and says so when a pull request merged
    /// meanwhile.
    fn watch(&mut self, window: &mut Window, cx: &mut Context<Detail>) {
        let Some(shown) = &self.shown else { return };
        let (session, kind, number, on, linked) = (self.session.clone(), self.kind, self.number, !shown.watching, shown.linked);
        let call = move |_: Option<String>, cx: &mut App| {
            let (session, asked) = (session.clone(), data::toggle_watch(&session, number, on, cx));
            cx.spawn(async move |cx| {
                let said = asked.await?;
                // A watch belongs to a linked pull request, which the session's list shows with its status.
                if on && said.is_empty() && !linked {
                    cx.update(|cx| data::set_linked(&session, kind, number, true, cx)).await?;
                }
                Ok(ForgeOutcome { done: true, message: said, ..ForgeOutcome::default() })
            })
        };
        let this = cx.weak_entity();
        let after = move |_: &ForgeOutcome, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |detail, cx| detail.refresh(cx));
        };
        self.state.update(cx, |state, cx| state.run(call, after, window, cx));
    }

    fn link(&mut self, cx: &mut Context<Detail>) {
        let Some(shown) = &self.shown else { return };
        let written = data::set_linked(&self.session, self.kind, self.number, !shown.linked, cx);
        let state = self.state.clone();
        cx.spawn(async move |this, cx| {
            let written = written.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = written {
                    state.update(cx, |state, cx| state.fail(error, cx));
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Asks the page around it, once this view is no longer being changed.
    pub fn ask_page(&self, ask: impl FnOnce(&mut Items, &mut Window, &mut Context<Items>) + 'static, window: &mut Window, cx: &mut App) {
        let page = self.page.clone();
        window.defer(cx, move |window, cx| {
            let _ = page.update(cx, |page, cx| ask(page, window, cx));
        });
    }

    pub fn busy(&self, cx: &App) -> bool {
        self.state.read(cx).busy
    }

    /// A field whose text becomes an action.
    #[allow(clippy::too_many_arguments)]
    pub fn field(&self, id: impl Into<gpui_kit::ElementId>, label: impl Into<SharedString>, initial: &str, action: &'static str, make: impl Fn(String) -> ForgeAction + 'static, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let this = cx.weak_entity();
        let busy = self.busy(cx);
        let send = move |text: String, taken: parts::Taken, window: &mut Window, cx: &mut App| {
            let action = make(text);
            let _ = this.update(cx, |detail, cx| detail.act_then(action, Box::new(move |_, window, cx| taken(window, cx)), window, cx));
        };
        parts::field(id, label, initial.to_string(), tr(action, cx), busy, send, window, cx)
    }

    /// Names in frames, each with its × where the host lets them go.
    pub fn removable(&self, label: &'static str, none: &'static str, names: Vec<String>, remove: Option<fn(String) -> ForgeAction>, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let busy = self.busy(cx);
        let look = look(cx).tokens.clone();
        let mut row = xs(div()).flex().flex_wrap().items_center().gap(px(4.)).text_color(look.text_secondary).child(format!("{label}: {}", if names.is_empty() { none } else { "" }));
        for name in names {
            let of = name.clone();
            let cross = remove.map(|remove| {
                let name = format!("Remove {of}");
                let id = SharedString::from(format!("remove-{label}-{of}"));
                if busy {
                    return div().id(id).role(Role::Button).aria_label(name).aria_disabled(true).child("×");
                }
                parts::plain(id, name, cx.listener(move |detail, _, window, cx| detail.act(remove(of.clone()), window, cx)), window, cx).child("×")
            });
            row = row.child(div().flex().items_center().gap(px(4.)).rounded(crate::look::radius::MD).border_1().border_color(look.border).px(px(4.)).child(name).children(cross));
        }
        row.into_any_element()
    }

    pub fn labels(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> Vec<AnyElement> {
        let may = can(shown, "labels");
        let mut rows = vec![self.removable("Labels", "none", names(&shown.item, "labels", "name"), may.then_some(|name| ForgeAction::RemoveLabel { name }), window, cx)];
        if may {
            rows.push(self.field("label", tr("Label", cx), "", "Add", |name| ForgeAction::AddLabel { name }, window, cx));
        }
        rows
    }

    /// The description, and its editor behind Edit where it may be changed.
    pub fn description(&self, shown: &ForgeItem, cx: &mut Context<Detail>) -> Option<AnyElement> {
        let source = text(&shown.item, "body").to_string();
        let body = parts::body("description", &self.session, &source);
        if !can(shown, "edit") {
            return body;
        }
        let Some((editor, _)) = &self.description else {
            let edit = cx.listener(move |detail, _, window, cx| {
                detail.description = Some(Self::edit(8, source.clone(), window, cx));
                cx.notify();
            });
            let button = Button::new("edit-description").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Edit description", cx)).on_click(edit);
            return Some(div().flex().flex_col().gap(px(4.)).children(body).child(div().flex().child(button)).into_any_element());
        };
        let save = cx.listener(|detail, _, window, cx| {
            let Some((editor, _)) = &detail.description else { return };
            let action = ForgeAction::SetBody { body: editor.read(cx).value().to_string() };
            let this = cx.weak_entity();
            let then = move |_: &ForgeOutcome, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |detail, cx| {
                    detail.description = None;
                    cx.notify();
                });
            };
            detail.act_then(action, Box::new(then), window, cx);
        });
        let cancel = cx.listener(|detail, _, _, cx| {
            detail.description = None;
            cx.notify();
        });
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(Button::new("save-description").variant(Variant::Secondary).label(tr("Save description", cx)).disabled(self.busy(cx)).on_click(save))
            .child(Button::new("cancel-description").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(cancel));
        Some(div().flex().flex_col().gap(px(8.)).child(Textarea::new(editor, tr("Description", cx))).child(buttons).into_any_element())
    }

    pub fn edit(rows: usize, source: String, window: &mut Window, cx: &mut Context<Detail>) -> Edit {
        let editor = cx.new(|cx| TextareaState::new(window, cx).rows(rows).default_value(source));
        let typed = cx.subscribe(&editor, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        (editor, typed)
    }

    pub fn comments_error(shown: &ForgeItem, cx: &App) -> Option<AnyElement> {
        let error = text(&shown.item, "commentsError");
        (!error.is_empty()).then(|| alert("comments-error", error.to_string(), cx))
    }

    fn pull(&self, shown: &ForgeItem) -> PullRequestRef {
        let field = |name| text(&shown.item, name).to_string();
        PullRequestRef { revision: shown.head.clone(), number: self.number, title: field("title"), url: field("url"), head: field("headRefName"), base: field("baseRefName") }
    }

    /// The actions of the More menu, in its order; the last one, Copy link, stands apart.
    fn more(&self, shown: &ForgeItem) -> Vec<(&'static str, ForgeAction)> {
        let item = &shown.item;
        let (pulls, closed, flag) = (self.kind == Forge::PullRequests, is_closed(shown), |name: &str| item[name].as_bool().unwrap_or_default());
        let (fork, maintained) = (flag("isCrossRepository"), flag("maintainerCanModify"));
        let mut more = Vec::new();
        let mut offer = |when: bool, label, action| {
            if when {
                more.push((label, action));
            }
        };
        offer(pulls && !closed && can(shown, "draft") && flag("isDraft"), "Ready for review", ForgeAction::Ready);
        offer(pulls && !closed && can(shown, "draft") && !flag("isDraft"), "Convert to draft", ForgeAction::Draft);
        offer(pulls && !closed && shown.auto_merge && can(shown, "auto_merge"), "Remove from queue", ForgeAction::DisableAutoMerge);
        offer(pulls && fork && can(shown, "maintainer_edits"), if maintained { "Disallow edits from maintainers" } else { "Allow edits from maintainers" }, ForgeAction::MaintainerEdits { allow: !maintained });
        offer(pulls && fork && can(shown, "approve_workflows"), "Approve workflows to run", ForgeAction::ApproveWorkflows);
        offer(!closed && can(shown, "close"), "Close", ForgeAction::Close { reason: String::new() });
        offer(!pulls && !closed && can(shown, "close") && shown.provider == "github", "Close as not planned", ForgeAction::Close { reason: "not planned".into() });
        offer(shown.state == "CLOSED" && can(shown, "reopen"), "Reopen", ForgeAction::Reopen);
        offer(pulls && closed && !fork && can(shown, "delete_branch"), "Delete branch", ForgeAction::DeleteBranch);
        offer(pulls && shown.state == "MERGED" && can(shown, "revert"), "Revert PR", ForgeAction::Revert);
        more
    }

    fn header(&self, shown: &ForgeItem, stale: bool, cx: &mut Context<Detail>) -> AnyElement {
        let (item, pulls, closed) = (&shown.item, self.kind == Forge::PullRequests, is_closed(shown));
        let url = text(item, "url").to_string();
        let secondary = look(cx).text_secondary;
        let note = if pulls { self.watching.read(cx).note(&self.session, self.number, cx) } else { SharedString::default() };
        let more = self.more(shown);
        let menu = (!more.is_empty() || is_web(&url)).then(|| {
            let (this, link) = (cx.weak_entity(), url.clone());
            dropdown_menu("more").trigger(|trigger| dropdown_menu::Button::new("open", "More", trigger)).content(move |items, _, _| {
                let mut items = items.items(more.iter().map(|(label, action)| {
                    let (this, action) = (this.clone(), action.clone());
                    Item::new(*label).on_select(move |window, cx| {
                        let _ = this.update(cx, |detail, cx| detail.act(action.clone(), window, cx));
                    })
                }));
                if is_web(&link) {
                    let link = link.clone();
                    items = if more.is_empty() { items } else { items.separator() };
                    items = items.item(Item::new("Copy link").on_select(move |_, cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link.clone()))));
                }
                items
            })
        });
        let start = |work: bool| {
            let pull = self.pull(shown);
            cx.listener(move |detail: &mut Detail, _: &gpui_kit::ClickEvent, window, cx| {
                let pull = pull.clone();
                detail.ask_page(move |page, window, cx| page.start(pull, work, window, cx), window, cx);
            })
        };
        let (work, explain) = (start(true), start(false));
        let starts = pulls && self.page.read_with(cx, |page, _| !page.starting()).unwrap_or_default();
        let session = self.session.clone();
        let ghost = |id: &'static str, label: &'static str| Button::new(id).variant(Variant::Ghost).label(tr(label, cx));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(div().text_color(secondary).child(format!("#{}", self.number)))
            .child(heading(text(item, "title")))
            .when(closed, |header| header.child(Badge::new("state", tr(if shown.state == "MERGED" { "Merged" } else { "Closed" }, cx))))
            .when(!closed && item["isDraft"].as_bool().unwrap_or_default(), |header| header.child(Badge::new("draft", tr("Draft", cx))))
            .child(
                Button::new("link")
                    .variant(Variant::Secondary)
                    .label(tr(if shown.linked { "Linked to this session" } else { "Link to this session" }, cx))
                    .disabled(shown.linked)
                    .on_click(cx.listener(|detail, _, _, cx| detail.link(cx))),
            )
            .when(shown.linked, |header| header.child(ghost("unlink", "Unlink").on_click(cx.listener(|detail, _, _, cx| detail.link(cx)))))
            .when(pulls && !closed, |header| {
                let word = if shown.watching { "Stop watching" } else { "Watch" };
                header.child(ghost("watch", word).pressed(shown.watching).disabled(self.busy(cx)).on_click(cx.listener(|detail, _, window, cx| detail.watch(window, cx))))
            })
            .when(!note.is_empty(), |header| header.child(xs(div()).id("watch-status").role(Role::Status).aria_label(format!("Watch status: {note}")).text_color(secondary).child(note.clone())))
            .when(starts, |header| header.child(ghost("work", "Work on PR").disabled(stale).on_click(work)).child(ghost("explain", "Explain this PR").on_click(explain)))
            .when(is_web(&url), |header| {
                header.child(ghost("browser", if shown.provider == "github" { "Open on GitHub" } else { "Open on host" }).on_click(move |_, window, cx| data::open_link(&session, &url, window, cx)))
            })
            .children(menu)
            .into_any_element()
    }

    fn issue(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let item = &shown.item;
        let states: Vec<String> = names(item, "states", "name");
        let mut rows: Vec<AnyElement> = Vec::new();
        if can(shown, "edit") {
            rows.push(self.field("title", tr("Title", cx), text(item, "title"), "Rename", |title| ForgeAction::Rename { title }, window, cx));
        }
        if can(shown, "states") && !states.is_empty() {
            let (this, now) = (cx.weak_entity(), text(item, "stateName").to_string());
            let select = pick("issue-state", tr("Issue state", cx), now.clone(), parts::named(&states), move |name, window, cx| {
                let _ = this.update(cx, |detail, cx| {
                    if !detail.busy(cx) && **name != *now {
                        detail.act(ForgeAction::SetState { name: name.to_string() }, window, cx);
                    }
                });
            });
            rows.push(div().flex().child(select).into_any_element());
        }
        rows.extend(self.description(shown, cx));
        let assigns = can(shown, "assignees");
        rows.push(self.removable("Assignees", "none", names(item, "assignees", "login"), assigns.then_some(|login| ForgeAction::RemoveAssignee { login }), window, cx));
        if assigns {
            rows.push(self.field("assignee", tr("Assignee", cx), "", "Assign", |login| ForgeAction::AddAssignee { login }, window, cx));
        }
        rows.extend(self.labels(shown, window, cx));
        rows.extend(Self::comments_error(shown, cx));
        rows.push(self.comment_list(shown, window, cx));
        if can(shown, "comment") {
            rows.push(self.field("comment", tr("Comment", cx), "", "Comment", |body| ForgeAction::Comment { body }, window, cx));
        }
        column("issue", rows)
    }

    fn tabs(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let guides = self.settings.data(cx).is_some_and(|settings| settings.review_guides);
        let tabs = [("summary", "Summary", View::Summary, true), ("timeline", "Timeline", View::Timeline, true), ("code", "Code", View::Code, true), ("artifacts", "Artifacts", View::Artifacts, !shown.artifacts.is_empty()), ("guide", "Guide", View::Guide, guides)];
        let mut shown = Vec::new();
        for (id, label, view, there) in tabs {
            let this = cx.weak_entity();
            let select = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |detail, cx| {
                    detail.view = view;
                    cx.notify();
                });
            };
            if there {
                shown.push(kind_tab(id, tr(label, cx), self.view == view, select, window, cx));
            }
        }
        div().id("views").role(Role::TabList).aria_label(tr("View", cx)).flex().gap(px(4.)).children(shown).into_any_element()
    }

    pub fn names(item: &Value, list: &str, field: &str) -> Vec<String> {
        names(item, list, field)
    }
}

/// The rows of a tab, which scroll.
pub fn column(id: &'static str, rows: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    ScrollArea::plain(id, ScrollbarAxis::Vertical).flex_1().child(div().flex().flex_col().gap(px(12.)).children(rows)).into_any_element()
}

impl Render for Detail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Detail>) -> impl IntoElement {
        let Some(shown) = self.shown.clone() else {
            return sm(div()).flex_1().text_color(look(cx).danger).children(self.read.error(cx).cloned()).into_any_element();
        };
        let stale = self.read.data(cx).is_some_and(|read| read.head != shown.head);
        let news = stale.then(|| {
            let line = tr("New commits were pushed. Load them before you merge or send a review.", cx);
            sm(boxed(cx))
                .id("news")
                .role(Role::Alert)
                .aria_label(line.clone())
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().child(line))
                .child(Button::new("load").variant(Variant::Secondary).label(tr("Load new commits", cx)).on_click(cx.listener(|detail, _, window, cx| detail.take(true, window, cx))))
        });
        let mut rows = vec![self.header(&shown, stale, cx)];
        rows.extend(news.map(IntoElement::into_any_element));
        rows.extend(confirm_bar("state", &self.state, cx));
        rows.extend(crate::ui::bots::on_item(&self.session, self.kind, self.number, text(&shown.item, "title"), window, cx));
        if self.kind == Forge::Issues {
            rows.push(self.issue(&shown, window, cx));
        } else {
            rows.push(self.tabs(&shown, window, cx));
            rows.push(match self.view {
                View::Summary => self.summary(&shown, window, cx),
                View::Timeline => self.timeline(&shown, window, cx),
                View::Code => self.code(&shown, window, cx),
                View::Artifacts => self.artifacts(&shown, window, cx),
                View::Guide => self.guide(&shown, stale, window, cx),
            });
        }
        div()
            .id("detail")
            .role(Role::Article)
            .aria_label(format!("#{}", self.number))
            .on_key_down(cx.listener(|detail, event: &gpui_kit::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    detail.state.update(cx, |state, cx| state.cancel(cx));
                    detail.stack.update(cx, |state, cx| state.cancel(cx));
                }
            }))
            .flex()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .flex_col()
            .gap(px(12.))
            .children(rows)
            .into_any_element()
    }
}
