//! The dialogs `/login`, `/logout` and `/usagefleet`: the accounts the Agent CLI keeps on this device
//! (`device-accounts.tsx`).

use std::rc::Rc;

use ade_host::ipc::{SessionAction, session_action};
use ade_host::providers::{AuthAction, provider_auth_command};
use ade_host::tool_settings::DeviceAccountEdit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, FocusHandle, Focusable as _, Role, SharedString, Window, div, px};

use super::Account as Mode;
use super::accounts::{Account, Accounts, Login, change};
use super::parts::{keys, mask, status, typed};
use crate::host;
use crate::look::{look, text};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::settings::forms::Draft;
use crate::ui::terminal::sign_in;

#[derive(Clone, Default)]
enum Step {
    #[default]
    Choose,
    Login(Login),
    Token(Account),
    Done(String),
}

struct Device {
    mode: Mode,
    session: Option<String>,
    view: Option<Accounts>,
    step: Step,
    busy: bool,
    error: SharedString,
    /// The form asked about replacing the account it names, as it stood then.
    replace: Option<String>,
    /// The step the focus was put in last.
    entered: &'static str,
    /// The terminal took this dialog's place, which stands again after it.
    away: bool,
}

/// `closed` runs once the dialog is gone. `session` takes the accounts over as they are kept.
pub fn open(mode: Mode, session: Option<String>, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let device = cx.new(|_| Device { mode, session, view: None, step: Step::Choose, busy: false, error: "".into(), replace: None, entered: "", away: false });
    let read = change(None, cx);
    let reader = device.downgrade();
    cx.spawn(async move |cx| {
        let answer = read.await;
        let _ = reader.update(cx, |device, cx| {
            match answer {
                Ok(view) => device.view = Some(view),
                Err(error) => device.error = error.into(),
            }
            cx.notify();
        });
    })
    .detach();
    show(device, Rc::new(closed), window, cx);
}

type Closed = Rc<dyn Fn(&mut Window, &mut App)>;

fn show(device: Entity<Device>, closed: Closed, window: &mut Window, cx: &mut App) {
    let most = window.viewport_size().width * 0.94;
    let (asked, gone, left) = (device.clone(), device.clone(), closed.clone());
    let title = match device.read(cx).mode {
        Mode::Login => "/login",
        Mode::Logout => "/logout",
        Mode::UsageFleet => "/usagefleet",
    };
    Dialog::new(move |dialog, window, cx| {
        let close = dialog.clone();
        let close: Closed = Rc::new(move |window, cx| close.close(window, cx));
        let content = draw(&device, close, closed.clone(), window, cx);
        div().child(Header::new(dialog).title(title).description("Agent CLI accounts on this device")).child(body().child(content))
    })
    .name(title)
    .w(px(576.))
    .max_w(most)
    .on_ask(move |_, _, cx| !asked.read(cx).busy)
    .on_close(move |window, cx| {
        if !gone.read(cx).away {
            left(window, cx);
        }
    })
    .open(window, cx);
}

/// Lets the session read the accounts again.
async fn sync(device: &Entity<Device>, cx: &mut gpui_kit::AsyncApp) {
    let asked = device.update(cx, |device, cx| device.session.clone().map(|id| host::call(|app| session_action(app, id, SessionAction::Command, "/account --sync".into()), cx)));
    if let Some(asked) = asked
        && asked.await.is_err()
    {
        device.update(cx, |device, _| device.error = "The session could not reload accounts. Reopen the session to use the changes.".into());
    }
}

fn submit(device: &Entity<Device>, edit: DeviceAccountEdit, message: String, cx: &mut App) {
    if device.read(cx).busy {
        return;
    }
    device.update(cx, |device, cx| {
        (device.busy, device.error) = (true, "".into());
        cx.notify();
    });
    let (saved, device) = (change(Some(edit), cx), device.clone());
    cx.spawn(async move |cx| {
        match saved.await {
            Ok(_) => {
                device.update(cx, |device, cx| {
                    device.step = Step::Done(message);
                    cx.notify();
                });
                sync(&device, cx).await;
            }
            Err(error) => device.update(cx, |device, _| device.error = error.into()),
        }
        device.update(cx, |device, cx| {
            device.busy = false;
            cx.notify();
        });
    })
    .detach();
}

