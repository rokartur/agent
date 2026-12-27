//! Where a window can go. A view anywhere in a window says so with `go`; the window's root does it.

use std::collections::HashMap;
use std::rc::Rc;

use ade_core::layout::Tab;
use gpui_kit::{App, Global, Window, WindowId};
use serde_json::Value;

/// The pages that take the place of the panes.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// The settings, at a section or a row: `agents`, `appearance#theme`.
    Settings(String),
    Projects,
    Activity,
    Usage,
    Workflows,
    Forge,
    Bots,
    Appearance,
    /// With what its link asks for.
    Environments(Value),
    About,
    ConnectAgent,
    /// The request to answer, None for the latest.
    ApproveAgent(Option<String>),
    /// The first run, or a step of it.
    Welcome(Value),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    /// The chat shows this session.
    Session(String),
    /// Shows a tab, in the place its kind has or where it already is.
    Tab(Tab),
    /// Shows a tab in the center, beside the chat.
    Beside(Tab),
    CloseTab(Tab),
    Page(Page),
    /// Leaves the page for the panes.
    Panes,
    Back,
    Forward,
    /// Starts a session, in this project or the one shown.
    NewSession(Option<String>),
    AddProject,
    /// The command palette, with this text in it.
    Palette(String),
}

type Handler = Rc<dyn Fn(Go, &mut Window, &mut App)>;

#[derive(Default)]
struct Roots(HashMap<WindowId, Handler>);

impl Global for Roots {}

/// The window's root goes where its views ask.
pub fn serve(window: &Window, cx: &mut App, handler: impl Fn(Go, &mut Window, &mut App) + 'static) {
    let id = window.window_handle().window_id();
    cx.default_global::<Roots>().0.insert(id, Rc::new(handler));
}

/// Goes there after the running handler: a view may ask from inside its own update.
pub fn go(to: Go, window: &mut Window, cx: &mut App) {
    let Some(handler) = cx.default_global::<Roots>().0.get(&window.window_handle().window_id()).cloned() else { return };
    window.defer(cx, move |window, cx| handler(to, window, cx));
}
