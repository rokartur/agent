//! Triage from the window: the app writes the playbook and the machine facts, makes a session outside every project
//! whose composer already names the playbook, and opens it. The user writes what went wrong after that line and picks
//! the agent; nothing is sent before they do. Adapted from T3 Code, apps/web/src/hooks/useStartTriage.ts and
//! apps/web/src/components/chat/TriageDraftHero.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026
//! T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ade_host::diagnostics::{DiagnosticsAbout, diagnostics_about, triage_prepare};
use ade_host::shell::AppHandle;
use gpui_kit::base::Placement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, FontWeight, Global, Role, Task, Window, div, px};

use super::parts::{Copied, mono};
use crate::clipboard;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::label::Label;
use crate::ui::kit::toast_stack::{self, Stays, Toast};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::nav::{self, Go};
use crate::ui::settings::layout::press;

/// Triage as a terminal starts it, when the app cannot say: the app's own name with the word.
const FALLBACK_COMMAND: &str = "Agent triage";
/// A wait shorter than this shows nothing: the session opens before a notice could be read.
const NOTICE_AFTER: Duration = Duration::from_millis(400);

#[derive(Default)]
struct Triage {
    running: bool,
    notices: usize,
}

impl Global for Triage {}

/// What this install is and where it keeps its log and traces. It does not change while the app runs.
pub fn about(cx: &mut App) -> Held<DiagnosticsAbout> {
    query::query("diagnostics/about", |app: AppHandle| async move { diagnostics_about(app.state()).await }, cx).fresh_for(query::ALWAYS, cx)
}

/// Starts triage with the agent of the chat, as a new session takes it: no session opens twice for two clicks, and a
/// failure says how to start it from a terminal. `opens` runs before the session shows, for a page that steps aside.
pub fn start(opens: impl FnOnce(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Task<()> {
    let triage = cx.default_global::<Triage>();
    if triage.running {
        return Task::ready(());
    }
    triage.running = true;
    triage.notices += 1;
    let id = format!("diagnostics-triage-{}", triage.notices);
    let shown = nav::shown(window, cx);
    let from = shown.read(cx).session.clone();
    let command = from.as_ref().and_then(|id| data::session(id, cx)).map(|session| session.command).unwrap_or_default();
    let made = host::call(move |app| async move { triage_prepare(app.clone(), app.state(), command).await }, cx);
    // Kept while the notice may need the command.
    let about = about(cx);

    let told = Rc::new(Cell::new(false));
    let (tells, waiting) = (told.clone(), id.clone());
    let notice = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(NOTICE_AFTER).await;
        let _ = cx.update(|window, cx| {
            tells.set(true);
            toast_stack::show(Toast::loading(tr("Starting triage…", cx)).id(waiting), window, cx);
        });
    });
    window.spawn(cx, async move |cx| {
        let answer = made.await;
        drop(notice);
        let _ = cx.update(|window, cx| {
            cx.default_global::<Triage>().running = false;
            match answer {
                Ok(made) => {
                    query::invalidate(data::SIDEBAR, cx);
                    query::invalidate(data::SESSIONS, cx);
                    if told.get() {
                        toast_stack::show(Toast::success(tr("Triage session ready", cx)).id(id).stays(Stays::For(Duration::from_millis(1500))), window, cx);
                    }
                    // Someone who went elsewhere meanwhile stays there.
                    if shown.read(cx).session == from {
                        opens(window, cx);
                        nav::go(Go::Session(made.id), window, cx);
                    }
                }
                Err(error) => {
                    let command = about.data(cx).map_or_else(|| FALLBACK_COMMAND.to_string(), |about| about.triage_command.clone());
                    let error = if error.is_empty() { tr("An error occurred.", cx) } else { error.into() };
                    let words = tr_with("{description} Run {command} in a terminal on this machine instead.", &[("description", &error), ("command", &command)], cx);
                    let toast = Toast::error(tr("Could not start triage", cx)).id(id).description(words).stays(Stays::UntilClosed);
                    // With no session to show, the notice is the only place to point at the terminal.
                    let toast = toast.action(tr("Copy command", cx), move |_, window, cx| {
                        if !clipboard::copy(command.clone(), cx) {
                            toast_stack::show(Toast::error(tr_with("Could not copy. Type {command} instead.", &[("command", &command)], cx)), window, cx);
                        }
                    });
                    toast_stack::show(toast, window, cx);
                }
            }
        });
    })
}

