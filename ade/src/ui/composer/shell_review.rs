//! A `!` command of the message, reviewed before it runs (`composer-shell.tsx`): the exact command and its folder, read
//! on the live connection of the session.

use gpui_kit::prelude::*;
use gpui_kit::{App, SharedString, Task, Window, div, px};
use serde_json::Value;

use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::selectable::{selectable, words};

const CHANGED: &str = "The session changed. Review the command again.";
const CANCELLED: &str = "Command cancelled. Edit or remove it, or resume to review it again.";
const UNCERTAIN: &str = "Check the session before trying again. The command start was not confirmed.";

#[derive(Clone, Debug, PartialEq)]
struct Preview {
    command: SharedString,
    cwd: SharedString,
    /// Its output goes into the next message to the model: one `!`, not two.
    keep: bool,
    ticket: u64,
}

/// What the host previewed for `typed`; None when it is not that command.
fn preview(typed: &str, answer: &Value) -> Option<Preview> {
    let command = answer["command"].as_str()?;
    let cwd = answer["cwd"].as_str().filter(|cwd| !cwd.is_empty())?;
    let keep = answer["keep"].as_bool()?;
    let ticket = answer["ticket"].as_u64()?;
    let same = command == typed.trim_start_matches('!').trim() && keep != typed.starts_with("!!");
    same.then(|| Preview { command: command.to_string().into(), cwd: cwd.to_string().into(), keep, ticket })
}

/// Asks about the command and runs it. The queue waits meanwhile; an error says why it did not run.
pub fn run(session: String, typed: String, window: &mut Window, cx: &mut App) -> Task<Result<(), String>> {
    let read = {
        let (session, typed) = (session.clone(), typed.clone());
        host::call(move |app| ade_host::ipc::session_shell(app, session, Some(typed), None), cx)
    };
    window.spawn(cx, async move |cx| {
        let preview = preview(&typed, &read.await?).ok_or(CHANGED)?;
        let ticket = preview.ticket;
        let (answer, answered) = async_channel::bounded(1);
        cx.update(|window, cx| {
            let closed = answer.clone();
            Dialog::new(move |dialog, window, cx| review(&preview, dialog, &answer, window, cx))
                .name(tr("Run local command?", cx))
                // Whatever closes it without the button is a no.
                .on_close(move |_, _| {
                    let _ = closed.try_send(false);
                })
                .open(window, cx);
        })
        .map_err(|_| CANCELLED)?;
        if !answered.recv().await.unwrap_or(false) {
            return Err(CANCELLED.to_string());
        }
        let started = cx.update(|_, cx| host::call(move |app| ade_host::ipc::session_shell(app, session, None, Some(ticket)), cx)).map_err(|_| CANCELLED)?;
        if started.await?["started"] == true { Ok(()) } else { Err(UNCERTAIN.into()) }
    })
}

fn review(preview: &Preview, dialog: &Handle, answer: &async_channel::Sender<bool>, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let most = window.viewport_size().height * 0.45;
    let look = look(cx);
    let (line, secondary, mono) = (look.border, look.text_secondary, look.mono.clone());
    let about =
        if preview.keep { "The command and its output will be included in the next message to the model." } else { "The command and its output will stay out of the next message to the model." };
    let (cancel, run, yes) = (dialog.clone(), dialog.clone(), answer.clone());
    let place = text(div(), 400, 14., 20.).flex().flex_wrap().gap(px(4.)).text_color(secondary).child(tr("Working directory", cx)).child(div().min_w_0().font(mono.clone()).child(preview.cwd.clone()));
    let command = text(div(), 400, 14., 20.)
        .id("command")
        .max_h(most)
        .overflow_y_scroll()
        .rounded(radius::MD)
        .border_1()
        .border_color(line)
        .p(px(12.))
        .font(mono)
        .child(selectable("command-text", words(preview.command.clone(), "")));
    let actions =
        div().flex().justify_end().gap(px(8.)).child(Button::new("cancel").variant(Variant::Secondary).label(tr("Cancel", cx)).on_click(move |_, window, cx| cancel.close(window, cx))).child(
            Button::new("run").label(tr("Run command", cx)).on_click(move |_, window, cx| {
                let _ = yes.try_send(true);
                run.close(window, cx);
            }),
        );
    div().child(Header::new(dialog).title(tr("Run local command?", cx)).description(tr(about, cx))).child(body().flex().flex_col().gap(px(12.)).child(place).child(command).child(actions))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_preview_is_of_the_command_that_was_typed() {
        let answer = |command: &str, keep: bool| json!({ "command": command, "cwd": "/tmp/x", "keep": keep, "ticket": 4 });
        assert_eq!(preview("! ls -la ", &answer("ls -la", true)).unwrap().ticket, 4);
        assert!(preview("!!ls", &answer("ls", false)).is_some_and(|preview| !preview.keep));
        assert_eq!(preview("!ls", &answer("rm x", true)), None);
        assert_eq!(preview("!ls", &answer("ls", false)), None);
        assert_eq!(preview("!ls", &json!({ "command": "ls", "cwd": "", "keep": true, "ticket": 4 })), None);
        assert_eq!(preview("!ls", &json!({ "command": "ls", "cwd": "/tmp", "keep": true })), None);
    }
}
