//! What a tab shows: `open` makes the view of an `ade_core::layout::Tab`. The panes draw its title and place it; every
//! area gives its views a `TabContent`.

use std::rc::Rc;

use ade_core::layout::Tab;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, Entity, FocusHandle, Focusable, SharedString, Window};

use super::keys::Command;
use super::nav::{DiffRequest, Forge, Insert, OpenFile};
use super::{browser, device, diff, files, forge, terminal, thread};

/// What the window asks of an open tab.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// For the composer of a conversation; one that still reads its records keeps it until they are there.
    Insert(Insert),
    /// Takes the keyboard into the composer once the conversation is there.
    Focus,
    Browse {
        url: String,
        remember: bool,
    },
    Mute(bool),
    File(OpenFile),
    Diff(DiffRequest),
    Subagent {
        call: String,
        automatic: bool,
    },
    Linked(Forge, u64),
    /// A command of the keymap that is the tab's own: finding, forking or stepping through a conversation, its effort.
    Command(Command),
}

/// A place F6 stops at.
pub struct Area {
    pub within: FocusHandle,
    /// What takes the keyboard when nothing in the area had it before; None is its first control.
    pub first: Option<FocusHandle>,
}

/// What the window shows of a tab beside its content. The view keeps it in an entity of its own, so that the strip
/// draws again for a new title and not for each frame of the content.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// None shows the title its kind has.
    pub title: Option<SharedString>,
    /// None shows the icon its kind has.
    pub icon: Option<&'static str>,
    /// What the title says under the pointer: a file's path, a terminal's folder.
    pub tip: Option<SharedString>,
    /// An agent works in this terminal.
    pub working: bool,
    /// A program runs in this terminal; closing it asks first.
    pub running: bool,
    pub audible: bool,
    pub muted: bool,
    /// The address of a browser tab, for a copy of it and for bringing it back.
    pub location: Option<String>,
    /// What a screen reader says about a conversation's turn, for the window's title; None while it is idle.
    pub reader: Option<SharedString>,
}

pub trait TabContent: Render + Focusable {
    /// Its status, None for one that never has any.
    fn status(&self) -> Option<Entity<Status>> {
        None
    }

    /// False when it cannot do it, or cannot now.
    fn ask(&mut self, _ask: Ask, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Where F6 stops in it; none is the tab as a whole.
    fn areas(&self, _cx: &App) -> Vec<Area> {
        Vec::new()
    }

    /// It comes to the front of its group or goes behind another tab; a hidden one draws nothing and may rest.
    fn show(&mut self, _shown: bool, _window: &mut Window, _cx: &mut Context<Self>) {}
}

/// An open tab, whatever its view is.
pub trait Handle {
    fn view(&self) -> AnyView;
    fn focus(&self, cx: &App) -> FocusHandle;
    fn status(&self, cx: &App) -> Option<Entity<Status>>;
    fn ask(&self, ask: Ask, window: &mut Window, cx: &mut App) -> bool;
    fn areas(&self, cx: &App) -> Vec<Area>;
    fn show(&self, shown: bool, window: &mut Window, cx: &mut App);
}

impl<V: TabContent> Handle for Entity<V> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.focus_handle(cx)
    }

    fn status(&self, cx: &App) -> Option<Entity<Status>> {
        self.read(cx).status()
    }

    fn ask(&self, ask: Ask, window: &mut Window, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.ask(ask, window, cx))
    }

    fn areas(&self, cx: &App) -> Vec<Area> {
        self.read(cx).areas(cx)
    }

    fn show(&self, shown: bool, window: &mut Window, cx: &mut App) {
        self.update(cx, |view, cx| view.show(shown, window, cx));
    }
}

pub type TabView = Rc<dyn Handle>;

/// The view of `tab`. `session` is the one it works in: the chat's for the chat and the panes that follow it, its own
/// for a lane, a file or a panel of a conversation, the one it was opened for of a terminal. None is a window without
/// sessions, where only a browser and a terminal have something to show.
pub fn open(tab: &Tab, session: Option<&str>, window: &mut Window, cx: &mut App) -> Option<TabView> {
    let of = session.map(str::to_string);
    Some(match tab {
        Tab::Terminal { terminal: id } => Rc::new(cx.new(|cx| terminal::Terminal::new(id.clone(), of, window, cx))),
        Tab::Browser { .. } => Rc::new(cx.new(|cx| browser::Browser::new(tab.clone(), of, window, cx))),
        _ => return of_session(tab, of?, window, cx),
    })
}

fn of_session(tab: &Tab, session: String, window: &mut Window, cx: &mut App) -> Option<TabView> {
    Some(match tab {
        Tab::Chat => Rc::new(cx.new(|cx| thread::Thread::new(session, false, window, cx))),
        Tab::Lane { .. } => Rc::new(cx.new(|cx| thread::Thread::new(session, true, window, cx))),
        Tab::Diff => Rc::new(cx.new(|cx| diff::Diff::new(session, false, window, cx))),
        Tab::ReviewDiff { .. } => Rc::new(cx.new(|cx| diff::Diff::new(session, true, window, cx))),
        Tab::Files => Rc::new(cx.new(|cx| files::Files::new(session, None, window, cx))),
        Tab::File { document: true, path, .. } => Rc::new(cx.new(|cx| files::Document::new(session, path.clone(), window, cx))),
        Tab::File { .. } => Rc::new(cx.new(|cx| files::Files::new(session, Some(tab.clone()), window, cx))),
        Tab::Overview => Rc::new(cx.new(|cx| thread::Overview::new(session, window, cx))),
        Tab::Subagents { .. } => Rc::new(cx.new(|cx| thread::Subagents::new(session, window, cx))),
        Tab::PullRequest { .. } => Rc::new(cx.new(|cx| forge::PullRequestPanel::new(session, window, cx))),
        Tab::LinkedItems { .. } => Rc::new(cx.new(|cx| forge::LinkedItems::new(session, window, cx))),
        Tab::Device { .. } => Rc::new(cx.new(|cx| device::Device::new(session, false, window, cx))),
        Tab::Terminal { .. } | Tab::Browser { .. } => return None,
    })
}
