//! The Overview tab of the right panel: the timeline of a subagent the thread opened.

use gpui_kit::component::{ActiveTheme as _, IconName};
use gpui_kit::*;

use crate::ui::arc;
use crate::ui::thread::ThreadView;

pub struct Overview {
    thread: Entity<ThreadView>,
    /// The subagent call whose timeline shows.
    subagent: Option<String>,
    _thread: Subscription,
}

impl Overview {
    pub fn new(thread: Entity<ThreadView>, cx: &mut Context<Overview>) -> Overview {
        let observed = cx.observe(&thread, |_, _, cx| cx.notify());
        Overview { thread, subagent: None, _thread: observed }
    }

    /// Follows the thread a surface shows, its subagent closed.
    pub fn set_thread(&mut self, thread: Entity<ThreadView>, cx: &mut Context<Overview>) {
        self._thread = cx.observe(&thread, |_, _, cx| cx.notify());
        (self.thread, self.subagent) = (thread, None);
        cx.notify();
    }

    pub fn show_subagent(&mut self, thread: Entity<ThreadView>, id: String, cx: &mut Context<Overview>) {
        self.set_thread(thread, cx);
        self.subagent = Some(id);
    }

    #[cfg(test)]
    pub fn subagent(&self) -> Option<&str> {
        self.subagent.as_deref()
    }
}

impl Render for Overview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Overview>) -> impl IntoElement {
        let timeline = self.subagent.as_deref().and_then(|id| self.thread.read(cx).render_timeline(id, cx));
        let content = timeline.unwrap_or_else(|| arc::EmptyState::new("overview-empty", IconName::Bot, "No subagent open").description("Open a subagent card in the thread.").into_any_element());
        div().id("overview").size_full().overflow_y_scroll().bg(cx.theme().background).child(content)
    }
}