/// The CLI's own sign-in in a terminal, which stands in this dialog's place.
fn other(device: &Entity<Device>, close: Closed, closed: Closed, window: &mut Window, cx: &mut App) {
    let command = host::blocking(|app| provider_auth_command(app.state(), app.state(), app.state(), "agent-serve".into(), String::new(), AuthAction::Login, None), cx);
    let device = device.clone();
    window
        .spawn(cx, async move |cx| {
            let command = command.await;
            let _ = cx.update(|window, cx| match command {
                Ok(command) => {
                    device.update(cx, |device, _| device.away = true);
                    close(window, cx);
                    let ended = move |_: bool, window: &mut Window, cx: &mut App| {
                        device.update(cx, |device, _| {
                            (device.away, device.entered) = (false, "");
                            device.step = Step::Done("Sign-in closed. Check saved accounts with /account.".into());
                        });
                        show(device.clone(), closed.clone(), window, cx);
                        let device = device.clone();
                        cx.spawn(async move |cx| {
                            sync(&device, cx).await;
                            device.update(cx, |_, cx| cx.notify());
                        })
                        .detach();
                    };
                    sign_in(command, ended, window, cx);
                }
                Err(error) => device.update(cx, |device, cx| {
                    device.error = error.into();
                    cx.notify();
                }),
            });
        })
        .detach();
}

/// The place an arrow leads to among the buttons to choose from.
fn beside(key: &str, at: usize, count: usize) -> Option<usize> {
    match key {
        "up" => Some(at.saturating_sub(1)),
        "down" => Some((at + 1).min(count.saturating_sub(1))),
        _ => None,
    }
}

