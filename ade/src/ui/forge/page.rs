//! The pull requests and issues page: the repository of a session through its host's tool, a list beside the one picked.
//! The list filters by state, review status, author and label, groups and sorts, keeps named views, and closes several
//! rows at once after a Shift-drag. Linear and Jira issues sit beside the host's own, and the session's linked items,
//! with the watch on each pull request, sit above the list (`forge-page.tsx`).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use ade_host::forge::{self, ForgeAction, ForgeConfirm, ForgeOutcome, ForgeRepo, ForgeRow, ForgeScope, ForgeSettings, ForgeView};
use gpui_kit::base::{ElementExt as _, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable, Keystroke, MouseButton, MouseDownEvent, Pixels, Role, SharedString, Subscription, Task, Window, div, px};

use super::data;
use super::detail::{Detail, PullRequestRef};
use super::links::{LinkedList, Open};
use super::model::{Filter, GROUPS, Grouping, Sorting, drag_selection, filter_rows, group_rows, is_web, opens_in_app, parse_item_url, restore_view, sort_rows, view_of};
use super::new_issue::{Done, NewIssue};
use super::parts::{Confirmed, alert, confirm_bar, input, kind_tab, named, pick, plain, sm, status};
use super::tracker::{TrackerPage, list_row, trackers};
use super::tracker_model::Tracker;
use crate::host;
use crate::i18n::tr;
use crate::look::look;
use crate::query::{self, Held};
use crate::ui::data as shared;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::nav::{self, Forge, Go};

const STATES: [(&str, &str); 4] = [("open", "Open"), ("closed", "Closed"), ("merged", "Merged"), ("all", "All")];

/// The least width that has room for the list and an item beside it.
const BOTH: f32 = 860.;

pub type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// The page itself, for the window's page and the panels that hold one.
pub struct Items {
    session: String,
    /// The session's project, which Linear teams and Jira projects are bound to.
    project: String,
    kind: Forge,
    tracker: Option<Entity<TrackerPage>>,
    source: Option<Tracker>,
    /// Another repository's folder, empty for the session's own.
    dir: String,
    search: Entity<InputState>,
    filter: Filter,
    grouping: Grouping,
    sorting: Sorting,
    shown: Option<u64>,
    detail: Option<(String, Forge, u64, Entity<Detail>)>,
    picked: Vec<u64>,
    /// The row a Shift-drag started on.
    drag: Option<u64>,
    bulk: Entity<Confirmed>,
    filing: Option<Entity<NewIssue>>,
    view_name: Entity<InputState>,
    view_note: SharedString,
    /// A view that waits for the list of its state.
    pending: Option<ForgeView>,
    saving: Option<Task<()>>,
    handoff: Option<Task<()>>,
    handoff_error: SharedString,
    linked: Entity<LinkedList>,
    settings: Held<ForgeSettings>,
    repo: Held<ForgeRepo>,
    list: Held<Vec<ForgeRow>>,
    close: Close,
    /// It shows one item alone, opened from elsewhere, and no list.
    single: bool,
    /// Too narrow for the list beside an item.
    narrow: bool,
    focus: FocusHandle,
    _list_seen: [Subscription; 2],
    _seen: Vec<Subscription>,
}

/// The last part of a folder's path, whichever slash it is written with.
fn name_of(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|name| !name.is_empty()).unwrap_or(path)
}

fn distinct<'a>(names: impl Iterator<Item = &'a String>) -> Vec<String> {
    names.filter(|name| !name.is_empty()).collect::<BTreeSet<_>>().into_iter().cloned().collect()
}

/// `several` choices after the one that leaves everything in.
fn all_or(all: &'static str, several: &[String]) -> Vec<Choice> {
    [Choice::new("", all)].into_iter().chain(named(several)).collect()
}

