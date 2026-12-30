//! Linear and Jira issues beside the host's own: the list bound to the project, one issue with its comments, a comment,
//! a state change and a new issue. The host holds the keys and talks to the two services; the page never sees a token.
//! A Jira Service Management comment says which of the two it is: an internal note or a reply to the customer
//! (`forge-tracker.tsx`).

use ade_host::forge::{self, ForgeTrackerRequest};
use ade_host::shell::AppHandle;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Task, Window, div, px};
use serde_json::Value;

use super::data::{self, text};
use super::model::is_web;
use super::parts::{alert, area, beside, body, boxed, input, pick, plain, sm, xs};
use super::tracker_model::{Tracker, TrackerIssue};
use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::Choice;
use crate::ui::kit::textarea::Textarea;

fn ask(key: String, request: ForgeTrackerRequest, cx: &mut App) -> Held<Value> {
    query::query(key, move |app: AppHandle| forge::forge_tracker(app.state(), request.clone()), cx)
}

fn send(request: ForgeTrackerRequest, cx: &App) -> Task<Result<Value, String>> {
    host::call(move |app| async move { forge::forge_tracker(app.state(), request).await }, cx)
}

pub struct TrackerPage {
    session: String,
    tracker: Tracker,
    project: String,
    search: Entity<InputState>,
    list: Held<Value>,
    detail: Option<(String, Entity<Issue>)>,
    filing: Option<Filing>,
    _seen: [Subscription; 2],
}

struct Filing {
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    error: SharedString,
    sending: Option<Task<()>>,
    _typed: [Subscription; 2],
}

impl TrackerPage {
    pub fn new(session: String, tracker: Tracker, project: String, window: &mut Window, cx: &mut Context<TrackerPage>) -> TrackerPage {
        let (search, typed) = input(window, cx, None, |page: &mut TrackerPage, _, cx| page.look_for(cx));
        let list = ask(Self::key(&tracker, &project) + "/", tracker.list(&project, ""), cx);
        let seen = [typed, query::watch(&list, cx)];
        TrackerPage { session, tracker, project, search, list, detail: None, filing: None, _seen: seen }
    }

    /// Whether an issue or a comment is being written.
    pub fn has_text(&self, cx: &App) -> bool {
        let filing = self.filing.as_ref().is_some_and(|filing| !filing.title.read(cx).value().is_empty() || !filing.body.read(cx).value().is_empty());
        filing || self.detail.as_ref().is_some_and(|(_, issue)| !issue.read(cx).comment.read(cx).value().is_empty())
    }

    fn key(tracker: &Tracker, project: &str) -> String {
        format!("forge-tracker/{}/{}/{project}", tracker.id(), tracker.name())
    }

    fn look_for(&mut self, cx: &mut Context<TrackerPage>) {
        let search = self.search.read(cx).value().to_string();
        self.list = ask(format!("{}/{search}", Self::key(&self.tracker, &self.project)), self.tracker.list(&self.project, &search), cx);
        self._seen[1] = query::watch(&self.list, cx);
        cx.notify();
    }

    fn show(&mut self, id: String, window: &mut Window, cx: &mut Context<TrackerPage>) {
        let (session, tracker, list) = (self.session.clone(), self.tracker.clone(), Self::key(&self.tracker, &self.project));
        let of = id.clone();
        self.detail = Some((id, cx.new(|cx| Issue::new(session, tracker, of, list, window, cx))));
        cx.notify();
    }

    fn start_filing(&mut self, window: &mut Window, cx: &mut Context<TrackerPage>) {
        self.filing = if self.filing.is_some() {
            None
        } else {
            let ((title, a), (body, b)) = (input(window, cx, None, |_, _, _| {}), area(5, window, cx, None));
            Some(Filing { title, body, error: SharedString::default(), sending: None, _typed: [a, b] })
        };
        cx.notify();
    }