fn draw(device: &Entity<Device>, close: Closed, closed: Closed, window: &mut Window, cx: &mut App) -> AnyElement {
    let Device { mode, view, step, busy, error, .. } = device.read(cx);
    let (mode, view, step, busy, error) = (*mode, view.clone(), step.clone(), *busy, error.clone());
    // One handle for each button of the step, and one more: an account may have come meanwhile.
    let focus = window.use_keyed_state("buttons", cx, |_, _| Vec::<FocusHandle>::new());
    let root = window.use_keyed_state("root", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let button = |at: usize, cx: &mut App| {
        focus.update(cx, |focus, cx| {
            while focus.len() <= at {
                focus.push(cx.focus_handle());
            }
            focus[at].clone()
        })
    };
    let mut first = None;
    let mut choices = 0;
    let (stage, content): (&'static str, Vec<AnyElement>) = match (&step, view) {
        (Step::Done(result), _) => {
            let handle = button(0, cx);
            first = Some(handle.clone());
            let done = Button::new("done").label("Done").w_full().disabled(busy).track_focus(&handle).on_click(move |_, window, cx| close(window, cx));
            (if busy { "syncing" } else { "done" }, vec![status(result.clone()).into_any_element(), done.into_any_element()])
        }
        (_, None) => ("reading", error.is_empty().then(|| status("Reading accounts…").into_any_element()).into_iter().collect()),
        (Step::Login(login), Some(view)) => {
            let (form, handle) = window.with_id("login", |window| login_form(device, login, &view, busy, window, cx));
            first = Some(handle);
            ("login", vec![form])
        }
        (Step::Token(account), Some(_)) => {
            let (form, handle) = window.with_id("token", |window| token_form(device, account, busy, window, cx));
            first = Some(handle);
            ("token", vec![form])
        }
        (Step::Choose, Some(view)) if mode == Mode::Login => {
            let mut rows = vec![text(div(), 400, 14., 20.).id("title").role(Role::Heading).aria_level(3).child("Account (subscription)").into_any_element()];
            for (at, method) in view.methods.iter().enumerate() {
                let (device, method, handle) = (device.clone(), method.clone(), button(at, cx));
                let option = Button::new(("method", at)).variant(Variant::Secondary).label(format!("{} · {}", method.name, method.plugin)).w_full().track_focus(&handle);
                rows.push(option.on_click(move |_, _, cx| enter(&device, Step::Login(method.clone()), cx)).into_any_element());
            }
            choices = view.methods.len() + 1;
            let (device, last) = (device.clone(), button(view.methods.len(), cx));
            let option = Button::new("other").variant(Variant::Secondary).label("Other subscriptions and API keys").w_full().track_focus(&last);
            rows.push(option.on_click(move |_, window, cx| other(&device, close.clone(), closed.clone(), window, cx)).into_any_element());
            let quiet = look(cx).text_secondary;
            rows.push(div().text_color(quiet).child("For browser sign-in, Ctrl+Y copies the login address from the CLI.").into_any_element());
            first = Some(button(0, cx));
            ("choose", rows)
        }
        (Step::Choose, Some(view)) => {
            let logout = mode == Mode::Logout;
            let accounts: Vec<Account> = view.accounts.into_iter().filter(|account| logout || account.pool).collect();
            let words = if logout { "Press Enter to remove the selected account. Esc cancels." } else { "Choose a saved pool to replace its device token. The active model stays the same." };
            let mut rows = vec![div().child(words).into_any_element()];
            choices = accounts.len();
            for (at, account) in accounts.into_iter().enumerate() {
                let (device, handle) = (device.clone(), button(at, cx));
                let label = format!("{} · {}{}", account.provider, account.name, if logout { "" } else { " · ••••••••" });
                let option = Button::new(SharedString::from(format!("{}/{}", account.provider, account.name))).variant(Variant::Secondary).label(label).w_full().disabled(busy).track_focus(&handle);
                let choose = move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                    if !logout {
                        return enter(&device, Step::Token(account.clone()), cx);
                    }
                    let said = format!("Removed {}.", account.name);
                    submit(&device, DeviceAccountEdit::Remove { provider: account.provider.clone(), name: account.name.clone() }, said, cx);
                };
                rows.push(option.on_click(choose).into_any_element());
            }
            if choices == 0 {
                rows.push(div().child(if logout { "No saved accounts." } else { "No saved UsageFleet pools. Use /login to add one." }).into_any_element());
            } else {
                first = Some(button(0, cx));
            }
            ("choose", rows)
        }
    };
    // Before the step is painted, never a frame later: a token typed on a slow computer would land in the server's field.
    if device.read(cx).entered != stage {
        device.update(cx, |device, _| device.entered = stage);
        if let Some(first) = first {
            first.focus(window, cx);
        }
    }
    let options = focus.read(cx)[..choices.min(focus.read(cx).len())].to_vec();
    let pressed = move |key: &gpui_kit::Keystroke, window: &mut Window, cx: &mut App| {
        let Some(at) = options.iter().position(|option| option.is_focused(window)) else { return false };
        let to = (!key.modifiers.platform && !key.modifiers.control && !key.modifiers.alt).then(|| beside(&key.key, at, options.len())).flatten();
        if let Some(to) = to {
            options[to].focus(window, cx);
        }
        to.is_some()
    };
    keys(&root, pressed, window, cx);
    let failed = (!error.is_empty()).then(|| div().id("error").role(Role::Alert).aria_label(error.clone()).child(error));
    text(div(), 400, 14., 20.).track_focus(&root).flex().flex_col().gap(px(12.)).children(content).children(failed).into_any_element()
}

fn enter(device: &Entity<Device>, step: Step, cx: &mut App) {
    device.update(cx, |device, cx| {
        (device.step, device.replace) = (step, None);
        cx.notify();
    });
}

/// What Enter and the button of a form do.
type Send = Rc<dyn Fn(&mut App)>;