impl Items {
    pub fn new(session: String, project: String, kind: Forge, number: Option<u64>, close: Close, window: &mut Window, cx: &mut Context<Items>) -> Items {
        let scope = ForgeScope::Session(session.clone());
        let filter = Filter { state: "open".into(), ..Filter::default() };
        let (settings, repo, list) = (data::settings(cx), data::repo(&session, &scope, cx), data::rows(&session, &scope, kind, &filter.state, cx));
        let (search, typed) = input(window, cx, Some(tr("Filter by title, author or number, or paste a link", cx)), |page: &mut Items, window, cx| page.go_to_typed(window, cx));
        let (view_name, named) = input(window, cx, Some(tr("Name this view", cx)), |_, _, _| {});
        let bulk = cx.new(|_| Confirmed::default());
        let open: Open = {
            let page = cx.weak_entity();
            Rc::new(move |kind, number, window, cx| {
                let _ = page.update(cx, |page, cx| {
                    (page.filing, page.picked) = (None, Vec::new());
                    page.set_kind(kind, cx);
                    page.show(Some(number), window, cx);
                });
            })
        };
        let linked = cx.new(|cx| LinkedList::new(session.clone(), open, cx));
        let (sessions, projects) = (shared::sessions(cx), shared::projects(cx));
        let seen = vec![
            typed,
            named,
            query::watch(&settings, cx),
            cx.observe(&bulk, |_, _, cx| cx.notify()),
            cx.observe(&linked, |_, _, cx| cx.notify()),
            query::watch(&sessions, cx),
            query::watch(&projects, cx),
        ];
        let list_seen = [Self::follow(&list, window, cx), query::watch(&repo, cx)];
        let mut page = Items {
            session,
            project,
            kind,
            tracker: None,
            source: None,
            dir: String::new(),
            search,
            filter,
            grouping: Grouping::Review,
            sorting: Sorting::Updated,
            shown: None,
            detail: None,
            picked: Vec::new(),
            drag: None,
            bulk,
            filing: None,
            view_name,
            view_note: SharedString::default(),
            pending: None,
            saving: None,
            handoff: None,
            handoff_error: SharedString::default(),
            linked,
            settings,
            repo,
            list,
            close,
            single: false,
            narrow: false,
            focus: cx.focus_handle(),
            _list_seen: list_seen,
            _seen: seen,
        };
        page.show(number, window, cx);
        page
    }

    /// One item without the list, as a tab of its own.
    pub fn single(session: String, project: String, kind: Forge, number: u64, close: Close, window: &mut Window, cx: &mut Context<Items>) -> Items {
        let mut page = Items::new(session, project, kind, Some(number), close, window, cx);
        page.single = true;
        page.tell_detail(cx);
        page
    }

    /// Whether text is being written that nothing keeps once the page is gone. A review's draft is kept.
    pub fn is_unsaved(&self, cx: &App) -> bool {
        let edits = self.detail.as_ref().is_some_and(|(.., detail)| {
            let detail = detail.read(cx);
            detail.renaming || detail.description.is_some() || !detail.comments.is_empty()
        });
        edits || self.filing.as_ref().is_some_and(|issue| issue.read(cx).has_text(cx)) || self.tracker.as_ref().is_some_and(|tracker| tracker.read(cx).has_text(cx))
    }

    /// Whether Escape has something to take back here, before it may close the page.
    pub fn takes_escape(&self, cx: &App) -> bool {
        let detail = self.detail.as_ref().is_some_and(|(.., detail)| {
            let detail = detail.read(cx);
            detail.armed.is_some() || detail.state.read(cx).asks() || detail.stack.read(cx).asks()
        });
        !self.picked.is_empty() || self.bulk.read(cx).asks() || detail
    }

    fn alone(&self) -> bool {
        self.single || self.narrow && self.detail.is_some()
    }

    /// From an item back to the list, or to where it was opened from.
    pub fn back(&mut self, window: &mut Window, cx: &mut Context<Items>) {
        if self.single {
            let close = self.close.clone();
            window.defer(cx, move |window, cx| close(window, cx));
        } else {
            self.show(None, window, cx);
        }
    }

    fn follow(list: &Held<Vec<ForgeRow>>, window: &mut Window, cx: &mut Context<Items>) -> Subscription {
        cx.observe_in(list, window, |page, _, window, cx| {
            page.check_pending(window, cx);
            page.tell_detail(cx);
            cx.notify();
        })
    }

    fn scope(&self) -> ForgeScope {
        if self.dir.is_empty() { ForgeScope::Session(self.session.clone()) } else { ForgeScope::Project(self.dir.clone()) }
    }

    /// The session whose checkout the shown item is read in; none is open for another repository without one.
    fn owner(&self, cx: &mut App) -> Option<String> {
        if self.dir.is_empty() {
            return Some(self.session.clone());
        }
        let sessions = shared::sessions(cx);
        sessions.data(cx)?.iter().find(|session| session.remote_cwd.is_none() && session.remote_host.is_none() && session.project == self.dir).map(|session| session.id.clone())
    }

    /// Asks for the list the filters name now.
    fn read_list(&mut self, window: &mut Window, cx: &mut Context<Items>) {
        let scope = self.scope();
        self.list = data::rows(&self.session, &scope, self.kind, &self.filter.state, cx);
        self.repo = data::repo(&self.session, &scope, cx);
        self._list_seen = [Self::follow(&self.list, window, cx), query::watch(&self.repo, cx)];
        self.tell_detail(cx);
        cx.notify();
    }

    fn set_kind(&mut self, kind: Forge, cx: &mut Context<Items>) {
        (self.source, self.tracker) = (None, None);
        self.kind = kind;
        cx.notify();
    }

    /// Shows an item beside the list, or none.
    fn show(&mut self, number: Option<u64>, window: &mut Window, cx: &mut Context<Items>) {
        self.shown = number;
        self.read_list(window, cx);
        let owner = self.owner(cx);
        self.detail = number.zip(owner).map(|(number, owner)| {
            if let Some(same) = self.detail.take_if(|(session, kind, shown, _)| *session == owner && *kind == self.kind && *shown == number) {
                return same;
            }
            let (kind, of) = (self.kind, owner.clone());
            let page = cx.weak_entity();
            let detail = cx.new(|cx| Detail::new(of, kind, number, page, window, cx));
            (owner, kind, number, detail)
        });
        self.tell_detail(cx);
        cx.notify();
    }

