//! What a tab shows: `open` makes the view of an `ade_core::layout::Tab`, and the panes draw its title and icon.

use ade_core::layout::Tab;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, FocusHandle, SharedString, Task, Window, div};

/// An open tab.
#[derive(Clone)]
pub struct TabView {
    pub view: AnyView,
    pub focus: FocusHandle,
    /// Its title now; read on every draw of the tab strip.
    pub title: std::rc::Rc<dyn Fn(&App) -> SharedString>,
    /// Its Lucide name.
    pub icon: &'static str,
    /// Asked before it closes; false keeps it open.
    pub may_close: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App) -> Task<bool>>>,
}

/// The view of `tab` for session `owner`, the one the chat shows.
pub fn open(tab: &Tab, owner: Option<&str>, _: &mut Window, cx: &mut App) -> TabView {
    let title = SharedString::from(format!("{tab:?}"));
    let view = cx.new(|cx| Unbuilt { title: title.clone(), owner: owner.map(Into::into), focus: cx.focus_handle() });
    let focus = view.read(cx).focus.clone();
    TabView { view: view.into(), focus, title: std::rc::Rc::new(move |_| title.clone()), icon: "panel-top", may_close: None }
}

/// A tab whose area is not ported yet.
struct Unbuilt {
    title: SharedString,
    owner: Option<SharedString>,
    focus: FocusHandle,
}

impl Render for Unbuilt {
    fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus).size_full().child(self.title.clone()).children(self.owner.clone())
    }
}
