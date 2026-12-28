//! The dialog that adds an agent: a local ACP command, or one of the ACP Registry (`AddProvider` of
//! `providers-page.tsx`).

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Task, Window, div, px};

use super::model::command_lines;
use super::parts::{Told, failed, field, lines, put, text_of, typed};
use super::registry;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::textarea::Textarea;
use crate::ui::settings::forms::{Act, Submit};

/// Adds the command under the name.
/// Hears the name of what was added.
type Added = Rc<dyn Fn(String, &mut App)>;
type Add = Rc<dyn Fn(String, Vec<String>, &mut App) -> Task<Result<(), String>>>;

/// `added` hears of the registry's agent by its id. It fades out where the page kept it for the next time.
pub fn open(add: Add, added: Added, fades: bool, window: &mut Window, cx: &mut App) -> Handle {
    let most = window.viewport_size().width * 0.94;
    let added = Dialog::new(move |dialog, window, cx| {
        let search = window.use_keyed_state("search", cx, |_, _| false);
        let registry = *search.read(cx) && dialog.is_open(cx);
        let switch = Button::new("kind").variant(Variant::Secondary).label(if registry { "Local ACP command" } else { "Search ACP Registry" }).on_click(move |_, _, cx| put(&search, !registry, cx));
        let content = if registry {
            let (added, close, handle) = (added.clone(), dialog.clone(), window.window_handle());
            let done = move |id: String, cx: &mut App| {
                added(id, cx);
                let close = close.clone();
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| close.close(window, cx));
                });
            };
            window.with_id("registry", |window| registry::search(Rc::new(done), window, cx))
        } else {
            window.with_id("local", |window| local(dialog, &add, window, cx))
        };
        div()
            .child(
                Header::new(dialog)
                    .title(if registry { "ACP Registry" } else { "Add a local ACP agent" })
                    .description("An agent that speaks the Agent Client Protocol on its standard input and output. It runs on its own login, as a session's agent."),
            )
            .child(body().child(div().flex().mb(px(12.)).child(switch)).child(content))
    })
    .name("Add provider")
    .w(px(512.))
    .max_w(most);
    let added = if fades { added.fades() } else { added };
    added.open(window, cx)
}

fn local(dialog: &Handle, add: &Add, window: &mut Window, cx: &mut App) -> gpui_kit::AnyElement {
    let told = Told::of(window, cx);
    let name = field("name", "", "", &told, window, cx);
    let program = field("program", "", "", &told, window, cx);
    let args = lines("args", "", "acp", 3, &told, window, cx);
    let (named, runs) = (typed(&name, cx), typed(&program, cx));
    let error = Told::said(&told, format!("{named}\n{runs}\n{}", text_of(&args, cx)), cx).and_then(Result::err).map(|error| failed(error, cx));
    let ready = !named.is_empty() && !runs.is_empty();
    let submit: Act = {
        let (add, args, told, dialog) = (add.clone(), args.clone(), told.clone(), dialog.clone());
        Rc::new(move |window, cx| {
            let command = command_lines(&runs, &text_of(&args, cx));
            let (add, name, dialog, window) = (add.clone(), named.clone(), dialog.clone(), window.window_handle());
            let done = move |(), cx: &mut App| {
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| dialog.close(window, cx));
                });
            };
            Told::save(&told, move |cx| add(name, command, cx), done, cx);
        })
    };
    for field in [&name, &program] {
        let submit = submit.clone();
        let submit = ready.then(|| Rc::new(move |_: String, window: &mut Window, cx: &mut App| submit(window, cx)) as Submit);
        crate::ui::settings::forms::Draft::on_submit(field, submit, cx);
    }
    let cancel = dialog.clone();
    let buttons = div()
        .flex()
        .justify_end()
        .gap(px(8.))
        .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| cancel.close(window, cx)))
        .child(Button::new("add").label("Add agent").disabled(!ready).on_click(move |_, window, cx| submit(window, cx)));
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(Input::new(&name.read(cx).input.clone(), "Name").labelled())
        .child(Input::new(&program.read(cx).input.clone(), "Program").labelled().description("A program on PATH or its full path. It runs without a shell."))
        .child(Textarea::new(&args.read(cx).input.clone(), "Arguments").labelled().description("One argument a line, as written: nothing is quoted or expanded."))
        .children(error)
        .child(buttons)
        .into_any_element()
}