/// The empty session's heading for a triage session, in place of "What should we work on?". It takes the welcome's
/// place and measure.
pub fn hero(window: &mut Window, cx: &mut App) -> AnyElement {
    let held = about(cx);
    crate::ui::settings::layout::follow(&held, window, cx);
    let about = held.data(cx).cloned();
    let (muted, strong) = (look(cx).text_muted, look(cx).foreground);
    let version = about.as_ref().map(|about| div().ml(px(6.)).font_weight(FontWeight::NORMAL).text_color(muted).child(format!("v{}", about.version)));
    let machine = div().id("machine").data("machine", "").flex().flex_none().rounded(px(4.)).text_color(strong).child(tr("This machine", cx)).children(version);
    let machine = Tooltip::text(tr("The agent reads Agent's logs here, and asks before it downloads the source, applies a fix or posts anything.", cx)).side(Placement::Bottom).on(machine);
    let command = about.map(|about| {
        let command = about.triage_command.clone();
        let copied = window.use_keyed_state("triage-copied", cx, |_, _| Copied::default());
        // The command is the app's own path and a word. In a narrow chat the path is cut short and the word stays.
        let (program, word) = command.rfind(' ').map_or((command.as_str(), ""), |at| command.split_at(at));
        let code = |words: &str| mono(text(div(), 400, 12., 16.), cx).whitespace_nowrap().child(words.to_string());
        let words = if copied.read(cx).now {
            div().child(tr("Copied", cx))
        } else if copied.read(cx).failed {
            div().min_w_0().truncate().child(tr_with("Could not copy. Type {command} instead.", &[("command", &command)], cx))
        } else {
            div()
                .flex()
                .min_w_0()
                .items_center()
                .child(div().flex_none().child(tr("or run", cx)))
                .child(code(program).ml(px(4.)).min_w_0().truncate())
                .child(code(word).id("word").data("word", "").flex_none())
        };
        let (tip, copy) = (command.clone(), command.clone());
        let tip = move |_: &mut Window, cx: &mut App| {
            let code = mono(text(div(), 400, 12., 16.), cx).child(tip.clone());
            div().flex().flex_col().gap(px(4.)).child(tr("Copy command, for a terminal", cx)).child(code)
        };
        let name = if copied.read(cx).now { tr("Copied", cx) } else { format!("{} {command}", tr("or run", cx)).into() };
        let button = text(press("triage-command", name, radius::SM, 1., window, cx), 500, 14., 20.)
            .min_w_0()
            .px(px(4.))
            .text_color(muted)
            .hover(move |style| style.text_color(strong).underline())
            .child(words)
            .on_click(move |_, _, cx| copied.update(cx, |copied, cx| copied.copy(copy.clone(), Duration::from_millis(1500), cx)));
        [div().flex_none().text_color(muted).child("·").into_any_element(), Tooltip::rich(tip).side(Placement::Bottom).on(button).into_any_element()]
    });
    let line =
        text(div(), 500, 14., 20.).id("line").data("line", "").flex().h(px(20.)).w_full().min_w_0().items_center().justify_center().gap(px(6.)).child(machine).children(command.into_iter().flatten());
    let words = tr("What went wrong?", cx);
    let title = text(div(), 400, 30., 36.)
        .id("title")
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(words.clone())
        .w_full()
        .flex()
        .justify_center()
        .text_color(strong)
        .child(Label::new(words).tracking(-0.025));
    div().id("triage-hero").data("triage-hero", "").flex().flex_col().items_center().w_full().gap(px(10.)).mb(px(18.)).child(title).child(line).into_any_element()
}