fn on_enter(drafts: &[&Entity<Draft>], send: Option<&Send>, cx: &mut App) {
    for draft in drafts {
        let send = send.cloned();
        Draft::on_submit(draft, send.map(|send| Rc::new(move |_: String, _: &mut Window, cx: &mut App| send(cx)) as Rc<dyn Fn(String, &mut Window, &mut App)>), cx);
    }
}

fn login_form(device: &Entity<Device>, login: &Login, view: &Accounts, busy: bool, window: &mut Window, cx: &mut App) -> (AnyElement, FocusHandle) {
    let server = Draft::of("server", &login.url, "", window, cx);
    let name = Draft::of("name", "usagefleet", "", window, cx);
    let token = Draft::of("token", "", "", window, cx);
    mask(&token, window, cx);
    let (at, named, secret) = (typed(&server, cx), typed(&name, cx), typed(&token, cx));
    let form = format!("{at}\n{named}\n{secret}");
    let replace = device.read(cx).replace.as_ref() == Some(&form);
    let taken = view.accounts.iter().any(|account| account.provider == "usagefleet" && account.name == named);
    let ready = !busy && !at.is_empty() && !named.is_empty() && !secret.is_empty();
    let send: Send = {
        let (device, login) = (device.clone(), login.clone());
        Rc::new(move |cx| {
            if taken && !replace {
                return device.update(cx, |device, cx| {
                    device.replace = Some(form.clone());
                    cx.notify();
                });
            }
            let edit = DeviceAccountEdit::Login { plugin: login.plugin.clone(), method: login.name.clone(), server: at.clone(), name: named.clone(), token: secret.clone(), replace };
            submit(&device, edit, format!("Saved UsageFleet account {named}."), cx);
        })
    };
    on_enter(&[&server, &name, &token], ready.then_some(&send), cx);
    let input = |draft: &Entity<Draft>, label: &'static str, cx: &App| Input::new(&draft.read(cx).input.clone(), label).labelled();
    let focus = server.read(cx).input.focus_handle(cx);
    let asked = replace.then(|| {
        let words = "This account already exists. Press Enter again to replace it.";
        div().id("replaces").role(Role::Alert).aria_label(words).child(words)
    });
    let form = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().child(format!("{} · {}", login.name, login.plugin)))
        .child(input(&server, "UsageFleet server", cx))
        .child(input(&name, "Account name", cx))
        .child(input(&token, "UsageFleet device token", cx))
        .children(asked)
        .child(div().flex().child(Button::new("save").label(if replace { "Replace account" } else { "Save account" }).disabled(!ready).on_click(move |_, _, cx| send(cx))));
    (form.into_any_element(), focus)
}

fn token_form(device: &Entity<Device>, account: &Account, busy: bool, window: &mut Window, cx: &mut App) -> (AnyElement, FocusHandle) {
    let token = Draft::of("token", "", "", window, cx);
    mask(&token, window, cx);
    let secret = typed(&token, cx);
    let ready = !busy && !secret.is_empty();
    let send: Send = {
        let (device, name, server) = (device.clone(), account.name.clone(), account.server.clone());
        Rc::new(move |cx| submit(&device, DeviceAccountEdit::Rotate { name: name.clone(), server: server.clone(), token: secret.clone() }, format!("Updated the token for {name}."), cx))
    };
    on_enter(&[&token], ready.then_some(&send), cx);
    let input = token.read(cx).input.clone();
    let form = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().child(format!("{} · {}", account.name, account.server)))
        .child(Input::new(&input, "UsageFleet device token").labelled())
        .child(div().flex().child(Button::new("save").label("Update token").disabled(!ready).on_click(move |_, _, cx| send(cx))));
    (form.into_any_element(), input.focus_handle(cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_stop_at_the_ends_of_the_choices() {
        assert_eq!(beside("up", 0, 3), Some(0));
        assert_eq!(beside("down", 0, 3), Some(1));
        assert_eq!(beside("down", 2, 3), Some(2));
        assert_eq!(beside("left", 1, 3), None);
    }
}
