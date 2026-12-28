//! What a thread says over its message field once its account's usage limit is reached (`provider-limits.tsx`): which
//! window, when it resets, and what the failover offers. In `auto` the window makes that switch itself, once a limit,
//! after the turn ends. It sends the stopped prompt once more by itself only when its turn did nothing that could
//! happen twice and no new draft waits; otherwise it asks here first. That send goes past the composer, so the draft
//! there stays as it is, and a send that fails says why and is never retried.

use std::collections::HashMap;
use std::rc::Rc;

use ade_host::ipc::{send_prompt, switch_agent};
use ade_host::providers::{Done, FailoverMode, Resend, SessionLimits, Suggestion, session_failover, session_limits, session_switch_account};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Global, Role, SharedString, Task, Window, div, px, relative};

use super::bars::bars;
use super::model::{account_label, banner_shows, confirm_lines, format_reset, listed_actions, outcome_text, prompt_line, resend_failed, suggestion_text};
use super::parts::{small, status};
use super::recovery::recovery;
use crate::host;
use crate::i18n::tr;
use crate::look::{fade, look, mix_srgb, radius, text};
use crate::query;
use crate::ui::diagnostics::parts::Copied;
use crate::ui::icons::icon;
use crate::ui::kit::alert::{Alert, Tone};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::settings::layout::{follow, press};
use crate::ui::usage::plan::usage_button;

/// The limits record at which each session's banner was dismissed, while the app runs: a later one shows it again.
#[derive(Default)]
struct Dismissed(HashMap<String, u64>);

impl Global for Dismissed {}

/// The prompt a limit stopped, while the user decides whether it goes once more, or after it could not go.
#[derive(Clone)]
struct Stopped {
    resend: Resend,
    /// Why it could not go once more; empty while the window waits for the user.
    failed: String,
}

#[derive(Default)]
struct Banner {
    limits: Option<Rc<SessionLimits>>,
    /// What the last switch did, or why it was refused, at the revision it did it.
    note: Option<(String, u64)>,
    stopped: Option<Stopped>,
    busy: bool,
    /// The record the failover has acted on.
    acted: u64,
    folded: bool,
}

/// Sends `prompt` to `session` once, past the composer. Nothing retries it.
fn send_once(session: &str, prompt: Resend, state: &Entity<Banner>, again: Option<String>, revision: u64, cx: &mut App) {
    let (id, sent, state) = (session.to_string(), prompt.clone(), state.clone());
    let answer = host::call(move |app| send_prompt(app, id, sent.text, sent.attachments), cx);
    cx.spawn(async move |cx| {
        if let Err(error) = answer.await {
            state.update(cx, |state, cx| {
                state.note = again.map(|note| (note, revision)).or(state.note.take());
                state.stopped = Some(Stopped { resend: prompt, failed: resend_failed(&error) });
                cx.notify();
            });
        }
    })
    .detach();
}

/// Lets the failover act on the record that `limits` came with.
fn fail_over(session: &str, limits: &SessionLimits, revision: u64, state: &Entity<Banner>, cx: &mut App) {
    let (id, seq) = (session.to_string(), limits.seq);
    let answer = host::call(move |app| session_failover(app, id, seq, None), cx);
    let (session, state) = (session.to_string(), state.clone());
    cx.spawn(async move |cx| {
        let answer = answer.await;
        cx.update(|cx| match answer {
            Ok(mut outcome) => {
                let said = outcome_text(&outcome);
                state.update(cx, |state, cx| {
                    state.note = Some((said, revision));
                    if let Some(resend) = outcome.confirm.take() {
                        state.stopped = Some(Stopped { resend, failed: String::new() });
                    }
                    cx.notify();
                });
                if let Some(prompt) = outcome.resend.take() {
                    // What it says once the prompt could not go: the switch alone.
                    let moved = outcome_text(&outcome);
                    send_once(&session, prompt, &state, Some(moved), revision, cx);
                }
                query::invalidate("session-limits", cx);
            }
            Err(error) => state.update(cx, |state, cx| {
                state.note = Some((error, revision));
                cx.notify();
            }),
        });
    })
    .detach();
}

