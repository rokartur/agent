//! Signing in to an MCP server through the Agent CLI (`mcp-sign-in.tsx`): the button with its dialog, and the card a
//! thread shows when one of its servers waits for that.

use std::time::Duration;

use ade_host::tool_settings::mcp_login::mcp_oauth;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, Task, Window, div, px};
use serde::Deserialize;
use serde_json::{Value, json};

use super::parts::{alert, mask, read, small, summary, text_in, typed};
use crate::host;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::settings::forms::{Draft, Submit};
use crate::ui::settings::layout::follow;

const REQUESTS: &str = "mcp-sign-in-requests/";

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Status {
    shareable: bool,
    shared: bool,
    client_id: Option<String>,
    has_secret: bool,
    dismissed: bool,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Server {
    name: String,
    url: String,
}

impl Server {
    fn key(&self) -> String {
        format!("mcp-oauth/{}", json!([self.name, self.url]))
    }

    fn status(&self, cx: &mut App) -> Held<Status> {
        let input = self.input("read", json!({}));
        query::query(
            self.key(),
            move |app| {
                let input = input.clone();
                async move { read(mcp_oauth(app, input).await?) }
            },
            cx,
        )
    }

    fn input(&self, action: &str, more: Value) -> Value {
        let mut input = json!({ "action": action, "name": self.name, "url": self.url });
        if let (Some(input), Value::Object(more)) = (input.as_object_mut(), more) {
            input.extend(more);
        }
        input
    }
}

fn send(input: Value, cx: &App) -> Task<Result<Value, String>> {
    host::call(move |app| mcp_oauth(app, input), cx)
}

#[derive(Default)]
struct SignIn {
    /// The sign-in that waits for the browser.
    active: Option<String>,
    saving: bool,
    error: SharedString,
}

impl SignIn {
    fn cancel(&mut self, cx: &App) {
        if let Some(id) = self.active.take() {
            send(json!({ "action": "cancel", "id": id }), cx).detach();
        }
    }
}

fn reread(server: &Server, cx: &mut App) {
    query::invalidate(&server.key(), cx);
    query::invalidate("tool-settings", cx);
    query::invalidate(REQUESTS, cx);
}

fn start(server: &Server, state: &Entity<SignIn>, dialog: &Handle, window: &mut Window, cx: &mut App) {
    let id = crate::ui::random_hex();
    state.update(cx, |state, cx| {
        (state.active, state.error) = (Some(id.clone()), "".into());
        cx.notify();
    });
    let answer = send(server.input("start", json!({ "id": id })), cx);
    let (server, state, dialog) = (server.clone(), state.clone(), dialog.clone());
    window
        .spawn(cx, async move |cx| {
            let answer = answer.await;
            let _ = cx.update(|window, cx| {
                if answer.is_ok() {
                    reread(&server, cx);
                }
                // Another one may have begun meanwhile, or this one was cancelled.
                if state.read(cx).active.as_ref() != Some(&id) {
                    return;
                }
                state.update(cx, |state, cx| {
                    state.active = None;
                    if answer.is_err() {
                        state.error = "Sign-in failed. Check the client settings and Agent CLI version, then start again.".into();
                    }
                    cx.notify();
                });
                if answer.is_ok() {
                    dialog.close(window, cx);
                }
            });
        })
        .detach();
}

/// Sends one more thing of the form; `done` runs once it is kept.
fn update(server: &Server, input: Value, state: &Entity<SignIn>, done: impl FnOnce(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let finishes = input["action"] == "finish";
    state.update(cx, |state, cx| {
        (state.saving, state.error) = (true, "".into());
        cx.notify();
    });
    let (answer, server, state) = (send(input, cx), server.clone(), state.clone());
    window
        .spawn(cx, async move |cx| {
            let answer = answer.await;
            let _ = cx.update(|window, cx| {
                state.update(cx, |state, cx| {
                    state.saving = false;
                    if let Err(error) = &answer {
                        state.error = if finishes { "Check the redirect URL and try again.".into() } else { error.clone().into() };
                    }
                    cx.notify();
                });
                if answer.is_ok() {
                    if !finishes {
                        reread(&server, cx);
                    }
                    done(window, cx);
                }
            });
        })
        .detach();
}

/// "Sign in", or the settings of one that was dismissed.
pub fn sign_in(name: &str, url: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let server = Server { name: name.into(), url: url.into() };
    let held = server.status(cx);
    follow(&held, window, cx);
    let dismissed = held.data(cx).is_some_and(|status| status.dismissed);
    small("mcp sign in", if dismissed { "OAuth settings" } else { "Sign in" }, Variant::Ghost).on_click(move |_, window, cx| show(server.clone(), window, cx)).into_any_element()
}

fn show(server: Server, window: &mut Window, cx: &mut App) {
    let state = cx.new(|_| SignIn::default());
    let most = window.viewport_size().width * 0.96;
    let (title, ended) = (format!("Sign in to {}", server.name), state.clone());
    let head = title.clone();
    Dialog::new(move |dialog, window, cx| div().child(Header::new(dialog).title(head.clone()).description(server.url.clone())).child(body().child(content(&server, &state, dialog, window, cx))))
        .name(title)
        .w(px(544.))
        .max_w(most)
        .on_close(move |_, cx| ended.update(cx, |state, cx| state.cancel(cx)))
        .open(window, cx);
}

fn content(server: &Server, state: &Entity<SignIn>, dialog: &Handle, window: &mut Window, cx: &mut App) -> AnyElement {
    let held = server.status(cx);
    follow(&held, window, cx);
    let known = held.data(cx).cloned();
    let SignIn { active, saving, error } = state.read(cx);
    let (active, saving, error) = (active.clone(), *saving, error.clone());
    let mut parts = Vec::new();
    if !error.is_empty() {
        parts.push(alert(error).into_any_element());
    }
    match active {
        Some(id) => parts.push(window.with_id("waiting", |window| waiting(server, id, state, saving, window, cx))),
        None => {
            parts.push(div().child("Agent CLI opens the authorization page and keeps this login on this device. Sign in only if you trust this server.").into_any_element());
            let status = known.as_deref().cloned();
            parts.push(window.with_id("client", |window| client(server, status.clone().unwrap_or_default(), state, saving, window, cx)));
            let ready = status.is_some() && !saving;
            let dismissed = status.is_some_and(|status| status.dismissed);
            let (of, on, shown) = (server.clone(), state.clone(), dialog.clone());
            let begin = Button::new("start").label("Sign in").disabled(!ready).on_click(move |_, window, cx| start(&of, &on, &shown, window, cx));
            let (of, on, shown) = (server.clone(), state.clone(), dialog.clone());
            let hide = Button::new("dismiss").variant(Variant::Ghost).label(if dismissed { "Show sign-in" } else { "Dismiss sign-in" }).disabled(!ready).on_click(move |_, window, cx| {
                let shown = shown.clone();
                update(&of, of.input("dismiss", json!({ "dismissed": !dismissed })), &on, move |window, cx| shown.close(window, cx), window, cx);
            });
            parts.push(div().flex().flex_wrap().gap(px(8.)).child(begin).child(hide).into_any_element());
        }
    }
    let close = dialog.clone();
    parts.push(Button::new("cancel").variant(Variant::Ghost).label("Cancel").w_full().on_click(move |_, window, cx| close.close(window, cx)).into_any_element());
    text(div(), 400, 14., 20.).flex().flex_col().gap(px(12.)).children(parts).into_any_element()
}

fn waiting(server: &Server, id: String, state: &Entity<SignIn>, saving: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let redirect = Draft::of("redirect", "", "http://127.0.0.1:…/callback?…", window, cx);
    mask(&redirect, window, cx);
    let able = !saving && !typed(&redirect, cx).is_empty();
    let submit: Submit = {
        let (server, state, redirect) = (server.clone(), state.clone(), redirect.clone());
        std::rc::Rc::new(move |typed, window, cx| {
            update(&server, server.input("finish", json!({ "id": id, "redirect": typed.trim() })), &state, |_, _| {}, window, cx);
            Draft::clear(&redirect, window, cx);
        })
    };
    Draft::on_submit(&redirect, able.then(|| submit.clone()), cx);
    let input = redirect.read(cx).input.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().child("Finish sign-in in your browser. If the browser cannot return to this device, paste its full loopback redirect URL here."))
        .child(Input::new(&input, "Redirect URL").labelled())
        .child(Button::new("finish").label("Finish sign-in").w_full().disabled(!able).on_click(move |_, window, cx| submit(text_in(&redirect, cx), window, cx)))
        .into_any_element()
}

fn client(server: &Server, status: Status, state: &Entity<SignIn>, saving: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let (head, open) = summary("client", "OAuth client", window, cx);
    let id = Draft::of("client id", status.client_id.as_deref().unwrap_or_default(), "", window, cx);
    let variable = Draft::of("client secret", "", "MCP_CLIENT_SECRET", window, cx);
    let body = open.then(|| {
        let share = status.shareable.then(|| {
            let (of, on, own, shared) = (server.clone(), state.clone(), status.client_id.clone(), status.shared);
            let button = Button::new("share").label(if shared { "Stop sharing with Claude and Codex" } else { "Share with Claude and Codex" }).w_full().disabled(saving);
            let button = button.on_click(move |_, window, cx| update(&of, of.input("share", json!({ "clientId": own, "enabled": !shared })), &on, |_, _| {}, window, cx));
            let words = "Share this public client ID and server URL with new local Claude Code and Codex sessions in trusted projects. Each agent handles its own sign-in.";
            [div().child(words).into_any_element(), button.into_any_element()]
        });
        let (of, on, from, secret) = (server.clone(), state.clone(), id.clone(), variable.clone());
        let save = Button::new("configure").label("Save OAuth client").w_full().disabled(saving).on_click(move |_, window, cx| {
            let (input, secret) = (of.input("configure", json!({ "clientId": text_in(&from, cx), "variable": text_in(&secret, cx) })), secret.clone());
            update(&of, input, &on, move |window, cx| Draft::clear(&secret, window, cx), window, cx);
        });
        div()
            .mt(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(Input::new(&id.read(cx).input.clone(), "Client ID").labelled())
            .child(Input::new(&variable.read(cx).input.clone(), "Client secret environment variable").labelled())
            .child(div().child("Enter the variable name only. Agent CLI reads it when you sign in. Clear both fields to use automatic registration."))
            .children(share.into_iter().flatten())
            .children(status.has_secret.then(|| div().child("Saving replaces the configured secret. Leaving the variable blank removes it.")))
            .child(save)
    });
    div().child(head).children(body).into_any_element()
}

/// The first MCP server of `session` that waits for a sign-in, over its message field.
pub fn card(session: &str, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let id = session.to_string();
    let held = query::query(
        format!("{REQUESTS}{session}"),
        move |app| {
            let input = json!({ "action": "requests", "id": id });
            async move { read::<Vec<Server>>(mcp_oauth(app, input).await?) }
        },
        cx,
    )
    .fresh_for(Duration::from_secs(15), cx);
    follow(&held, window, cx);
    let server = held.data(cx)?.first()?.clone();
    let (border, ground, muted) = (look(cx).border, look(cx).surface, look(cx).text_muted);
    let button = window.with_id(SharedString::from(server.key()), |window| sign_in(&server.name, &server.url, window, cx));
    let words = div()
        .min_w_0()
        .flex_1()
        .child(text(div(), 700, 14., 20.).child(format!("{} needs a login", server.name)))
        .child(text(div(), 400, 12., 16.).truncate().text_color(muted).child(server.url))
        .child(text(div(), 400, 12., 16.).child("Sign in to use these tools, then reconnect the agent."));
    let card = div()
        .id("MCP sign-in")
        .role(Role::Region)
        .aria_label("MCP sign-in")
        .mx_auto()
        .flex()
        .w_full()
        .max_w(px(768.))
        .items_center()
        .gap(px(12.))
        .rounded(radius::XL)
        .border_1()
        .border_color(border)
        .bg(ground)
        .p(px(12.))
        .child(words)
        .child(button);
    Some(card.into_any_element())
}
