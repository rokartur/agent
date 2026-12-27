//! The list of threads with the bots, its search, menus and tools (`sidebar*.ts*`, `streams.tsx`, `update-pill.tsx`).

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, FocusHandle, Focusable, Pixels, Point, SharedString, Task, Window};

use super::keys::Command;

/// Renames the thread in the title bar, in place.
pub type Rename = Rc<dyn Fn(&mut Window, &mut App)>;

/// A thread on its way in a drag, for whoever lets one land.
#[derive(Clone, Debug, PartialEq)]
pub struct Carried {
    pub id: String,
    pub title: String,
}

pub type Revert = Rc<dyn Fn(&mut Window, &mut App) -> Task<Result<(), String>>>;

/// What was done and how to take it back; without `revert` it only tells.
#[derive(Clone)]
pub struct Undo {
    pub summary: SharedString,
    pub message: SharedString,
    /// On a line of its own: beside the footer's buttons its text may have no room.
    pub line: bool,
    pub revert: Option<Revert>,
}

/// Offers an undo in the sidebar of the window, in place of the last one.
pub fn offer(_undo: Undo, _: &mut Window, _: &mut App) {}

pub struct Sidebar {
    focus: FocusHandle,
}

impl Sidebar {
    pub fn new(_: &mut Window, cx: &mut Context<Sidebar>) -> Sidebar {
        Sidebar { focus: cx.focus_handle() }
    }

    /// A command about the thread in front or the list: the next one, pin, settle, undo, jump. False when it has nothing
    /// to act on.
    pub fn run(&mut self, _command: &Command, _: &mut Window, _: &mut Context<Sidebar>) -> bool {
        false
    }

    /// The thread below `id` in the list, for a message sent with "and go to the next".
    pub fn after(&self, _id: &str, _: &App) -> Option<String> {
        None
    }

    /// Opens the thread's menu at `at`: under its title, or for a right click on the title bar. False without one.
    pub fn open_menu(&mut self, _id: &str, _at: Point<Pixels>, _title: bool, _rename: Rename, _: &mut Window, _: &mut Context<Sidebar>) -> bool {
        false
    }

    pub fn close_menu(&mut self, _: &mut Window, _: &mut Context<Sidebar>) {}
}

impl Focusable for Sidebar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Sidebar>) -> impl IntoElement {
        super::unbuilt::note("The sidebar", cx).track_focus(&self.focus)
    }
}
