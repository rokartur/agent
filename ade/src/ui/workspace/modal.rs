//! The settings, the usage, the pull requests and issues, and the bots' lists and forms in a modal over the window (`AppRouteModal.tsx` of T3 Code).
//! Closed, they give the keyboard back to what opened them.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FocusHandle, StyleRefinement, Window};

use super::{Modal, OpenPage, Workspace};
use crate::i18n::tr;
use crate::ui::bots;
use crate::ui::forge;
use crate::ui::kit::modal::modal;
use crate::ui::nav::Page;

impl Workspace {
    /// The modal, not one on its way out.
    pub(super) fn open_modal(&self) -> Option<&Modal> {
        self.modal.as_ref().filter(|modal| modal.open)
    }

    /// Whether a page or the modal lies over the panes.
    pub(crate) fn is_covered(&self) -> bool {
        self.page.is_some() || self.open_modal().is_some()
    }

    /// Another place shows at once: what lies over it goes with no motion.
    pub(super) fn leave_pages(&mut self) {
        (self.page, self.modal) = (None, None);
    }

    pub(super) fn show_modal(&mut self, page: OpenPage, before: Option<FocusHandle>, cx: &mut Context<Self>) {
        // One that takes the place of another goes back to where that was opened, and stands there already.
        let (before, turn) = match self.modal.take().filter(|modal| modal.open) {
            Some(modal) => (modal.before, modal.turn),
            None => (before, self.modals + 1),
        };
        self.modals = turn;
        self.modal = Some(Modal { page, ground: cx.focus_handle(), before, open: true, turn });
    }

    pub(super) fn close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.modal.as_mut().filter(|modal| modal.open) else { return };
        modal.open = false;
        // A field in it writes what was typed as the keyboard leaves it, which happens while the modal goes.
        match (modal.before.take(), &self.page) {
            (Some(before), _) => before.focus(window, cx),
            (None, Some(page)) => page.focus.focus(window, cx),
            (None, None) => self.keyboard = Some("chat".into()),
        }
        cx.notify();
    }

    pub(super) fn modal_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.modal.as_ref()?;
        let name = match &shown.page.page {
            Page::Usage => tr("Usage", cx),
            Page::Forge(..) => tr("Pull requests and issues", cx),
            Page::Bots(place) => bots::place_name(place, cx),
            _ => tr("Settings", cx),
        };
        let (open, turn, this) = (shown.open, shown.turn, cx.weak_entity());
        let page = shown.page.view.clone().cached(StyleRefinement::default().size_full());
        let ground = shown.ground.clone();
        let forge = shown.page.view.clone().downcast::<forge::ForgePage>().ok();
        let close = move |window: &mut Window, cx: &mut gpui_kit::App| {
            // A press that missed the panel would lose an issue or an edit half written.
            if forge.as_ref().is_some_and(|page| page.read(cx).is_unsaved(cx)) {
                return;
            }
            let _ = this.update(cx, |workspace, cx| workspace.close_modal(window, cx));
        };
        let view = modal(("modal", turn), name, open, &ground, page, close, window, cx);
        if view.is_none() {
            // After this frame, so that its fields still hear that the keyboard left them.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, |workspace, cx| {
                    if workspace.modal.take_if(|modal| !modal.open && modal.turn == turn).is_some() {
                        // The web pages below come back.
                        cx.notify();
                    }
                });
            });
        }
        view
    }
}
