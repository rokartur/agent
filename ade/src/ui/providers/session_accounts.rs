//! `/account` of a session: the accounts its agent has, to pick one, put them in order and read their usage again
//! (`session-accounts.tsx`).

use std::collections::HashMap;
use std::rc::Rc;

use ade_host::ipc::{SessionAction, SessionReply, session_action};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, FocusHandle, Role, ScrollHandle, SharedString, Window, div, px};

use super::model::{CliAccount, cli_accounts};
use super::parts::{keys, plain, status};
use crate::host;
use crate::look::{look, radius, text};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::settings::forms::Draft;

/// What became of the command that `run` was given, kept by whoever runs it.
#[derive(Default)]
pub struct Ran {
    pub pending: bool,
    pub error: SharedString,
}

type Labels = Rc<dyn Fn(&App) -> HashMap<String, String>>;
type Run = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub struct SessionAccounts {
    pub session: String,
    pub reply: Rc<SessionReply>,
    /// What stands after an account's line, by its command; what plugins name there changes while the dialog is open.
    pub labels: Labels,
    pub ran: Entity<Ran>,
    /// Picks an account with its command.
    pub run: Run,
}

#[derive(Default)]
struct Shown {
    reply: Option<Rc<SessionReply>>,
    index: usize,
    query: String,
    busy: bool,
    status: SharedString,
    failure: SharedString,
    rows: Vec<FocusHandle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Up,
    Down,
    Refresh,
}

fn rows(reply: &SessionReply, labels: &HashMap<String, String>, query: &str) -> Vec<CliAccount> {
    let query = query.to_lowercase();
    let named = |account: &CliAccount| format!("{} {} {}", account.provider, account.name, labels.get(&account.command).map(String::as_str).unwrap_or_default());
    cli_accounts(reply).into_iter().filter(|account| named(account).to_lowercase().contains(&query)).collect()
}

