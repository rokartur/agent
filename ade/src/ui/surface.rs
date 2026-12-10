//! A shown Session: its thread and composer, built once for the chat and for a lane. The chat adds its chrome (title
//! bar, diff, files), a lane its dock tab.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use crate::session::Session;
use crate::ui::composer::Composer;
use crate::ui::thread::{ThreadEvent, ThreadView};

pub struct Surface {
    pub session: Entity<Session>,
    pub thread: Entity<ThreadView>,
    pub composer: Entity<Composer>,
    _draft: Subscription,
}

impl Surface {
    /// Shows `session` until `hide`: the composer follows the thread's scroll, a thread's "edit this prompt" fills it.
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Surface>) -> Surface {
        let tool_calls = session.read(cx).settings().tool_calls;
        let thread = cx.new(|cx| ThreadView::new(session.clone(), tool_calls, window, cx));
        let composer = cx.new(|cx| Composer::new(session.clone(), window, cx));
        let scroller = thread.read(cx).scroller.clone();
        composer.update(cx, |composer, cx| composer.follow(&scroller, cx));
        session.update(cx, |session, cx| session.set_visible(true, cx));
        let draft = cx.subscribe_in(&thread, window, |surface, _, event: &ThreadEvent, window, cx| {
            if let ThreadEvent::Draft(text) = event {
                surface.composer.update(cx, |composer, cx| composer.set_draft(text.clone(), window, cx));
            }
        });
        Surface { session, thread, composer, _draft: draft }
    }

    /// Saves the draft and hides the session, when another takes its place or its lane closes.
    pub fn hide(&mut self, cx: &mut Context<Surface>) {
        let draft = self.composer.read(cx).input.read(cx).value().to_string();
        self.session.update(cx, |session, cx| {
            if session.meta.draft != draft {
                session.update_meta(|meta| meta.draft = draft, cx);
            }
            session.set_visible(false, cx);
        });
    }

    /// Reads the settings in effect for the session's project again into the thread and the composer.
    pub fn refresh_settings(&mut self, cx: &mut Context<Surface>) {
        let settings = self.session.read(cx).settings();
        self.composer.update(cx, |composer, cx| composer.set_enter_sends(settings.enter_sends, cx));
        self.thread.update(cx, |thread, cx| thread.set_tool_calls(settings.tool_calls, cx));
    }
}

impl Render for Surface {
    fn render(&mut self, _: &mut Window, _: &mut Context<Surface>) -> impl IntoElement {
        v_flex().size_full().child(div().flex_1().min_h_0().child(self.thread.clone())).child(self.composer.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::{AppContext as _, TestAppContext};

    use super::Surface;
    use crate::session::Session;
    use crate::store::Store;

    #[gpui_kit::test]
    fn hide_saves_the_draft_and_the_next_surface_of_the_session_shows_it(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-surface-hide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let session = cx.new(|cx| Session::open(store.clone(), Session::new_meta("/p", Vec::new()), cx).unwrap());
        let window = cx.add_window(|window, cx| Surface::new(session.clone(), window, cx));
        window
            .update(cx, |surface, window, cx| {
                surface.composer.update(cx, |composer, cx| composer.set_draft("half a thought".into(), window, cx));
                assert!(session.read(cx).visible());
                surface.hide(cx);
            })
            .unwrap();
        session.read_with(cx, |session, _| {
            assert_eq!(session.meta.draft, "half a thought");
            assert!(!session.visible());
        });
        let id = session.read_with(cx, |session, _| session.meta.id.clone());
        assert_eq!(store.borrow().session(&id).unwrap().draft, "half a thought");
        let again = cx.add_window(|window, cx| Surface::new(session.clone(), window, cx));
        again.update(cx, |surface, _, cx| assert_eq!(surface.composer.read(cx).input.read(cx).value().as_ref(), "half a thought")).unwrap();
    }
}
