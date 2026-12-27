//! The conversations an agent keeps by itself in a project, to go on with here (`provider-sessions.tsx`).

use std::rc::Rc;

use ade_host::providers::history::provider_sessions;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Entity, Role, SharedString, Window, div, px};
use serde::Deserialize;

use super::forms::picked_project;
use super::parts::{alert, failed, long_list, quiet, read, small, start, status, titled};
use crate::look::{look, text};
use crate::ui::data;
use crate::ui::kit::button::Variant;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::nav::{self, Go};
use crate::ui::settings::layout::follow;
use crate::{host, query};

#[derive(Clone, Debug, Deserialize)]
struct Native {
    id: String,
    title: String,
    updated: String,
    /// The thread that goes on with it here.
    thread: Option<String>,
    can_delete: bool,
}

impl Native {
    fn name(&self) -> &str {
        if self.title.is_empty() { &self.id } else { &self.title }
    }
}

/// What a press on a row asks for.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    List,
    Resume,
    Remove,
}

#[derive(Default)]
struct Listed {
    rows: Option<Rc<Vec<Native>>>,
    /// The row asked about before it is deleted.
    confirm: Option<String>,
    busy: bool,
    error: SharedString,
    lists: usize,
}

pub fn sessions(provider: &str, account: &str, project: Option<String>, window: &mut Window, cx: &mut App) -> AnyElement {
    let projects = data::projects(cx);
    follow(&projects, window, cx);
    let (cwd, pick) = picked_project(project, &projects, window, cx);
    let body = match (projects.error(cx).cloned(), cwd) {
        (Some(error), _) => vec![alert(error).into_any_element()],
        (None, None) => {
            let words = if projects.data(cx).is_none() { "Reading projects…" } else { "Add a project to see its sessions." };
            vec![text(div(), 400, 14., 20.).child(words).into_any_element()]
        }
        (None, Some(cwd)) => {
            let of = Of { provider: provider.into(), account: account.into(), cwd };
            let name = SharedString::from(format!("{provider}\n{account}\n{}", of.cwd));
            let list = window.with_id(name, |window| list(of, window, cx));
            pick.map(|pick| pick("Session project", false).into_any_element()).into_iter().chain([list]).collect()
        }
    };
    let title = "Native sessions";
    div()
        .id("native-sessions")
        .role(Role::Region)
        .aria_label(title)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(titled(text(div(), 600, 14., 20.), title, 4))
        .child(quiet("List sessions starts this agent in the selected project. Import a conversation to continue it here.", cx))
        .children(body)
        .into_any_element()
}

#[derive(Clone)]
struct Of {
    provider: String,
    account: String,
    cwd: String,
}

fn list(of: Of, window: &mut Window, cx: &mut App) -> AnyElement {
    let listed = window.use_keyed_state("listed", cx, |_, _| Listed::default());
    let Listed { rows, confirm, busy, error, lists } = listed.read(cx);
    let (rows, confirm, busy, error, lists) = (rows.clone(), confirm.clone(), *busy, error.clone(), *lists);
    let none = rows.as_ref().is_some_and(|rows| rows.is_empty()) && !busy;
    let ask = small("list", "List sessions", Variant::Secondary).disabled(busy).on_click(asks(&listed, &of, None, Ask::List));
    let rows = rows.unwrap_or_default();
    // Another reading starts at the top.
    let view = window.with_id(lists, |window| {
        long_list("native", Role::List, rows.len(), 56., 256., |at, _, cx| row(at, &rows[at], confirm.as_ref() == Some(&rows[at].id), busy, &listed, &of, cx), window, cx)
    });
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(start(ask))
        .children(busy.then(|| status("Reading sessions…")))
        .children((!error.is_empty()).then(|| failed(error, cx)))
        .children(none.then(|| status("No sessions in this project.")))
        .child(view)
        .into_any_element()
}