/// Makes a switch the user asked for and says what it `did`.
fn act(state: &Entity<Banner>, work: impl FnOnce(&mut App) -> Task<Result<(), String>>, did: String, revision: u64, cx: &mut App) {
    state.update(cx, |state, cx| {
        state.busy = true;
        cx.notify();
    });
    let (answer, state) = (work(cx), state.clone());
    cx.spawn(async move |cx| {
        let answer = answer.await;
        cx.update(|cx| {
            state.update(cx, |state, cx| {
                (state.busy, state.note) = (false, Some((answer.err().unwrap_or(did), revision)));
                cx.notify();
            });
            query::invalidate("session-limits", cx);
        });
    })
    .detach();
}

/// The banner of `session`. A switch waits for the end of a turn that is `running`; `revision` changes when a limits
/// record or the end of a turn comes, so that the limits are read again.
pub fn usage_limit(session: &str, running: bool, revision: u64, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let id = session.to_string();
    let held = query::blocking(format!("session-limits/{session}/{revision}/{running}"), move |app| session_limits(app, id.clone()), cx);
    follow(&held, window, cx);
    window.with_id(SharedString::from(format!("limits of {session}")), |window| {
        let state = window.use_keyed_state("banner", cx, |_, _| Banner::default());
        if let Some(limits) = held.data(cx).cloned() {
            state.update(cx, |state, _| state.limits = Some(limits));
        }
        // A turn that starts settles the question: the user sent something else.
        if running {
            state.update(cx, |state, _| state.stopped.take_if(|stopped| stopped.failed.is_empty()));
        }
        let limits = state.read(cx).limits.clone();
        if let Some(limits) = limits.as_deref().filter(|now| now.limits.as_ref().is_some_and(|limits| limits.reached) && now.policy.mode == FailoverMode::Auto && !running && !now.running)
            && state.read(cx).acted != limits.seq
        {
            state.update(cx, |state, _| state.acted = limits.seq);
            fail_over(session, limits, revision, &state, cx);
        }
        let stopped = state.read(cx).stopped.clone().map(|stopped| stopped_prompt(session, stopped, &state, revision, window, cx));
        let said = state.read(cx).note.clone().filter(|(_, at)| *at == revision).map(|(note, _)| note).unwrap_or_default();
        let hidden = cx.default_global::<Dismissed>().0.get(session).copied().unwrap_or(0);
        let shown = limits.filter(|limits| banner_shows(limits, hidden));
        let quiet = look(cx).text_secondary;
        let banner = match shown {
            Some(limits) => Some(banner(session, &limits, running || limits.running, said, revision, &state, window, cx)),
            None => (!said.is_empty()).then(|| text(status(said), 400, 12., 16.).px(px(12.)).py(px(4.)).text_color(quiet).into_any_element()),
        };
        (banner.is_some() || stopped.is_some()).then(|| div().flex().flex_col().children(banner).children(stopped).into_any_element())
    })
}

