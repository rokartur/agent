//! The undo of what was done last, five seconds beside the footer's buttons (`SidebarThreadUndoNotice.tsx`).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Role, SharedString, Task, Window, base, div, px};

use super::{Sidebar, Sidebars};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query;
use crate::ui::icons::icon;
use crate::ui::kit::{focus_ring, focus_visible, tooltip};
use crate::ui::{data, keys};

/// How long an undo is offered, and a discarded draft waits for it before its session is deleted.
pub const LASTS: Duration = Duration::from_millis(5000);

pub type Revert = Rc<dyn Fn(&mut Window, &mut App) -> Task<Result<(), String>>>;

/// What was done and how to take it back; without `revert` it only tells.
#[derive(Clone)]
pub struct Undo {
    /// `Settled,` or `Archived 3,` before the button.
    pub summary: SharedString,
    /// The whole sentence, for a screen reader and the pointer.
    pub message: SharedString,
    /// On a line of its own: beside the footer's buttons its text may have no room.
    pub line: bool,
    pub revert: Option<Revert>,
}

impl Undo {
    pub fn of(action: &str, count: usize, revert: Revert) -> Undo {
        Undo {
            summary: if count == 1 { format!("{action},") } else { format!("{action} {count},") }.into(),
            message: format!("{action} {count} {}.", if count == 1 { "thread" } else { "threads" }).into(),
            line: false,
            revert: Some(revert),
        }
    }
}

pub struct Offered {
    pub undo: Undo,
    /// Tells it from the one that replaces it.
    key: usize,
    busy: bool,
    error: Option<SharedString>,
    _gone: Task<()>,
}

/// Offers an undo in the sidebar of the window, in place of the last one.
pub fn offer(undo: Undo, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    if let Some(sidebar) = cx.default_global::<Sidebars>().0.get(&id).cloned() {
        let _ = sidebar.update(cx, |sidebar, cx| sidebar.offer(undo, window, cx));
    }
}

impl Sidebar {
    pub fn offer(&mut self, undo: Undo, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.undo.as_ref().map_or(0, |last| last.key + 1);
        let gone = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(LASTS).await;
            let _ = this.update_in(cx, |sidebar, window, cx| sidebar.forget_undo(key, window, cx));
        });
        keys::offer_undo(window, undo.revert.is_some(), cx);
        self.undo = Some(Offered { undo, key, busy: false, error: None, _gone: gone });
        cx.notify();
    }

    fn forget_undo(&mut self, key: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.undo.as_ref().is_some_and(|undo| undo.key == key) {
            self.undo = None;
            keys::offer_undo(window, false, cx);
            cx.notify();
        }
    }

    /// The key: the notice is gone first, so that another press does not undo it twice.
    pub fn undo_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(revert) = self.undo.as_ref().and_then(|offered| offered.undo.revert.clone()) else { return false };
        self.undo = None;
        keys::offer_undo(window, false, cx);
        cx.notify();
        let reverted = revert(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let reverted = reverted.await;
            let _ = this.update(cx, |sidebar, cx| {
                match reverted {
                    Ok(()) => sidebar.reverted(cx),
                    Err(error) => sidebar.message = format!("Undo failed: {error}").into(),
                }
                cx.notify();
            });
        })
        .detach();
        true
    }

    fn press_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offered) = self.undo.as_mut().filter(|offered| !offered.busy) else { return };
        let Some(revert) = offered.undo.revert.clone() else { return };
        offered.busy = true;
        let key = offered.key;
        cx.notify();
        let reverted = revert(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let reverted = reverted.await;
            let _ = this.update_in(cx, |sidebar, window, cx| {
                match reverted {
                    Ok(()) => {
                        sidebar.forget_undo(key, window, cx);
                        sidebar.reverted(cx);
                    }
                    Err(error) => {
                        if let Some(offered) = sidebar.undo.as_mut().filter(|offered| offered.key == key) {
                            (offered.busy, offered.error) = (false, Some(format!("Undo failed: {error}").into()));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Archiving and its undo also change whether the thread can fork or open a side chat.
    pub fn reverted(&mut self, cx: &mut Context<Self>) {
        for key in [data::SIDEBAR, data::VIEWS, data::SESSIONS, "branch-options"] {
            query::invalidate(key, cx);
        }
    }

    /// Whether the notice needs a line of its own in the footer.
    pub fn undo_has_line(&self) -> bool {
        self.undo.as_ref().is_some_and(|offered| offered.undo.line || offered.error.is_some())
    }

    pub fn undo_notice(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let offered = self.undo.as_ref()?;
        let focus = window.use_keyed_state("undo-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., -2., cx));
        let look = look(cx);
        let (foreground, over) = (look.foreground, super::marks::tones(cx).hover);
        let message = offered.undo.message.clone();
        let says = div().id("undo-text").min_w_0().truncate().child(offered.error.clone().unwrap_or_else(|| offered.undo.summary.clone()));
        let button = offered.undo.revert.is_some().then(|| {
            let button = base::Button::new("undo")
                .track_focus(&focus)
                .accessibility_label(tr("Undo", cx))
                .disabled(offered.busy)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .h(px(24.))
                .px(px(6.))
                .rounded(radius::SM)
                .text_color(foreground)
                .hover(move |button| button.bg(over))
                .on_click(cx.listener(|sidebar, _, window, cx| sidebar.press_undo(window, cx)))
                .child(icon("undo-2", 14.))
                .child(tr("Undo", cx))
                .children(ring);
            let button = text(button, 500, 12., 16.);
            match keys::hint("ade::UndoThreadChange", cx) {
                Some(keys) => tooltip::tip(button, tr_with("Undo ({keys})", &[("keys", &keys)], cx)).into_any_element(),
                None => button.into_any_element(),
            }
        });
        let notice = div().flex().items_center().gap(px(4.)).min_w_0().text_color(look.text_secondary);
        let notice = if self.undo_has_line() { notice.w_full().justify_between().pl(px(8.)) } else { notice.flex_1().justify_center() };
        // The live region is the notice itself, read as a whole when it comes.
        let live = div().id("undo-notice").role(Role::Status).aria_label(message.clone()).flex().items_center().gap(px(4.)).min_w_0().child(tooltip::tip(says, message));
        Some(text(notice, 400, 12., 16.).data("class", "sb-undo").child(live).children(button))
    }
}
