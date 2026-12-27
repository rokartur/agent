//! The places the composer has for what other areas draw or do. Each names whose it is; one that says None or false has
//! nothing yet, and the composer then does what it can by itself.

use std::rc::Rc;

use ade_host::ipc::SessionReply;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, Task, Window, div, px};
use serde_json::json;

use super::attachments::{Attachment, Sized, Source};
use super::menu_items::Named;
use super::pill::Pill;
use super::question_form::Send;
use crate::i18n::tr;
use crate::look::{look, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Handle, Header, body};
use crate::ui::kit::selectable::selectable;
use crate::ui::thread::rows::Permission;

/// What a command answered, shown until it is closed.
#[derive(Clone)]
pub struct Panel {
    pub session: String,
    pub command: String,
    pub reply: Rc<SessionReply>,
    /// Which kind of the tasks to show, and which workflow comes first.
    pub scope: Option<&'static str>,
    pub first: Option<String>,
}

pub type Run = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub type Take = Rc<dyn Fn(Vec<(Sized, Source)>, SharedString, &mut Window, &mut App)>;

#[derive(Clone, Default)]
struct Answering {
    busy: bool,
    error: Option<SharedString>,
}

/// Thread: the agent's request for a permission (`PermissionCard`). Until its card is there: its words and its answers.
pub fn permission(asks: &Permission, send: Send, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state(SharedString::from(format!("permission-{}", asks.request)), cx, |_, _| Answering::default());
    let Answering { busy, error } = state.read(cx).clone();
    let buttons: Vec<_> = asks
        .options
        .iter()
        .enumerate()
        .map(|(at, option)| {
            let (state, send, id) = (state.clone(), send.clone(), option.id.clone());
            let label = if option.name.is_empty() { option.id.clone() } else { option.name.clone() };
            Button::new(("answer", at)).size_of(Size::Sm).variant(Variant::Secondary).label(label).disabled(busy).on_click(move |_, _, cx| {
                state.update(cx, |state, cx| {
                    *state = Answering { busy: true, error: None };
                    cx.notify();
                });
                let sent = send(json!({ "outcome": { "outcome": "selected", "optionId": id } }), cx);
                let state = state.clone();
                cx.spawn(async move |cx| {
                    if let Err(error) = sent.await {
                        state.update(cx, |state, cx| {
                            *state = Answering { busy: false, error: Some(error.into()) };
                            cx.notify();
                        });
                    }
                })
                .detach();
            })
        })
        .collect();
    let (warning, danger) = (look(cx).warning, look(cx).danger);
    let who = asks.subagent.as_ref().map(|name| format!("{name} · ")).unwrap_or_default();
    let words = text(div(), 400, 13., 20.).id("asked").max_h(px(320.)).overflow_y_scroll().px(px(4.)).mb(px(8.)).child(format!("{who}{}", asks.title));
    Pill::new("permission", tr("Waiting for approval", cx))
        .icon_in("triangle-alert", warning)
        .wide()
        .open(true)
        .child(words)
        .child(div().flex().flex_wrap().gap(px(8.)).children(buttons))
        .children(error.map(|error| div().id("error").role(Role::Alert).pt(px(8.)).text_color(danger).child(error)))
        .into_any_element()
}

/// Thread: what a command answered (`SessionReplyDialog`), inside the composer's dialog. Until then: its text and its
/// choices.
pub fn reply(panel: &Panel, pending: bool, problem: Option<SharedString>, dialog: &Handle, run: Run, cx: &mut App) -> AnyElement {
    let look = look(cx);
    let (secondary, danger) = (look.text_secondary, look.danger);
    let choices: Vec<_> = panel
        .reply
        .choices
        .iter()
        .enumerate()
        .map(|(at, choice)| {
            let (run, command) = (run.clone(), choice.command.clone());
            Button::new(("choice", at)).variant(Variant::Secondary).size_of(Size::Sm).label(choice.label.clone()).disabled(pending).on_click(move |_, window, cx| run(command.clone(), window, cx))
        })
        .collect();
    let words = (!panel.reply.text.is_empty()).then(|| text(div(), 400, 14., 20.).id("reply").max_h(px(480.)).overflow_y_scroll().child(selectable("reply-text", panel.reply.text.clone())));
    let inside = body()
        .flex()
        .flex_col()
        .gap(px(12.))
        .children(words)
        .child(div().id("choices").flex().flex_col().items_start().gap(px(6.)).max_h(px(320.)).overflow_y_scroll().children(choices))
        .when(pending, |body| body.child(div().id("waiting").role(Role::Status).text_color(secondary).child(tr("Waiting for Agent…", cx))))
        .children(problem.map(|problem| div().id("problem").role(Role::Alert).text_color(danger).child(problem)));
    div().child(Header::new(dialog).title(panel.command.clone())).child(inside).into_any_element()
}

/// Settings: opens the memory file that a command answered with (`openMemory`). The answer is the dialog's error.
pub fn open_memory(_session: &str, _file: ade_host::ipc::MemoryDocument, _: &mut Window, _: &mut App) -> Result<(), String> {
    Err("This build of Agent cannot open the document yet.".into())
}

/// Files: the comments on files that go with the next message (`ReviewChips`).
pub fn review_chips(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Sidebar: messages other sessions left for this one (`HostQueue`).
pub fn host_queue(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Sidebar: the thread under this one in its list, for "send and go to the next" (`nextThreadAfter`).
pub fn next_after(_session: &str, _: &mut Window, _: &mut App) -> Option<String> {
    None
}

/// Desktop: what the add menu can capture (`window-snapshot-dialogs.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
    Window,
    Device,
    Record,
}

/// Desktop: whether this build has the capture.
pub fn captures(_what: Capture) -> bool {
    false
}

pub fn capture(_what: Capture, _take: Take, _: &mut Window, _: &mut App) {}

/// Files: draws on an attached picture; `done` gets the marked copy (`AnnotateDialog`).
pub fn annotates() -> bool {
    false
}

pub fn annotate(_file: &Attachment, _done: impl Fn((Sized, Source), &mut Window, &mut App) + 'static, _: &mut Window, _: &mut App) {}

/// Desktop: what a link of another app wrote for this session (`LinkedPromptInbox`).
pub struct Linked {
    pub prompt: String,
    pub model: Option<String>,
    pub notes: Vec<SharedString>,
}

pub fn linked_prompt(_session: &str, _: &mut App) -> Option<Linked> {
    None
}

/// Bots: the bots a message of this session can be for (`useBotsToAsk`).
pub fn bots(_session: &str, _: &mut App) -> Vec<Named> {
    Vec::new()
}

/// Bots: gives the message to the bot it names; None when it names none.
pub fn ask_bot(_session: &str, _message: &str, _attachments: Vec<String>, _: &mut Window, _: &mut App) -> Option<Task<Result<(), String>>> {
    None
}

/// Bots: a `/btw` of a served session, which has a dialog of its own (`useServeSideQuestion`); `insert` puts its answer
/// into the draft. False leaves it to the session's own reply.
pub fn side_question(_session: &str, _command: &str, _insert: impl Fn(String, &mut Window, &mut App) + 'static, _: &mut Window, _: &mut App) -> bool {
    false
}

/// The field dictated words go to while a question is answered in writing.
pub type AnswerField = Entity<TextareaState>;