fn row(at: usize, native: &Native, confirm: bool, busy: bool, listed: &Entity<Listed>, of: &Of, cx: &App) -> AnyElement {
    let name = native.name().to_string();
    let go = |ask| asks(listed, of, Some(native.clone()), ask);
    let set = |confirm: Option<String>| {
        let listed = listed.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            listed.update(cx, |listed, cx| {
                listed.confirm = confirm.clone();
                cx.notify();
            })
        }
    };
    let danger = look(cx).danger;
    let buttons = if confirm {
        vec![
            small("cancel", "Cancel", Variant::Secondary).disabled(busy).on_click(set(None)),
            small("delete", "Permanently delete", Variant::Secondary).text_color(danger).disabled(busy).on_click(go(Ask::Remove)),
        ]
    } else {
        let resume = small("resume", if native.thread.is_some() { "Resume" } else { "Import and resume" }, Variant::Secondary).disabled(busy).on_click(go(Ask::Resume));
        let delete = (native.can_delete && native.thread.is_none())
            .then(|| small("ask", "Delete", Variant::Secondary).name(format!("Delete {name}")).disabled(busy).on_click(set(Some(native.id.clone()))));
        [Some(resume), delete].into_iter().flatten().collect()
    };
    let title = Tooltip::text(name.clone()).on(div().id(("title", at)).truncate().child(name));
    let about = text(div(), 400, 14., 20.).min_w_0().child(title).child(quiet(native.updated.clone(), cx).truncate());
    div().flex().h_full().items_center().justify_between().gap(px(8.)).child(about).child(div().flex().flex_none().gap(px(4.)).children(buttons)).into_any_element()
}

/// Asks the agent for its sessions, or what `ask` says of one of them.
fn asks(listed: &Entity<Listed>, of: &Of, native: Option<Native>, ask: Ask) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (listed, of) = (listed.clone(), of.clone());
    move |_, window, cx| {
        if listed.read(cx).busy {
            return;
        }
        if let Some(thread) = native.as_ref().and_then(|native| native.thread.clone()) {
            nav::go(Go::Session(thread), window, cx);
            return;
        }
        listed.update(cx, |listed, cx| {
            (listed.busy, listed.error, listed.confirm) = (true, SharedString::default(), None);
            cx.notify();
        });
        let Of { provider, account, cwd } = of.clone();
        let selection = native.as_ref().map(|native| native.id.clone());
        let wanted = selection.clone();
        let answer = host::call(
            move |app| async move {
                let rows = provider_sessions(app.state(), provider, account, cwd, selection, Some(ask == Ask::Remove)).await?;
                read::<Vec<Native>>(serde_json::to_value(rows).map_err(|error| error.to_string())?)
            },
            cx,
        );
        // The agent may answer after its page is gone: then no session opens over what is shown.
        let listed = listed.downgrade();
        window
            .spawn(cx, async move |cx| {
                let answer = answer.await;
                let _ = cx.update(|window, cx| {
                    let answer = answer.and_then(|rows| match ask {
                        Ask::Resume => rows.into_iter().find(|row| Some(&row.id) == wanted.as_ref()).and_then(|row| row.thread).map(Err).ok_or("The agent did not return this session.".to_string()),
                        _ => Ok(Ok(rows)),
                    });
                    if matches!(answer, Ok(Err(_))) {
                        query::invalidate(data::SESSIONS, cx);
                    }
                    let _ = listed.update(cx, |listed, cx| {
                        listed.busy = false;
                        match answer {
                            Ok(Ok(rows)) => (listed.rows, listed.lists) = (Some(Rc::new(rows)), listed.lists + usize::from(ask == Ask::List)),
                            Ok(Err(thread)) => window.defer(cx, move |window, cx| nav::go(Go::Session(thread), window, cx)),
                            Err(error) => listed.error = error.into(),
                        }
                        cx.notify();
                    });
                });
            })
            .detach();
    }
}