    fn file(&mut self, window: &mut Window, cx: &mut Context<TrackerPage>) {
        let Some(filing) = &mut self.filing else { return };
        let request = self.tracker.create(&self.project, &filing.title.read(cx).value(), &filing.body.read(cx).value());
        let sent = send(request, cx);
        filing.sending = Some(cx.spawn_in(window, async move |this, cx| {
            let made = sent.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match made {
                    Ok(made) => {
                        this.filing = None;
                        let id = [text(&made, "identifier"), text(&made, "key")].into_iter().find(|id| !id.is_empty()).map(str::to_string);
                        if let Some(id) = id {
                            this.show(id, window, cx);
                        }
                        this.list.update(cx, |list, cx| list.refetch(cx));
                    }
                    Err(error) => {
                        if let Some(filing) = &mut this.filing {
                            (filing.sending, filing.error) = (None, error.into());
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn form(&self, filing: &Filing, cx: &mut Context<TrackerPage>) -> AnyElement {
        let empty = filing.title.read(cx).value().trim().is_empty();
        boxed(cx)
            .id("new-issue")
            .role(Role::Group)
            .aria_label(tr("New issue", cx))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(Input::new(&filing.title, tr("Issue title", cx)).labelled())
            .child(Textarea::new(&filing.body, tr("Issue description", cx)).labelled())
            .when(!filing.error.is_empty(), |form| form.child(alert("error", filing.error.clone(), cx)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        Button::new("file")
                            .variant(Variant::Secondary)
                            .label(tr("File issue", cx))
                            .disabled(filing.sending.is_some() || empty)
                            .on_click(cx.listener(|page, _, window, cx| page.file(window, cx))),
                    )
                    .child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(cx.listener(|page, _, _, cx| {
                        page.filing = None;
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }
}

/// A row of a list: its number, its title and what is known of it, all one button.
pub fn list_row(number: SharedString, title: &str, place: Option<String>, facts: &str, shown: bool, press: gpui_kit::Stateful<gpui_kit::Div>, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let look = look(cx);
    press
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(2.))
        .rounded(radius::MD)
        .px(px(8.))
        .py(px(4.))
        .aria_selected(shown)
        .when(shown, |row| row.bg(look.surface_muted))
        .child(
            sm(div())
                .flex()
                .gap(px(8.))
                .child(xs(div()).text_color(look.text_secondary).child(number))
                .child(div().flex_1().min_w_0().truncate().child(title.to_string()))
                .children(place.map(|place| xs(div()).text_color(look.text_secondary).child(place))),
        )
        .child(xs(div()).truncate().text_color(look.text_secondary).child(facts.to_string()))
}

impl Render for TrackerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TrackerPage>) -> impl IntoElement {
        let rows: Option<Vec<TrackerIssue>> = self.list.data(cx).map(|list| list.as_array().into_iter().flatten().map(|raw| self.tracker.issue(raw)).collect());
        let shown = self.detail.as_ref().map(|(id, _)| id.clone());
        let secondary = look(cx).text_secondary;
        let list = rows.iter().flatten().map(|row| {
            let facts = [row.state.clone(), row.assignee.clone(), row.labels.join(", ")].into_iter().filter(|fact| !fact.is_empty()).collect::<Vec<_>>().join(" · ");
            let id = row.id.clone();
            let press = plain(SharedString::from(row.id.clone()), format!("{} {}", row.id, row.title), cx.listener(move |page, _, window, cx| page.show(id.clone(), window, cx)), window, cx);
            list_row(row.id.clone().into(), &row.title, None, &facts, shown.as_deref() == Some(&row.id), press, cx)
        });
        let list: Vec<_> = list.collect();
        div()
            .flex()
            .min_h_0()
            .flex_1()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .child(beside(Input::new(&self.search, tr("Search issues", cx))))
                    .child(Button::new("search").variant(Variant::Secondary).label(tr("Search", cx)).on_click(cx.listener(|page, _, _, cx| page.look_for(cx))))
                    .child(Button::new("new").variant(Variant::Ghost).label(tr("New issue", cx)).on_click(cx.listener(|page, _, window, cx| page.start_filing(window, cx)))),
            )
            .children(self.filing.as_ref().map(|filing| self.form(filing, cx)))
            .children(self.list.error(cx).cloned().map(|error| alert("list-error", error, cx)))
            .when(rows.as_ref().is_some_and(Vec::is_empty), |page| page.child(sm(div()).text_color(secondary).child(tr("No open issues match.", cx))))
            .child(
                div()
                    .flex()
                    .min_h_0()
                    .flex_1()
                    .gap(px(16.))
                    .child(ScrollArea::plain("list", ScrollbarAxis::Vertical).name(tr("List", cx)).w(px(420.)).flex_none().child(div().flex().flex_col().gap(px(2.)).children(list)))
                    .children(self.detail.as_ref().map(|(_, detail)| detail.clone())),
            )
    }
}

struct Issue {
    session: String,
    tracker: Tracker,
    id: String,
    /// The lists that show it.
    list: String,
    issue: Held<Value>,
    states: Held<Value>,
    comment: Entity<TextareaState>,
    error: SharedString,
    sending: Option<Task<()>>,
    _seen: [Subscription; 3],
}

impl Issue {
    fn new(session: String, tracker: Tracker, id: String, list: String, window: &mut Window, cx: &mut Context<Issue>) -> Issue {
        let key = format!("forge-tracker-issue/{}/{}/{id}", tracker.id(), tracker.name());
        let issue = ask(key.clone(), tracker.read(&id), cx);
        let states = ask(format!("{key}/states"), tracker.states(&id), cx);
        let (comment, typed) = area(3, window, cx, None);
        let seen = [query::watch(&issue, cx), query::watch(&states, cx), typed];
        Issue { session, tracker, id, list, issue, states, comment, error: SharedString::default(), sending: None, _seen: seen }
    }

    /// `clears` empties the comment once it was taken.
    fn send(&mut self, request: ForgeTrackerRequest, clears: bool, window: &mut Window, cx: &mut Context<Issue>) {
        let sent = send(request, cx);
        self.sending = Some(cx.spawn_in(window, async move |this, cx| {
            let sent = sent.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.sending = None;
                match sent {
                    Ok(_) => {
                        this.error = SharedString::default();
                        if clears {
                            this.comment.update(cx, |comment, cx| comment.set_value("", window, cx));
                        }
                        query::invalidate(&format!("forge-tracker-issue/{}/{}/{}", this.tracker.id(), this.tracker.name(), this.id), cx);
                        query::invalidate(&this.list, cx);
                    }
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn write(&self, id: &'static str, label: &'static str, internal: bool, disabled: bool, cx: &mut Context<Issue>) -> Button {
        let write = cx.listener(move |issue: &mut Issue, _: &gpui_kit::ClickEvent, window, cx| {
            let request = issue.tracker.comment(&issue.id, &issue.comment.read(cx).value(), internal);
            issue.send(request, true, window, cx);
        });
        Button::new(id).variant(Variant::Secondary).label(tr(label, cx)).disabled(disabled).on_click(write)
    }
}

impl Render for Issue {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Issue>) -> impl IntoElement {
        let look = look(cx).tokens.clone();
        let Some(raw) = self.issue.data(cx).cloned() else {
            return sm(div()).flex_1().text_color(look.danger).children(self.issue.error(cx).cloned()).into_any_element();
        };
        let issue = self.tracker.issue(&raw);
        let linear = matches!(self.tracker, Tracker::Linear(_));
        let states = self.states.data(cx).and_then(|states| states.as_array().cloned()).unwrap_or_default();
        let choices = [Choice::new("", if issue.state.is_empty() { "Move to…".into() } else { issue.state.clone() })]
            .into_iter()
            .chain(states.iter().map(|state| Choice::new(text(state, "id").to_string(), text(state, "name").to_string())));
        let move_to = {
            let this = cx.weak_entity();
            move |to: &SharedString, window: &mut Window, cx: &mut App| {
                if !to.is_empty() {
                    let _ = this.update(cx, |issue, cx| issue.send(issue.tracker.move_to(&issue.id, to), false, window, cx));
                }
            }
        };
        let empty = self.sending.is_some() || self.comment.read(cx).value().trim().is_empty();
        let (session, url) = (self.session.clone(), issue.url.clone());
        let assigned = if issue.assignee.is_empty() { String::new() } else { format!("Assigned to {}", issue.assignee) };
        let about = [assigned, issue.labels.join(", ")].into_iter().filter(|fact| !fact.is_empty()).collect::<Vec<_>>().join(" · ");
        let buttons = if linear {
            vec![self.write("comment", "Comment", false, empty, cx)]
        } else {
            vec![self.write("internal", "Internal note", true, empty, cx), self.write("reply", "Reply to customer", false, empty, cx)]
        };
        let comments = issue.comments.iter().enumerate().map(|(at, (author, said))| {
            boxed(cx).id(("comment", at)).role(Role::ListItem).flex().flex_col().gap(px(4.)).child(xs(div()).text_color(look.text_secondary).child(author.clone())).child(sm(div()).child(said.clone()))
        });
        let comments: Vec<_> = comments.collect();
        ScrollArea::plain("issue", ScrollbarAxis::Vertical)
            .name(self.id.clone())
            .flex_1()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(div().text_color(look.text_secondary).child(self.id.clone()))
                            .child(heading(&issue.title))
                            .child(pick("state", if linear { "State" } else { "Transition" }, "", choices, move_to))
                            .when(is_web(&issue.url), |header| {
                                header.child(
                                    Button::new("open")
                                        .variant(Variant::Ghost)
                                        .label(tr(if linear { "Open in Linear" } else { "Open in Jira" }, cx))
                                        .on_click(move |_, window, cx| data::open_link(&session, &url, window, cx)),
                                )
                            }),
                    )
                    .child(xs(div()).text_color(look.text_secondary).child(about))
                    .children(body("body", &self.session, &issue.body))
                    .child(div().id("comments").role(Role::List).aria_label(tr("Comments", cx)).flex().flex_col().gap(px(8.)).children(comments))
                    .when(!self.error.is_empty(), |page| page.child(alert("error", self.error.clone(), cx)))
                    .child(Textarea::new(&self.comment, tr("Comment", cx)).labelled())
                    .child(div().flex().gap(px(8.)).children(buttons)),
            )
            .into_any_element()
    }
}

/// The title of an open item, cut where it does not fit.
pub fn heading(title: &str) -> gpui_kit::Stateful<gpui_kit::Div> {
    div().id("title").role(Role::Heading).aria_level(2).aria_label(title.to_string()).min_w_0().flex_1().truncate().text_size(px(18.)).line_height(px(28.)).child(title.to_string())
}

/// The trackers the settings name.
pub fn trackers(settings: &ade_host::forge::ForgeSettings) -> Vec<Tracker> {
    let linear = settings.linear.iter().map(|linear| Tracker::Linear(linear.name.clone()));
    linear.chain(settings.jira.iter().map(|jira| Tracker::Jira(jira.site.clone()))).collect()
}
