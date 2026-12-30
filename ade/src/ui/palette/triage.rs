//! "Triage an issue" (`diagnostics-triage.tsx`): the app writes the playbook and what it knows of the machine, and opens
//! a session outside every project whose composer already names them. The user writes what went wrong after that line and
//! picks the agent; nothing is sent before they do.

use std::time::Duration;

use ade_host::diagnostics::{diagnostics_about, triage_prepare};
use gpui_kit::{App, Global, Window};

use crate::i18n::{tr, tr_with};
use crate::ui::data;
use crate::ui::kit::toast_stack::{Stays, Toast, show};
use crate::ui::nav::{self, Go, go};
use crate::{clipboard, host, query};

/// Triage as a terminal starts it, when the app cannot say: the app's own name with the word.
const FALLBACK: &str = "Agent triage";
/// A wait shorter than this shows nothing: the session opens before a notice could be read.
const NOTICE_AFTER: Duration = Duration::from_millis(400);
const TOAST: &str = "diagnostics-triage";

#[derive(Default)]
struct Running(bool);

impl Global for Running {}

/// Starts it with the agent of the session in front, `command`. Two clicks open one session, and a failure says how to
/// start it from a terminal.
pub fn start(command: Vec<String>, window: &mut Window, cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Running>().0, true) {
        return;
    }
    let front = nav::shown(window, cx);
    let was = front.read(cx).session.clone();
    // The palette is closed by now, so a slow start says something where the user still looks.
    let notice = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(NOTICE_AFTER).await;
        let _ = cx.update(|window, cx| show(Toast::loading(tr("Starting triage…", cx)).id(TOAST), window, cx));
    });
    let made = host::call(move |app| async move { triage_prepare(app.clone(), app.state(), command).await }, cx);
    let started = cx.background_executor().now();
    window
        .spawn(cx, async move |cx| {
            let made = made.await;
            drop(notice);
            let terminal = match &made {
                Ok(_) => None,
                Err(_) => {
                    let about = cx.update(|_, cx| host::call(|app| async move { diagnostics_about(app.state()).await }, cx));
                    match about {
                        Ok(about) => about.await.ok().map(|about| about.triage_command),
                        Err(_) => None,
                    }
                }
            };
            let _ = cx.update(|window, cx| {
                cx.default_global::<Running>().0 = false;
                match made {
                    Ok(made) => {
                        query::invalidate(data::SIDEBAR, cx);
                        query::invalidate(data::SESSIONS, cx);
                        if cx.background_executor().now() - started >= NOTICE_AFTER {
                            show(Toast::success(tr("Triage session ready", cx)).id(TOAST).stays(Stays::For(Duration::from_millis(1500))), window, cx);
                        }
                        // Whoever went elsewhere meanwhile stays there.
                        if front.read(cx).session == was {
                            go(Go::Session(made.id), window, cx);
                        }
                    }
                    Err(error) => failed(error, terminal.unwrap_or_else(|| FALLBACK.into()), window, cx),
                }
            });
        })
        .detach();
}

/// With no session to show, the notice is the only place to point at the terminal.
fn failed(error: String, command: String, window: &mut Window, cx: &mut App) {
    let error = if error.is_empty() { tr("An error occurred.", cx).to_string() } else { error };
    let words = tr_with("{description} Run {command} in a terminal on this machine instead.", &[("description", &error), ("command", &command)], cx);
    let copy = move |_: &_, window: &mut Window, cx: &mut App| {
        if !clipboard::copy(command.clone(), cx) {
            show(Toast::error(tr_with("Could not copy. Type {command} instead.", &[("command", &command)], cx)), window, cx);
        }
    };
    show(Toast::error(tr("Could not start triage", cx)).id(TOAST).description(words).stays(Stays::UntilClosed).action(tr("Copy command", cx), copy), window, cx);
}
