//! The prompts of earlier sessions, of `/history` (`session-history.tsx`): the field finds, Tab changes where, and a row
//! puts its prompt into the message.

use std::rc::Rc;
use std::time::Duration;

use ade_host::ipc::{SessionChoice, SessionReply};
use gpui_kit::component::input as field;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Focusable as _, Render, Role, SharedString, Subscription, Task, Window, div, px};

use super::parts::{Desk, GROUPS, NextGroup, PreviousGroup, Rows, alert, bind_groups, copy, inner, small};
use super::{Page, WIDTH};
use crate::look::{look, radius, text};
use crate::ui::keys;
use crate::ui::kit::button::Variant;
use crate::ui::kit::search_field::SearchField;
use crate::ui::kit::tooltip::tip;
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::thread::controls::plain_button;
use crate::ui::thread::prose::readable;

const TYPED: Duration = Duration::from_millis(160);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Global,
    Project,
    Session,
}

const SCOPES: [(Scope, &str, &str); 3] = [(Scope::Global, "Global", "global"), (Scope::Project, "Project", "project"), (Scope::Session, "Session", "session")];

#[derive(Clone, Debug, PartialEq)]
struct Search {
    scope: Scope,
    query: String,
    page: u64,
}

/// Whether an answer is a page of the history. Older hosts and plugins go on with the plain list of choices.
pub fn is_page(reply: &SessionReply) -> bool {
    let named = |(_, label, name): &(Scope, &str, &str)| {
        let command = format!("/history {name}");
        reply.choices.iter().any(|choice| choice.label == *label && choice.command.strip_prefix(&command).is_some_and(|rest| rest.is_empty() || rest.starts_with(' ')))
    };
    reply.panel.is_none() && SCOPES.iter().all(named)
}

/// The search a command asks for: `/history [page <n>] [<scope>] <query>`.
fn search(command: &str) -> Search {
    let mut rest = command.strip_prefix("/history").unwrap_or_default();
    let word = |rest: &str| {
        let rest = rest.strip_prefix(' ')?;
        let (word, after) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
        Some((word.to_string(), after.to_string()))
    };
    let mut page = 0;
    let owned;
    if let Some((_, after)) = word(rest).filter(|(name, _)| name == "page")
        && let Some((number, after)) = word(&after)
        && let Ok(number) = number.parse()
    {
        (page, owned) = (number, after);
        rest = &owned;
    }
    let mut scope = Scope::Global;
    let after_scope;
    if let Some((name, after)) = word(rest)
        && let Some((named, ..)) = SCOPES.iter().find(|(.., known)| name.eq_ignore_ascii_case(known))
    {
        (scope, after_scope) = (*named, after);
        rest = &after_scope;
    }
    Search { scope, page, query: rest.strip_prefix(' ').unwrap_or(rest).to_string() }
}

/// Always names the scope: a query that begins with "insert" or "page" is what is looked for.
fn command(search: &Search) -> String {
    let scope = SCOPES.iter().find(|(scope, ..)| *scope == search.scope).map_or("global", |(.., name)| name);
    let page = if search.page > 0 { format!("page {} ", search.page) } else { String::new() };
    format!("/history {page}{scope} {}", search.query.trim()).trim_end().to_string()
}

fn inserts(reply: &SessionReply) -> Vec<SessionChoice> {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let insert = |command: &str| command.strip_prefix("/history insert ").and_then(|rest| rest.split_once(' ')).is_some_and(|(ticket, slot)| number(ticket) && number(slot));
    reply.choices.iter().filter(|choice| insert(&choice.command)).cloned().collect()
}

pub struct History {
    desk: Desk,
    search: Search,
    query: Entity<InputState>,
    /// None while it is looked for.
    reply: Option<Rc<SessionReply>>,
    shown: Vec<SessionChoice>,
    active: usize,
    rows: Rows,
    failed: Option<SharedString>,
    copied: bool,
    /// Searches run one after another: each takes the place of the agent's ticket for a choice, and only the last one's
    /// answer shows.
    asked: usize,
    running: bool,
    wait: Option<Task<()>>,
    _heard: Subscription,
}

impl History {
    pub fn new(desk: Desk, asked: &str, reply: Rc<SessionReply>, window: &mut Window, cx: &mut Context<History>) -> History {
        bind_groups(cx);
        let search = search(asked.trim());
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search past prompts").default_value(search.query.clone()));
        let heard = cx.subscribe_in(&query, window, |this, query, event: &InputEvent, window, cx| {
            let value = query.read(cx).value().to_string();
            if matches!(event, InputEvent::Change) && value != this.search.query {
                let target = Search { query: value, page: 0, scope: this.search.scope };
                this.change(target, true, window, cx);
            }
        });
        let shown = inserts(&reply);
        History { desk, search, query, rows: Rows::new(shown.len(), cx), shown, reply: Some(reply), active: 0, failed: None, copied: false, asked: 0, running: false, wait: None, _heard: heard }
    }