    /// The shown item draws its stack from the list's rows.
    fn tell_detail(&self, cx: &mut Context<Items>) {
        if let Some((.., detail)) = &self.detail {
            let (rows, alone) = (self.list.data(cx).cloned(), self.alone());
            detail.update(cx, |detail, cx| detail.set_rows(rows, alone, cx));
        }
    }

    pub fn open(&mut self, number: u64, window: &mut Window, cx: &mut Context<Items>) {
        self.show(Some(number), window, cx);
    }

    fn pick_kind(&mut self, kind: Forge, window: &mut Window, cx: &mut Context<Items>) {
        self.view_name.update(cx, |name, cx| name.set_value("", window, cx));
        (self.view_note, self.pending) = (SharedString::default(), None);
        (self.picked, self.filing) = (Vec::new(), None);
        self.set_kind(kind, cx);
        self.show(None, window, cx);
    }

    fn pick_tracker(&mut self, tracker: Tracker, window: &mut Window, cx: &mut Context<Items>) {
        if self.source.as_ref() == Some(&tracker) {
            return;
        }
        let (session, of, project) = (self.session.clone(), tracker.clone(), self.project.clone());
        self.tracker = Some(cx.new(|cx| TrackerPage::new(session, of, project, window, cx)));
        self.source = Some(tracker);
        (self.shown, self.detail, self.picked) = (None, None, Vec::new());
        cx.notify();
    }

    /// A pasted link or `#number` opens that item, also one the list does not hold.
    fn go_to_typed(&mut self, window: &mut Window, cx: &mut Context<Items>) {
        let text = self.search.read(cx).value();
        let Some((kind, number)) = parse_item_url(&text).filter(|_| self.dir.is_empty()) else { return };
        let plain = text.trim().trim_start_matches('#').chars().all(|char| char.is_ascii_digit());
        self.kind = if plain { self.kind } else { kind };
        self.search.update(cx, |field, cx| field.set_value("", window, cx));
        self.show(Some(number), window, cx);
    }

    /// The item a tab brought back shows again: one of the session's own repository.
    pub fn kept(&self) -> Option<(Forge, u64)> {
        self.shown.filter(|_| self.source.is_none() && self.dir.is_empty()).map(|number| (self.kind, number))
    }

    /// The item that has the page to itself, for the title of its tab.
    pub fn alone_with(&self) -> Option<(Forge, u64)> {
        self.shown.filter(|_| self.alone()).map(|number| (self.kind, number))
    }