#[allow(clippy::too_many_arguments)]
fn banner(session: &str, limits: &Rc<SessionLimits>, running: bool, note: String, revision: u64, state: &Entity<Banner>, window: &mut Window, cx: &mut App) -> AnyElement {
    let now = jiff::Timestamp::now().as_millisecond();
    let reset = format_reset(limits.resets_at, now);
    let who = if limits.accounts_supported { format!("{} · {}", limits.agent, account_label(&limits.account)) } else { limits.agent.clone() };
    let waits = match &limits.suggestion {
        suggestion @ (Suggestion::Wait { .. } | Suggestion::Stop) => suggestion_text(suggestion, now),
        _ => String::new(),
    };
    let lines = [
        if limits.agent_cli { "Agent CLI moves to another of its accounts itself; /account in the session picks one.".into() } else { String::new() },
        waits,
        if running { "A switch waits for the turn to end.".into() } else { String::new() },
        note,
    ];
    let lines = lines.into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ");
    let off = running || state.read(cx).busy;
    let to_account = |account: &str| {
        let (id, account, state) = (session.to_string(), account.to_string(), state.clone());
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            let (id, to) = (id.clone(), account.clone());
            act(&state, |cx| host::blocking(move |app| session_switch_account(app, id, to), cx), format!("Moved to {}: the next prompt runs there.", account_label(&account)), revision, cx);
        }
    };
    let mut buttons: Vec<Button> = limits.chatgpt.then(|| usage_button(cx).variant(Variant::Secondary)).into_iter().collect();
    let words = suggestion_text(&limits.suggestion, now);
    let first = || small("suggested", words.clone(), Variant::Primary).disabled(off);
    match &limits.suggestion {
        Suggestion::SwitchAccount { account } => buttons.push(first().on_click(to_account(account))),
        Suggestion::SwitchModel { model } => {
            let (id, seq, model, state) = (session.to_string(), limits.seq, model.clone(), state.clone());
            buttons.push(first().on_click(move |_, _, cx| {
                let (id, to) = (id.clone(), model.clone());
                let work = |cx: &mut App| {
                    host::call(
                        move |app| async move {
                            let outcome = session_failover(app, id, seq, Some(to)).await?;
                            if matches!(outcome.done, Done::SwitchedModel { .. }) { Ok(()) } else { Err(outcome_text(&outcome)) }
                        },
                        cx,
                    )
                };
                act(&state, work, format!("Switched to model {model}."), revision, cx);
            }));
        }
        Suggestion::SwitchAgent { name, command } => {
            let (id, name, command, state) = (session.to_string(), name.clone(), command.clone(), state.clone());
            buttons.push(first().on_click(move |_, _, cx| {
                let (id, command) = (id.clone(), command.clone());
                act(&state, |cx| host::blocking(move |app| switch_agent(app, id, command), cx), format!("Moved to {name}: the next prompt carries the conversation so far."), revision, cx);
            }));
        }
        _ => {}
    }
    // Any other account no limit holds is one press away too; the suggested one comes first.
    let suggested = if let Suggestion::SwitchAccount { account } = &limits.suggestion { Some(account) } else { None };
    for (at, account) in limits.accounts.iter().enumerate().filter(|(_, account)| !account.current && !account.limited && Some(&account.name) != suggested) {
        buttons.push(small(("other", at), format!("Switch to {}", account_label(&account.name)), Variant::Secondary).disabled(off).on_click(to_account(&account.name)));
    }
    let own = (!limits.agent_cli && !limits.slash_commands).then(|| recovery(session, limits.seq, running, window, cx)).flatten();
    let windows = limits.limits.as_ref().filter(|limits| !limits.windows.is_empty()).map(|limits| div().mt(px(8.)).child(bars(limits, now, window, cx)));
    let (id, seq, hides) = (session.to_string(), limits.seq, state.clone());
    let dismiss = small("dismiss", "Dismiss", Variant::Ghost).on_click(move |_, _, cx| {
        // A retry that is due would go unseen.
        if super::recovery::due(&id, seq, cx) {
            return;
        }
        cx.default_global::<Dismissed>().0.insert(id.clone(), seq);
        hides.update(cx, |_, cx| cx.notify());
    });
    let secondary = look(cx).text_secondary;
    let content = div()
        .px(px(4.))
        .child(div().text_color(secondary).child(lines))
        .children(windows)
        .children(own)
        .children((!buttons.is_empty()).then(|| div().mt(px(8.)).flex().flex_wrap().gap(px(8.)).children(buttons)))
        .child(div().mt(px(8.)).flex().child(dismiss));
    let label = if limits.chatgpt { tr("ChatGPT usage limit reached", cx) } else { "Usage limit reached".into() };
    let detail = if reset.is_empty() { who } else { format!("{who} · {reset}") };
    div().id("limit").role(Role::Alert).aria_label("Usage limit reached").flex().flex_none().flex_col().pb(px(4.)).child(pill(label, detail, state, content, window, cx)).into_any_element()
}