    fn change(&mut self, target: Search, typed: bool, window: &mut Window, cx: &mut Context<History>) {
        if self.desk.pending(cx) {
            return;
        }
        (self.search, self.active, self.copied, self.reply, self.failed) = (target, 0, false, None, None);
        self.shown.clear();
        self.rows.reset(0, cx);
        self.asked += 1;
        // What is typed changes the field that has the focus; as Escape empties it, the dialog closes and gives the focus back.
        if !typed {
            self.query.focus_handle(cx).focus(window, cx);
        }
        self.wait = Some(cx.spawn(async move |this, cx| {
            if typed {
                cx.background_executor().timer(TYPED).await;
            }
            let _ = this.update(cx, |this, cx| this.look(cx));
        }));
        cx.notify();
    }

    fn look(&mut self, cx: &mut Context<History>) {
        self.wait = None;
        // The one that runs starts the newest search once it is answered.
        if std::mem::replace(&mut self.running, true) {
            return;
        }
        let (number, asked) = (self.asked, self.desk.ask(command(&self.search), cx));
        cx.spawn(async move |this, cx| {
            let answer = asked.await.and_then(|reply| if is_page(&reply) { Ok(reply) } else { Err("The history format changed. Reopen /history to try again.".into()) });
            let _ = this.update(cx, |this, cx| {
                this.running = false;
                if this.asked != number {
                    if this.wait.is_none() {
                        this.look(cx);
                    }
                    return;
                }
                match answer {
                    Ok(reply) => {
                        this.shown = inserts(&reply);
                        this.reply = Some(Rc::new(reply));
                        this.rows.reset(this.shown.len(), cx);
                    }
                    Err(error) => this.failed = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn turn(&mut self, back: bool, window: &mut Window, cx: &mut Context<History>) {
        let at = SCOPES.iter().position(|(scope, ..)| *scope == self.search.scope).unwrap_or(0);
        let (scope, ..) = SCOPES[(at + if back { 2 } else { 1 }) % 3];
        self.change(Search { scope, page: 0, ..self.search.clone() }, false, window, cx);
    }

    fn walk(&mut self, up: bool, cx: &mut Context<History>) {
        if self.shown.is_empty() || self.desk.pending(cx) {
            return;
        }
        self.active = if up { self.active.saturating_sub(1) } else { (self.active + 1).min(self.shown.len() - 1) };
        self.rows.redraw();
        self.rows.list.scroll_to_reveal_item(self.active);
        cx.notify();
    }

    fn page(&self, page: Option<u64>) -> Option<Search> {
        let target = Search { page: page?, ..self.search.clone() };
        let wanted = command(&target);
        self.reply.as_ref()?.choices.iter().any(|choice| choice.command == wanted).then_some(target)
    }

    fn draw(&self, at: usize, pending: bool, window: &Window, cx: &mut Context<History>) -> AnyElement {
        let (Some(choice), Some(focus)) = (self.shown.get(at), self.rows.handle(at)) else { return div().into_any_element() };
        let lit = look(cx).surface_muted;
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let (label, command) = (SharedString::from(choice.label.clone()), choice.command.clone());
        let row = plain_button(("prompt", at), label.clone())
            .track_focus(&focus)
            .disabled(pending)
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(px(40.))
            .rounded(radius::MD)
            .px(px(8.))
            .cursor_pointer()
            .hover(move |row| row.bg(lit))
            .when(at == self.active, |row| row.bg(lit))
            .on_click(cx.listener(move |this, _, window, cx| this.desk.run(command.clone(), window, cx)))
            .child(div().min_w_0().truncate().child(label.clone()))
            .children(ring);
        div().id(("item", at)).role(Role::ListItem).child(tip(row, label)).into_any_element()
    }
}

impl Page for History {
    fn title(&self) -> SharedString {
        "/history".into()
    }

    fn first(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.query.focus_handle(cx))
    }
}

impl Render for History {
    fn render(&mut self, window: &mut Window, cx: &mut Context<History>) -> impl IntoElement {
        if let Some(at) = self.rows.at(window) {
            self.active = at;
        }
        let (pending, secondary, high) = (self.desk.pending(cx), look(cx).text_secondary, window.viewport_size().height);
        let scopes: Vec<_> = SCOPES
            .iter()
            .enumerate()
            .map(|(at, (scope, label, _))| {
                let chosen = *scope == self.search.scope;
                small(
                    ("scope", at),
                    if chosen { Variant::Secondary } else { Variant::Ghost },
                    *label,
                    pending,
                    cx.listener(move |this, _, window, cx| {
                        let target = Search { scope: SCOPES[at].0, page: 0, ..this.search.clone() };
                        this.change(target, false, window, cx);
                    }),
                )
            })
            .collect();
        let says = match (&self.reply, &self.failed) {
            (Some(reply), _) => SharedString::from(reply.text.clone()),
            (None, None) => "Searching…".into(),
            (None, Some(_)) => SharedString::default(),
        };
        let draw = cx.processor(move |this: &mut History, at: usize, window, cx| this.draw(at, pending, window, cx));
        let turn = |id: &'static str, label: &'static str, target: Option<Search>, cx: &mut Context<History>| {
            target.map(|target| small(id, Variant::Secondary, label, pending, cx.listener(move |this, _, window, cx| this.change(target.clone(), false, window, cx))))
        };
        let (previous, next) = (self.page(self.search.page.checked_sub(1)), self.page(Some(self.search.page + 1)));
        let (previous, next) = (turn("previous", "Previous page", previous, cx), turn("next", "Next page", next, cx));
        let retry = self.failed.as_ref().map(|_| Search::clone(&self.search));
        let retry = retry.map(|target| small("retry", Variant::Secondary, "Retry search", false, cx.listener(move |this, _, window, cx| this.change(target.clone(), false, window, cx))));
        let problem = self.failed.clone().unwrap_or_else(|| self.desk.error(cx));
        let copies = small(
            "copy",
            Variant::Secondary,
            if self.copied { "Copied" } else { "Copy" },
            self.reply.is_none() || pending,
            cx.listener(|this, _, _, cx| {
                if let Some(reply) = &this.reply {
                    copy(reply.copy.clone().unwrap_or_else(|| reply.text.clone()), cx);
                    this.copied = true;
                    cx.notify();
                }
            }),
        );
        let done = small("done", Variant::Primary, "Done", false, cx.listener(|this, _, window, cx| this.desk.close(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_h(high * 0.72)
            .child(div().id("scopes").role(Role::Group).aria_label("History scope").flex().items_center().gap(px(4.)).children(scopes))
            .child(
                div()
                    .key_context(GROUPS)
                    .on_action(cx.listener(|this, _: &NextGroup, window, cx| this.turn(false, window, cx)))
                    .on_action(cx.listener(|this, _: &PreviousGroup, window, cx| this.turn(true, window, cx)))
                    .capture_action(cx.listener(|this, _: &field::MoveUp, _, cx| {
                        cx.stop_propagation();
                        this.walk(true, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &field::MoveDown, _, cx| {
                        cx.stop_propagation();
                        this.walk(false, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &field::Enter, window, cx| {
                        cx.stop_propagation();
                        if let Some(choice) = this.shown.get(this.active).filter(|_| !keys::held(cx) && !this.desk.pending(cx)) {
                            this.desk.run(choice.command.clone(), window, cx);
                        }
                    }))
                    .child(SearchField::new(&self.query, "Filter choices")),
            )
            .child(text(div(), 400, 12., 16.).id("found").data("tag", "pre").role(Role::Status).min_h(px(16.)).text_color(secondary).child(readable("found-text", says)))
            .child(self.rows.draw("prompts", "Choices", 40., high * 0.41, inner(WIDTH, window), draw))
            .children(alert(problem, cx))
            .child(div().flex().flex_wrap().items_center().gap(px(8.)).children(previous).children(next).children(retry).child(div().flex_1()).child(copies).child(done))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_command_is_read_and_written_the_same() {
        let of = |scope: Scope, query: &str, page: u64| Search { scope, query: query.into(), page };
        assert_eq!(search("/history"), of(Scope::Global, "", 0));
        assert_eq!(search("/history fix the test"), of(Scope::Global, "fix the test", 0));
        assert_eq!(search("/history page 2 Project fix"), of(Scope::Project, "fix", 2));
        assert_eq!(search("/history page two"), of(Scope::Global, "page two", 0));
        assert_eq!(search("/history session"), of(Scope::Session, "", 0));
        assert_eq!(command(&of(Scope::Global, " page 2 ", 0)), "/history global page 2");
        assert_eq!(command(&of(Scope::Session, "", 3)), "/history page 3 session");
    }

    #[test]
    fn a_page_offers_all_three_scopes() {
        let reply = |labels: &[&str]| -> SessionReply {
            let mut choices: Vec<_> = labels.iter().map(|label| json!({"label": label, "command": format!("/history {} fix", label.to_lowercase())})).collect();
            choices.push(json!({"label": "fix it", "command": "/history insert 4 0"}));
            serde_json::from_value(json!({"text": "", "choices": choices})).unwrap()
        };
        assert!(is_page(&reply(&["Global", "Project", "Session"])));
        assert!(!is_page(&reply(&["Global", "Project"])));
        assert_eq!(inserts(&reply(&["Global"])).len(), 1);
    }
}