    pub fn copy_number(&self, cx: &mut App) {
        if let Some(number) = self.shown {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(format!("#{number}")));
        }
    }

    fn views(&self, cx: &App) -> Vec<ForgeView> {
        let kind = super::model::kind_id(self.kind);
        self.settings.data(cx).map(|settings| settings.views.iter().filter(|view| view.kind == kind).cloned().collect()).unwrap_or_default()
    }

    fn apply(&mut self, view: ForgeView, window: &mut Window, cx: &mut Context<Items>) {
        let available = STATES.iter().any(|(state, _)| *state == view.state && (self.kind == Forge::PullRequests || *state != "merged"));
        self.filter.state = if available { view.state.clone() } else { "open".into() };
        self.view_name.update(cx, |name, cx| name.set_value(view.name.clone(), window, cx));
        (self.view_note, self.picked) = (SharedString::default(), Vec::new());
        self.pending = Some(view);
        self.show(None, window, cx);
        self.check_pending(window, cx);
    }

    /// The state picks another question to the host. Author and label are checked against the list it answers, never the
    /// one just left or a page that still loads.
    fn check_pending(&mut self, window: &mut Window, cx: &mut Context<Items>) {
        if self.list.read(cx).loading {
            return;
        }
        let Some(view) = self.pending.take() else { return };
        let Some(rows) = self.list.data(cx).cloned() else {
            self.view_note = "Could not check the saved filters. Refresh the list and choose the view again.".into();
            return;
        };
        let mut restored = restore_view(&view, &rows);
        if !view.state.is_empty() && view.state != self.filter.state {
            restored.dropped.insert(0, "state");
        }
        self.search.update(cx, |field, cx| field.set_value(view.search.clone(), window, cx));
        self.filter = Filter { state: self.filter.state.clone(), text: String::new(), group: restored.group, author: restored.author, assignee: restored.assignee, label: restored.label };
        (self.grouping, self.sorting) = (restored.grouping, restored.sort);
        self.view_note = if restored.dropped.is_empty() { SharedString::default() } else { format!("Skipped unavailable filters: {}.", restored.dropped.join(", ")).into() };
        cx.notify();
    }

    fn save_view(&mut self, remove: bool, window: &mut Window, cx: &mut Context<Items>) {
        let Some(settings) = self.settings.data(cx).cloned().filter(|_| self.saving.is_none()) else { return };
        let filter = Filter { text: self.search.read(cx).value().to_string(), ..self.filter.clone() };
        let view = view_of(&self.view_name.read(cx).value(), self.kind, &filter, self.grouping, self.sorting);
        if view.name.is_empty() {
            return;
        }
        let same = |each: &ForgeView| each.kind == view.kind && each.name == view.name;
        let known = settings.views.iter().any(same);
        let mut next = (*settings).clone();
        next.views.retain(|each| !same(each));
        if !remove {
            next.views.push(view);
        }
        let saving = data::save_settings(next, cx);
        self.saving = Some(cx.spawn_in(window, async move |this, cx| {
            let saved = saving.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = None;
                this.view_note = match saved {
                    Ok(_) => {
                        this.view_name.update(cx, |name, cx| name.set_value("", window, cx));
                        tr(
                            if remove {
                                "View deleted."
                            } else if known {
                                "View updated."
                            } else {
                                "View saved."
                            },
                            cx,
                        )
                    }
                    Err(error) => error.into(),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// One question for the whole selection: the host asks for each row, and each row closes with its own token.
    fn close_picked(&mut self, window: &mut Window, cx: &mut Context<Items>) {
        let (session, kind, numbers) = (self.session.clone(), data::host_kind(self.kind), self.picked.clone());
        let term = if self.kind == Forge::PullRequests { self.term(cx) } else { "issue".into() };
        let tokens: Rc<RefCell<BTreeMap<u64, String>>> = Rc::default();
        let call = move |token: Option<String>, cx: &mut App| {
            let (session, numbers, term, tokens) = (session.clone(), numbers.clone(), term.clone(), tokens.clone());
            let known = if token.is_some() { std::mem::take(&mut *tokens.borrow_mut()) } else { BTreeMap::new() };
            let asked = host::call(
                move |app| async move {
                    let mut said: Vec<(u64, Result<ForgeOutcome, String>)> = Vec::new();
                    for number in numbers {
                        let confirm = known.get(&number).cloned();
                        let answer = forge::forge_act(app.state(), session.clone(), kind, number, ForgeAction::Close { reason: String::new() }, confirm).await;
                        let stop = token.is_none() && answer.is_err();
                        said.push((number, answer));
                        if stop {
                            break;
                        }
                    }
                    (token.is_some(), said)
                },
                cx,
            );
            cx.spawn(async move |_| {
                let (confirmed, said) = asked.await;
                let count = said.len();
                if confirmed {
                    let failed: Vec<String> = said.into_iter().filter_map(|(number, answer)| answer.err().map(|error| format!("#{number}: {error}"))).collect();
                    return if failed.is_empty() { Ok(ForgeOutcome { done: true, message: format!("Closed {count}."), ..ForgeOutcome::default() }) } else { Err(failed.join("\n")) };
                }
                let mut numbers = Vec::new();
                for (number, answer) in said {
                    if let Some(ask) = answer?.confirm {
                        tokens.borrow_mut().insert(number, ask.token);
                    }
                    numbers.push(format!("#{number}"));
                }
                let title = format!("Close {count} {term}{}?", if count == 1 { "" } else { "s" });
                Ok(ForgeOutcome { confirm: Some(ForgeConfirm { token: "selection".into(), title, detail: numbers.join(", ") }), ..ForgeOutcome::default() })
            })
        };
        let page = cx.weak_entity();
        let after = move |_: &ForgeOutcome, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                page.picked.clear();
                page.list.update(cx, |list, cx| list.refetch(cx));
                cx.notify();
            });
        };
        self.bulk.update(cx, |bulk, cx| bulk.run(call, after, window, cx));
    }

    fn term(&self, cx: &App) -> String {
        self.repo.data(cx).map(|repo| repo.term.clone()).filter(|term| !term.is_empty()).unwrap_or_else(|| "pull request".into())
    }

    /// A new session on the pull request: in a worktree at its head to work on it, or in the project to explain it.
    pub fn start(&mut self, pull: PullRequestRef, work: bool, window: &mut Window, cx: &mut Context<Items>) {
        if self.handoff.is_some() {
            return;
        }
        let target = if self.dir.is_empty() { self.project.clone() } else { self.dir.clone() };
        let started = host::call(move |app| hand_off(app, target, pull, work), cx);
        self.handoff_error = SharedString::default();
        self.handoff = Some(cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.handoff = None;
                for key in [shared::SIDEBAR, shared::SESSIONS] {
                    query::invalidate(key, cx);
                }
                match started {
                    Ok(id) => nav::go(Go::Session(id), window, cx),
                    Err(error) => this.handoff_error = error.into(),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn starting(&self) -> bool {
        self.handoff.is_some()
    }

    fn press(&mut self, row: &ForgeRow, event: &ClickEvent, window: &mut Window, cx: &mut Context<Items>) {
        if event.modifiers().shift {
            return;
        }
        let settings = self.settings.data(cx).map(|settings| (**settings).clone()).unwrap_or_default();
        if self.owner(cx).is_none() || self.kind == Forge::PullRequests && !opens_in_app(&event.modifiers(), &settings) {
            if is_web(&row.url) {
                data::open_link(&self.session, &row.url, window, cx);
            }
            return;
        }
        self.picked.clear();
        // The row may give way to what it opens: the page's own keys go on working.
        self.focus.focus(window, cx);
        self.show(Some(row.number), window, cx);
    }

    fn row(&self, row: &ForgeRow, order: &Rc<Vec<u64>>, window: &mut Window, cx: &mut Context<Items>) -> AnyElement {
        let number = row.number;
        let place = (row.stack.len() > 1).then(|| format!("{}/{}", row.stack.iter().position(|each| *each == number).map_or(0, |at| at + 1), row.stack.len()));
        let facts = if row.group.is_empty() {
            vec![row.author.clone(), row.assignees.join(", "), row.labels.join(", ")]
        } else {
            vec![row.author.clone(), row.checks.clone(), row.review.clone(), if row.ready { "Ready" } else { "Blocked" }.into(), format!("+{} -{}", row.additions, row.deletions)]
        };
        let facts = facts.into_iter().filter(|fact| !fact.is_empty()).collect::<Vec<_>>().join(" · ");
        let picked = self.picked.contains(&number);
        let (pressed, order) = (row.clone(), order.clone());
        let press = plain(("row", number), format!("#{number} {}, {facts}", row.title), cx.listener(move |page, event, window, cx| page.press(&pressed, event, window, cx)), window, cx);
        let look = look(cx);
        list_row(format!("#{number}").into(), &row.title, place, &facts, self.shown == Some(number), press, cx)
            .when(picked, |row| {
                row.bg(look.surface_muted).aria_toggled(gpui_kit::Toggled::True).child(div().absolute().inset_0().rounded(crate::look::radius::MD).border_1().border_color(look.border))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |page, event: &MouseDownEvent, _, cx| {
                    if event.modifiers.shift && page.dir.is_empty() {
                        cx.stop_propagation();
                        page.drag = Some(number);
                        page.picked = vec![number];
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |page, _, _, cx| {
                if let Some(from) = page.drag {
                    let picked = drag_selection(&order, from, number);
                    if page.picked != picked {
                        page.picked = picked;
                        cx.notify();
                    }
                }
            }))
            .into_any_element()
    }

    fn select(
        &self,
        id: &'static str,
        label: &'static str,
        value: &str,
        choices: Vec<Choice>,
        change: impl Fn(&mut Items, String, &mut Window, &mut Context<Items>) + 'static,
        cx: &mut Context<Items>,
    ) -> Select {
        let page = cx.weak_entity();
        pick(id, tr(label, cx), value.to_string(), choices, move |value, window, cx| {
            let _ = page.update(cx, |page, cx| {
                change(page, value.to_string(), window, cx);
                cx.notify();
            });
        })
    }

    fn filters(&self, all: &[ForgeRow], cx: &mut Context<Items>) -> Vec<AnyElement> {
        let pulls = self.kind == Forge::PullRequests;
        let sessions = shared::sessions(cx).data(cx).cloned();
        let folders = shared::projects(cx).data(cx).cloned();
        let local = sessions.iter().flat_map(|sessions| sessions.iter()).filter(|session| session.remote_cwd.is_none() && session.remote_host.is_none()).map(|session| session.project.clone());
        let mut projects: Vec<String> = Vec::new();
        for path in folders.iter().flat_map(|folders| folders.iter()).map(|folder| folder.path.clone()).chain(local) {
            if !path.is_empty() && path != self.project && !projects.contains(&path) {
                projects.push(path);
            }
        }
        let known = |choices: &[(&'static str, &'static str)]| choices.iter().map(|(value, label)| Choice::new(*value, *label)).collect::<Vec<_>>();
        let mut shown = Vec::new();
        if !projects.is_empty() {
            let choices = [Choice::new("", "This session")].into_iter().chain(projects.iter().map(|path| Choice::new(path.clone(), name_of(path).to_string()))).collect();
            shown.push(self.select(
                "repository",
                "Repository",
                &self.dir,
                choices,
                |page, dir, window, cx| {
                    (page.dir, page.picked) = (dir, Vec::new());
                    page.show(None, window, cx);
                },
                cx,
            ));
        }
        let states: Vec<(&str, &str)> = STATES.into_iter().filter(|(state, _)| pulls || *state != "merged").collect();
        shown.push(self.select(
            "state",
            "State",
            &self.filter.state,
            known(&states),
            |page, state, window, cx| {
                page.filter.state = state;
                page.read_list(window, cx);
            },
            cx,
        ));
        if pulls {
            shown.push(self.select("group", "Review status", &self.filter.group, all_or("All review statuses", &GROUPS.map(String::from)), |page, group, _, _| page.filter.group = group, cx));
        }
        shown.push(self.select("author", "Author", &self.filter.author, all_or("All authors", &distinct(all.iter().map(|row| &row.author))), |page, author, _, _| page.filter.author = author, cx));
        if !pulls {
            shown.push(self.select(
                "assignee",
                "Assignee",
                &self.filter.assignee,
                all_or("All assignees", &distinct(all.iter().flat_map(|row| &row.assignees))),
                |page, assignee, _, _| page.filter.assignee = assignee,
                cx,
            ));
        }
        shown.push(self.select("label", "Label", &self.filter.label, all_or("All labels", &distinct(all.iter().flat_map(|row| &row.labels))), |page, label, _, _| page.filter.label = label, cx));
        if pulls {
            let choices = known(&[("review", "Group by review status"), ("author", "Group by author"), ("none", "No groups")]);
            shown.push(self.select("grouping", "Group by", self.grouping.id(), choices, |page, by, _, _| page.grouping = Grouping::of(&by).unwrap_or(page.grouping), cx));
        }
        let choices = known(&[("updated", "Recently updated"), ("number", "Newest"), ("title", "Title")]);
        shown.push(self.select("sorting", "Sort by", self.sorting.id(), choices, |page, by, _, _| page.sorting = Sorting::of(&by).unwrap_or(page.sorting), cx));
        shown.into_iter().map(IntoElement::into_any_element).collect()
    }

    fn header(&self, all: &[ForgeRow], window: &mut Window, cx: &mut Context<Items>) -> AnyElement {
        let hosts = self.source.is_none();
        let listener = |page: &Items, cx: &mut Context<Items>, act: fn(&mut Items, &mut Window, &mut Context<Items>)| {
            let _ = page;
            let this = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |page, cx| act(page, window, cx));
            }
        };
        let mut tabs = vec![
            kind_tab("pulls", tr("Pull requests", cx), hosts && self.kind == Forge::PullRequests, listener(self, cx, |page, window, cx| page.pick_kind(Forge::PullRequests, window, cx)), window, cx),
            kind_tab("issues", tr("Issues", cx), hosts && self.kind == Forge::Issues, listener(self, cx, |page, window, cx| page.pick_kind(Forge::Issues, window, cx)), window, cx),
        ];
        for tracker in self.settings.data(cx).map(|settings| trackers(settings)).unwrap_or_default() {
            let label = match &tracker {
                Tracker::Linear(name) => format!("Linear: {name}"),
                Tracker::Jira(site) => format!("Jira: {site}"),
            };
            let (selected, this) = (self.source.as_ref() == Some(&tracker), cx.weak_entity());
            let select = move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |page, cx| page.pick_tracker(tracker.clone(), window, cx));
            };
            tabs.push(kind_tab(SharedString::from(format!("tracker-{label}")), label, selected, select, window, cx));
        }
        let files = self.kind == Forge::Issues && self.repo.data(cx).is_some_and(|repo| repo.can.iter().any(|can| can == "issue_write"));
        let close = self.close.clone();
        let new = (hosts && files)
            .then(|| Button::new("new-issue").variant(Variant::Ghost).size_of(Size::Sm).label(tr("New issue", cx)).on_click(cx.listener(|page, _, window, cx| page.toggle_filing(window, cx))));
        let refresh = hosts.then(|| {
            let refetch = cx.listener(|page, _, _, cx| page.list.update(cx, |list, cx| list.refetch(cx)));
            Button::new("refresh").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Refresh", cx)).on_click(refetch)
        });
        let done = tr("Done", cx);
        let done = Button::new("done").variant(Variant::Ghost).size_of(Size::Sm).name(done.clone()).tooltip(done).icon("x", 16.).on_click(move |_, window, cx| close(window, cx));
        let filters = hosts.then(|| {
            let search = div().flex_1().min_w(px(192.)).child(Input::new(&self.search, tr("Filter", cx)));
            div().flex().flex_wrap().items_center().gap(px(8.)).children(self.filters(all, cx)).child(search)
        });
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().id("kinds").role(Role::TabList).aria_label(tr("Kind", cx)).flex().flex_wrap().flex_1().min_w_0().gap(px(4.)).children(tabs))
                    .children(new)
                    .children(refresh)
                    .child(done),
            )
            .children(filters)
            .into_any_element()
    }

    fn toggle_filing(&mut self, window: &mut Window, cx: &mut Context<Items>) {
        self.filing = if self.filing.is_some() {
            None
        } else {
            let page = cx.weak_entity();
            let done: Done = Rc::new(move |_, cx| {
                let _ = page.update(cx, |page, cx| {
                    page.filing = None;
                    page.list.update(cx, |list, cx| list.refetch(cx));
                    cx.notify();
                });
            });
            let (scope, session) = (self.scope(), self.session.clone());
            Some(cx.new(|cx| NewIssue::new(scope, session, done, window, cx)))
        };
        cx.notify();
    }

    fn views_row(&self, cx: &mut Context<Items>) -> AnyElement {
        let views = self.views(cx);
        let name = self.view_name.read(cx).value();
        let selected = views.iter().any(|view| view.name == name.trim());
        let waits = self.saving.is_some() || self.pending.is_some();
        let warning = look(cx).warning;
        let blocked = self.repo.data(cx).map(|repo| repo.blocked.clone()).filter(|blocked| !blocked.is_empty());
        let choose = (!views.is_empty()).then(|| {
            let choices = [Choice::new("", "Saved views")].into_iter().chain(named(views.iter().map(|view| &view.name))).collect();
            self.select(
                "views",
                "Saved views",
                "",
                choices,
                move |page, name, window, cx| {
                    if let Some(view) = page.views(cx).into_iter().find(|view| view.name == name) {
                        page.apply(view, window, cx);
                    }
                },
                cx,
            )
            .text_size(px(14.))
        });
        let busy = self.bulk.read(cx).busy;
        sm(div())
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .children(choose)
            .child(div().w(px(182.)).flex_none().child(Input::new(&self.view_name, tr("View name", cx))))
            .child(
                Button::new("save-view")
                    .variant(Variant::Ghost)
                    .label(tr(if selected { "Update view" } else { "Save view" }, cx))
                    .disabled(name.trim().is_empty() || self.settings.data(cx).is_none() || waits)
                    .on_click(cx.listener(|page, _, window, cx| page.save_view(false, window, cx))),
            )
            .when(selected, |row| {
                row.child(Button::new("delete-view").variant(Variant::Ghost).label(tr("Delete view", cx)).disabled(waits).on_click(cx.listener(|page, _, window, cx| page.save_view(true, window, cx))))
            })
            .when(!self.view_note.is_empty(), |row| row.child(div().id("view-note").role(Role::Status).aria_label(self.view_note.clone()).child(self.view_note.clone())))
            .children(blocked.map(|blocked| div().text_color(warning).child(blocked)))
            .when(!self.picked.is_empty(), |row| {
                row.child(
                    div()
                        .id("selection")
                        .role(Role::Group)
                        .aria_label(tr("Selection", cx))
                        .ml_auto()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(format!("{} selected", self.picked.len()))
                        .child(
                            Button::new("close-picked")
                                .variant(Variant::Secondary)
                                .label(tr("Close selected", cx))
                                .disabled(busy)
                                .on_click(cx.listener(|page, _, window, cx| page.close_picked(window, cx))),
                        )
                        .child(Button::new("clear-picked").variant(Variant::Ghost).label(tr("Clear", cx)).on_click(cx.listener(|page, _, _, cx| {
                            page.picked.clear();
                            cx.notify();
                        }))),
                )
            })
            .into_any_element()
    }

    /// Hears a key while the page is drawn, wherever the focus is.
    fn key(&mut self, keys: &Keystroke, cx: &mut Context<Items>) {
        if keys.key == "escape" {
            self.picked.clear();
            cx.notify();
        } else if keys.key == "k" && keys.modifiers.secondary(cx) && keys.modifiers.shift && !keys.modifiers.alt {
            self.copy_number(cx);
        }
    }

    /// Hears how wide the page is, which says whether an item fits beside the list.
    fn measures(&self, cx: &mut Context<Items>) -> impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        let (page, narrow) = (cx.weak_entity(), self.narrow);
        move |bounds, _, cx| {
            let now = bounds.size.width < px(BOTH);
            if now != narrow {
                let page = page.clone();
                cx.defer(move |cx| {
                    let _ = page.update(cx, |page, cx| {
                        page.narrow = now;
                        page.tell_detail(cx);
                        cx.notify();
                    });
                });
            }
        }
    }

    fn list(&self, all: &[ForgeRow], window: &mut Window, cx: &mut Context<Items>) -> AnyElement {
        let pulls = self.kind == Forge::PullRequests;
        let typed = self.search.read(cx).value().to_string();
        let filter = Filter {
            state: self.filter.state.clone(),
            text: if parse_item_url(&typed).is_some() { String::new() } else { typed },
            group: if pulls { self.filter.group.clone() } else { String::new() },
            author: self.filter.author.clone(),
            assignee: if pulls { String::new() } else { self.filter.assignee.clone() },
            label: self.filter.label.clone(),
        };
        let mut rows = filter_rows(all, &filter);
        sort_rows(&mut rows, self.sorting);
        let groups = group_rows(rows, if pulls { self.grouping } else { Grouping::None });
        let order: Rc<Vec<u64>> = Rc::new(groups.iter().flat_map(|(_, rows)| rows.iter().map(|row| row.number)).collect());
        let secondary = look(cx).text_secondary;
        let mut shown = Vec::new();
        for (name, rows) in groups {
            let heading = (!name.is_empty()).then(|| crate::look::text(div(), 500, 12., 16.).pt(px(8.)).pb(px(4.)).text_color(secondary).child(format!("{name} ({})", rows.len())));
            let rows: Vec<AnyElement> = rows.into_iter().map(|row| self.row(row, &order, window, cx)).collect();
            shown.push(div().flex().flex_col().gap(px(2.)).children(heading).children(rows));
        }
        ScrollArea::plain("list", ScrollbarAxis::Vertical).name(tr("List", cx)).w(px(420.)).flex_none().child(div().flex().flex_col().gap(px(2.)).children(shown)).into_any_element()
    }
}