/// The pill of the composer's activities, folded out: its content over its line.
fn pill(label: SharedString, detail: String, state: &Entity<Banner>, content: impl IntoElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let folded = state.read(cx).folded;
    let (ground, line) = (mix_srgb(look(cx).foreground, 0.046, look(cx).background), fade(look(cx).foreground, 0.09));
    let (muted, danger, over) = (look(cx).text_secondary, look(cx).danger, fade(look(cx).foreground, 0.06));
    let toggled = state.clone();
    let head = text(press("summary", label.clone(), radius::XL2, -4., window, cx), 400, 12., 18.)
        .aria_expanded(!folded)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .min_w_0()
        .min_h(px(32.))
        .rounded(radius::XL2)
        .px(px(13.))
        .hover(move |style| style.bg(over))
        .child(div().flex_none().text_color(danger).child(icon("circle-alert", 14.)))
        .child(text(div(), 500, 12., 18.).min_w_0().truncate().child(label))
        .child(div().min_w_0().flex_shrink(1000.).text_color(muted).truncate().child(detail))
        .child(div().flex_none().text_color(muted).child(icon(if folded { "chevron-up" } else { "chevron-down" }, 12.)))
        .on_click(move |_, _, cx| {
            toggled.update(cx, |state, cx| {
                state.folded = !state.folded;
                cx.notify();
            })
        });
    let mut outline = crate::look::shadow(0.1, 0., 0., 1.);
    (outline.color, outline.inset) = (fade(look(cx).foreground, 0.1), true);
    text(div(), 400, 12., 18.)
        .min_w_0()
        .self_center()
        .flex()
        .flex_none()
        .flex_col()
        .overflow_hidden()
        .bg(ground)
        .shadow(vec![outline, crate::look::shadow(0.07, 2., 8., 0.)])
        .map(|pill| if folded { pill.max_w(px(576.)).rounded(radius::XL2) } else { pill.w(relative(1.)).max_w(px(416.)).rounded(px(18.)) })
        .children((!folded).then(|| div().min_w_0().mx(px(10.)).py(px(8.)).border_b_1().border_color(line).child(content)))
        .child(head)
        .into_any_element()
}

/// The prompt a limit stopped: whether it goes once more, with what its turn already did, or why it could not go. A
/// copy goes to the clipboard, never into the composer.
fn stopped_prompt(session: &str, Stopped { resend, failed }: Stopped, state: &Entity<Banner>, revision: u64, window: &mut Window, cx: &mut App) -> AnyElement {
    let copied = window.use_keyed_state("copied", cx, |_, _| Copied::default());
    let refused = !failed.is_empty();
    let lines = if refused { vec![failed] } else { confirm_lines(&resend) };
    let actions = (!refused && !resend.actions.is_empty()).then(|| {
        let bullet = || div().flex_none().mt(px(6.5)).size(px(5.)).rounded_full().bg(look(cx).text_secondary);
        let listed = listed_actions(&resend.actions).into_iter().enumerate();
        let listed = listed.map(|(at, action)| div().id(at).role(Role::ListItem).flex().gap(px(7.)).child(bullet()).child(div().min_w_0().truncate().child(action))).collect::<Vec<_>>();
        div().id("actions").role(Role::List).aria_label("What its turn did").mt(px(4.)).pl(px(4.)).children(listed)
    });
    let send = (!refused).then(|| {
        let (session, resend, state) = (session.to_string(), resend.clone(), state.clone());
        small("send", "Send it again", Variant::Primary).on_click(move |_, _, cx| {
            // Once: a second press finds the question gone.
            if state.update(cx, |state, _| state.stopped.take()).is_some() {
                send_once(&session, resend.clone(), &state, None, revision, cx);
            }
            state.update(cx, |_, cx| cx.notify());
        })
    });
    let said = match copied.read(cx) {
        copied if copied.now => "Copied",
        copied if copied.failed => "Could not copy",
        _ => "Copy prompt",
    };
    let prompt = resend.text.clone();
    let copy = small("copy", said, Variant::Secondary).on_click(move |_, _, cx| copied.update(cx, |copied, cx| copied.copy(prompt.clone(), std::time::Duration::from_secs(86_400), cx)));
    let shut = state.clone();
    let close = small("close", if refused { "Close" } else { "Don't send" }, Variant::Ghost).on_click(move |_, _, cx| {
        shut.update(cx, |state, cx| {
            state.stopped = None;
            cx.notify();
        })
    });
    let buttons = div().flex().flex_wrap().gap(px(8.)).mt(px(8.)).children(send).child(copy).child(close);
    let words = div().child(div().truncate().child(format!("“{}”", prompt_line(&resend)))).children(lines.into_iter().map(|line| div().mt(px(4.)).child(line))).children(actions).child(buttons);
    Alert::new("Stopped prompt", if refused { Tone::Danger } else { Tone::Warning })
        .name("Stopped prompt")
        .title(if refused { "The stopped prompt was not sent again" } else { "Send the stopped prompt again?" })
        .description(words)
        .into_any_element()
}
