//! New session without a project in view (`onboarding-new-session.tsx`): the projects, with No project among them, and
//! a search. Picking one starts a session in its folder; Escape or closing creates nothing.

use std::rc::Rc;

use ade_host::projects::ProjectEntry;
use gpui_kit::prelude::*;
use gpui_kit::{App, Focusable as _, SharedString, Window, px};

use super::model::{NewSessionEntry, new_session_entries};
use crate::query::Held;
use crate::ui::data;
use crate::ui::kit::command_palette::{CommandPalette, Event, Item, Rows};
use crate::ui::kit::dialog::{Dialog, Handle, Initial};
use crate::ui::nav::{Go, go};

const LOADING: &str = "new-session:loading";
const FAILED: &str = "new-session:failed";

fn entries(list: &Held<Vec<ProjectEntry>>, cx: &App) -> Vec<NewSessionEntry> {
    let projects = list.data(cx).map_or(&[][..], |projects| projects.as_slice());
    new_session_entries(projects.iter().map(|project| (project.name.as_str(), project.path.as_str())))
}

/// What the menu lists: that the projects are being read or could not be, then the projects.
fn items(list: &Held<Vec<ProjectEntry>>, cx: &App) -> Vec<Item> {
    let status = match (list.data(cx), list.error(cx)) {
        (_, Some(error)) => Some(Item::new(FAILED, "Could not read projects").description(Some(format!("{error} Choose to try again."))).pinned()),
        (None, None) => Some(Item::new(LOADING, "Reading projects…").pinned()),
        _ => None,
    };
    let row = |entry: NewSessionEntry| Item::new(entry.id, entry.label).description(Some(entry.description)).keywords(entry.keywords).group("Projects");
    status.into_iter().chain(entries(list, cx).into_iter().map(row)).collect()
}

/// Asks for the project of a new session (`NewSessionProjectMenu`).
pub fn choose_project(window: &mut Window, cx: &mut App) {
    let list = data::projects(cx);
    let palette = cx.new(|cx| CommandPalette::new(Rows::Plain, "Search projects", window, cx));
    palette.update(cx, |palette, cx| palette.set_items(items(&list, cx), cx));
    let shown = palette.clone();
    let dialog = Dialog::new(move |_: &Handle, _: &mut Window, _: &mut App| shown.clone())
        .name("New session in…")
        .initial_focus(Initial::This(palette.focus_handle(cx)))
        .w(px(576.))
        .max_w(window.viewport_size().width * 0.9);
    let hears = Rc::new([
        cx.observe(&*list, { let (list, palette) = (list.clone(), palette.downgrade()); move |_, cx| {
            let items = items(&list, cx);
            let _ = palette.update(cx, |palette, cx| palette.set_items(items, cx));
        } }),
    ]);
    let handle = dialog.on_close(move |_, _| drop(hears.clone())).open(window, cx);
    window
        .subscribe(&palette, cx, move |_, event: &Event, window, cx| match event {
            Event::Choose(id) if id == LOADING => {}
            Event::Choose(id) if id == FAILED => list.update(cx, |list, cx| list.refetch(cx)),
            Event::Choose(id) => {
                let Some(entry) = entries(&list, cx).into_iter().find(|entry| *id == SharedString::from(entry.id.clone())) else { return };
                handle.close(window, cx);
                go(Go::New { project: Some(entry.path), command: None }, window, cx);
            }
            Event::Close => handle.close(window, cx),
            Event::Query(_) | Event::Back => {}
        })
        .detach();
}