/// Makes the session of a handoff: started, its first message written, linked to the pull request.
async fn hand_off(app: ade_host::shell::AppHandle, target: String, pull: PullRequestRef, work: bool) -> Result<String, String> {
    if target.is_empty() {
        return Err("Open a local project first.".into());
    }
    if work && pull.revision.is_empty() {
        return Err("Reload the pull request to get its head commit.".into());
    }
    let PullRequestRef { revision, number, title, url, head, base } = pull;
    let id = if work { ade_host::ipc::start_in_worktree(app.clone(), target, None, Some(revision), Some(head.clone())).await? } else { ade_host::ipc::start_session(app.state(), Vec::new(), target)? };
    let text = if work { format!("Work on pull request #{number}: {title}") } else { format!("Explain pull request #{number}: {title}. Summarize the changes and flag risks. Do not edit files.") };
    ade_host::thread::save_draft(app.clone(), id.clone(), format!("{text}\n{url}\nBranch {head} into {base}."), None, None, None, None)?;
    forge::link_session(app.state(), id.clone(), forge::ForgeKind::PullRequests, number)?;
    Ok(id)
}

impl Focusable for Items {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Items {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Items>) -> impl IntoElement {
        let rows = self.list.data(cx).cloned();
        let all: &[ForgeRow] = rows.as_deref().map_or(&[], Vec::as_slice);
        let look = look(cx).tokens.clone();
        let (page, own) = (cx.weak_entity(), window.window_handle());
        // Its state lives as long as it is drawn, and so does what listens.
        window.use_keyed_state("keys", cx, |_, cx| {
            cx.observe_keystrokes(move |_, event, window, cx| {
                if window.window_handle() == own {
                    let _ = page.update(cx, |page, cx| page.key(&event.keystroke, cx));
                }
            })
        });
        let page = div()
            .id("forge")
            .role(Role::Region)
            .aria_label(tr("Pull requests and issues", cx))
            .track_focus(&self.focus)
            .on_mouse_up(MouseButton::Left, cx.listener(|page, _, _, _| page.drag = None))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|page, _, _, _| page.drag = None))
            .flex()
            .min_h_0()
            .flex_1()
            .flex_col()
            .on_prepaint(self.measures(cx));
        let starting = self.handoff.is_some().then(|| status("starting", tr("Preparing the pull request thread…", cx), cx).text_color(look.foreground).text_size(px(16.)).line_height(px(24.)));
        let failed = (!self.handoff_error.is_empty()).then(|| alert("start-error", self.handoff_error.clone(), cx));
        if let Some((.., detail)) = self.detail.as_ref().filter(|_| self.alone()) {
            let bars = (starting.is_some() || failed.is_some()).then(|| div().px(px(16.)).pt(px(8.)).children(starting).children(failed));
            return page.when(self.kind == Forge::Issues, |page| page.p(px(16.))).children(bars).child(detail.clone());
        }
        let page = page.gap(px(12.)).p(px(16.)).child(self.header(all, window, cx));
        if let Some(tracker) = &self.tracker {
            return page.child(tracker.clone());
        }
        let nothing = rows.as_ref().is_some_and(|rows| rows.is_empty()) && self.shown.is_none();
        let page = page
            .child(self.views_row(cx))
            .children(confirm_bar("bulk", &self.bulk, cx))
            .children(starting)
            .children(failed)
            // The session's own links, with the watch on each pull request; another repository's rows have none.
            .when(self.dir.is_empty() && self.linked.read(cx).any(cx), |page| page.child(self.linked.clone()))
            .children(self.filing.clone())
            .children(self.list.error(cx).cloned().map(|error| sm(div()).text_color(look.danger).child(error)));
        if nothing {
            let (pulls, open) = (self.kind == Forge::PullRequests, self.filter.state == "open");
            let line = match (pulls, open) {
                (true, true) => format!("No open {}s.", self.term(cx)),
                (true, false) => format!("No {}s in this state.", self.term(cx)),
                (false, true) => "No open issues.".into(),
                (false, false) => "No issues in this state.".into(),
            };
            return page.child(sm(div()).text_color(look.text_secondary).child(format!("{line} They show here once open in this repository.")));
        }
        page.child(div().flex().min_h_0().flex_1().gap(px(16.)).child(self.list(all, window, cx)).children(self.detail.as_ref().map(|(.., detail)| detail.clone())))
    }
}