impl SessionAccounts {
    pub fn open(self, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Handle {
        let most = window.viewport_size().width * 0.94;
        let first = cx.focus_handle();
        let shown = cx.new(|_| Shown { rows: vec![first.clone()], ..Shown::default() });
        let this = Rc::new(self);
        Dialog::new(move |dialog, window, cx| {
            let words = "Enter selects for this session. Shift+↑ and Shift+↓ change priority. Tab refreshes usage.";
            div().child(Header::new(dialog).title("/account").description(words)).child(body().child(draw(&this, &shown, window, cx)))
        })
        .name("/account")
        .w(px(576.))
        .max_w(most)
        .initial_focus(Initial::This(first))
        .on_close(closed)
        .open(window, cx)
    }

    fn change(self: &Rc<Self>, row: &CliAccount, change: Change, shown: &Entity<Shown>, window: &mut Window, cx: &mut App) {
        if shown.read(cx).busy || self.ran.read(cx).pending {
            return;
        }
        shown.update(cx, |shown, cx| {
            (shown.busy, shown.status, shown.failure) = (true, "".into(), "".into());
            cx.notify();
        });
        let (id, of) = (self.session.clone(), serde_json::json!([row.provider, row.name]));
        let answer = host::call(
            move |app| async move {
                let command = match change {
                    Change::Up => format!("/account --up {of}"),
                    Change::Down => format!("/account --down {of}"),
                    Change::Refresh => {
                        session_action(app.clone(), id.clone(), SessionAction::Command, "/account --refresh".into()).await?;
                        "/account".into()
                    }
                };
                session_action(app, id, SessionAction::Command, command).await
            },
            cx,
        );
        let (this, shown, command) = (self.clone(), shown.clone(), row.command.clone());
        window
            .spawn(cx, async move |cx| {
                let answer = answer.await;
                let _ = cx.update(|window, cx| {
                    let labels = (this.labels)(cx);
                    let handle = shown.update(cx, |shown, cx| {
                        shown.busy = false;
                        cx.notify();
                        match answer {
                            Ok(reply) => {
                                shown.index = rows(&reply, &labels, &shown.query).iter().position(|row| row.command == command).unwrap_or(0);
                                shown.reply = Some(Rc::new(reply));
                                shown.status = if change == Change::Refresh { "Account usage refreshed.".into() } else { "Account priority saved.".into() };
                                shown.rows.get(shown.index).cloned()
                            }
                            Err(error) => {
                                shown.failure = error.into();
                                None
                            }
                        }
                    });
                    if let Some(handle) = handle {
                        handle.focus(window, cx);
                    }
                });
            })
            .detach();
    }
}

fn draw(this: &Rc<SessionAccounts>, shown: &Entity<Shown>, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let filter = Draft::of("filter", "", "Filter accounts", window, cx);
    let query = Draft::text(&filter, cx);
    let reply = shown.read(cx).reply.clone().unwrap_or_else(|| this.reply.clone());
    let labels = (this.labels)(cx);
    let visible = rows(&reply, &labels, &query);
    shown.update(cx, |shown, cx| {
        if shown.query != query {
            (shown.query, shown.index) = (query, 0);
        }
        while shown.rows.len() < visible.len() {
            shown.rows.push(cx.focus_handle());
        }
        shown.index = shown.index.min(visible.len().saturating_sub(1));
    });
    let Shown { index, busy, status: said, failure, rows: handles, .. } = shown.read(cx);
    let (index, busy, said, failure, handles) = (*index, *busy, said.clone(), failure.clone(), handles.clone());
    let Ran { pending, error } = this.ran.read(cx);
    let (pending, error) = (*pending, error.clone());
    let root = window.use_keyed_state("root", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let scroll = window.use_keyed_state("scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
    let (over, back) = (look(cx).foreground, look(cx).surface_muted);
    let list = visible.iter().enumerate().map(|(at, account)| {
        let line = reply.choices.iter().find(|choice| choice.command == account.command).map(|choice| choice.label.as_str()).unwrap_or_default();
        let words = format!("{line} {}", labels.get(&account.command).map(String::as_str).unwrap_or_default());
        let handle = &handles[at];
        // The one the keyboard stands on is the row the keys mean.
        if handle.is_focused(window) && at != index {
            shown.update(cx, |shown, cx| {
                shown.index = at;
                cx.notify();
            });
        }
        let (this, command) = (this.clone(), account.command.clone());
        let marked = handle.is_focused(window) && window.last_input_was_keyboard();
        div()
            .id(at)
            .role(Role::Button)
            .aria_label(words.trim().to_string())
            .track_focus(&handle.clone().tab_stop(at == index))
            .w_full()
            .flex_none()
            .rounded(radius::MD)
            .p(px(8.))
            .cursor_pointer()
            .text_color(over)
            .hover(move |style| style.bg(back))
            .when(marked, |row| row.bg(back))
            .on_click(move |_, window, cx| {
                if !busy && !pending {
                    (this.run)(&command, window, cx);
                }
            })
            .child(words)
    });
    let list = list.collect::<Vec<_>>();
    let none = list.is_empty().then(|| div().child("No matching accounts."));
    let (rows, this, shown, place) = (visible, this.clone(), shown.clone(), scroll.clone());
    let pressed = move |key: &gpui_kit::Keystroke, window: &mut Window, cx: &mut App| {
        let held = key.modifiers;
        let known = ["up", "down", "tab", "enter"].contains(&key.key.as_str()) && !(key.key == "tab" && held.shift);
        if held.platform || held.control || held.alt || !known {
            return false;
        }
        let Some(row) = rows.get(index).filter(|_| !pending && !busy) else { return true };
        match key.key.as_str() {
            "enter" => (this.run)(&row.command, window, cx),
            "tab" => this.change(row, Change::Refresh, &shown, window, cx),
            "up" if held.shift => this.change(row, Change::Up, &shown, window, cx),
            "down" if held.shift => this.change(row, Change::Down, &shown, window, cx),
            way => {
                let to = if way == "up" { index.saturating_sub(1) } else { (index + 1).min(rows.len() - 1) };
                let handle = shown.update(cx, |shown, cx| {
                    shown.index = to;
                    cx.notify();
                    shown.rows[to].clone()
                });
                place.scroll_to_item(to);
                handle.focus(window, cx);
            }
        }
        true
    };
    keys(&root, pressed, window, cx);
    let said = if busy { "Updating accounts…".into() } else { said };
    let failed = [failure, error].into_iter().find(|words| !words.is_empty());
    text(div(), 400, 14., 20.)
        .track_focus(&root)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(plain(&filter.read(cx).input.clone(), "Filter accounts", cx).search())
        .child(ScrollArea::plain("accounts", ScrollbarAxis::Vertical).track_scroll(&scroll).max_h(window.viewport_size().height * 0.42).children(list).children(none))
        .child(status(said))
        .children(failed.map(|words| div().id("failed").role(Role::Alert).aria_label(words.clone()).child(words)))
}

#[cfg(test)]
mod tests {
    use ade_host::ipc::SessionChoice;

    use super::*;

    #[test]
    fn the_filter_reads_the_provider_the_name_and_what_stands_after_them() {
        let choice = |command: &str| SessionChoice { label: String::new(), command: command.into(), remove: None };
        let reply = SessionReply { choices: vec![choice(r#"/account ["anthropic","max"]"#), choice(r#"/account ["openai","work"]"#), choice("/account --refresh")], ..SessionReply::default() };
        let labels = HashMap::from([(r#"/account ["openai","work"]"#.to_string(), "Spare".to_string())]);
        let found = |query: &str| rows(&reply, &labels, query).into_iter().map(|row| row.name).collect::<Vec<_>>();
        assert_eq!(found(""), ["max", "work"]);
        assert_eq!(found("SPARE"), ["work"]);
        assert_eq!(found("anthropic m"), ["max"]);
        assert!(found("none").is_empty());
    }
}
