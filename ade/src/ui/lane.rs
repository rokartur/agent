//! A lane: another session's thread and composer as a column of the center, beside the main chat. The window title,
//! the diff, the files and the terminals stay with the main chat's session.

use gpui_kit::component::dock::{BasePanel, DockArea, Panel, PanelEvent, PanelId, PanelInfo, PanelState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::*;

use crate::session::Session;
use crate::ui::arc::{self, Variant};
use crate::ui::composer::Composer;
use crate::ui::dock::{self, LANE};
use crate::ui::term::Terminals;
use crate::ui::thread::{ThreadEvent, ThreadView};

pub struct Lane {
    pub session: Entity<Session>,
    pub thread: Entity<ThreadView>,
    pub composer: Entity<Composer>,
    /// The dock its close button takes it out of.
    dock: WeakEntity<DockArea>,
    /// The window's terminals, which run the quick commands of its `+` menu.
    pub terminals: WeakEntity<Terminals>,
    /// The session's title and folder as last drawn: the tab redraws when they change, not on every streamed chunk.
    title: SharedString,
    cwd: String,
    _subscriptions: [Subscription; 2],
}

impl Lane {
    /// Shows `session` until the lane leaves the dock.
    pub fn new(session: Entity<Session>, dock: WeakEntity<DockArea>, terminals: WeakEntity<Terminals>, window: &mut Window, cx: &mut Context<Lane>) -> Lane {
        let tool_calls = session.read(cx).settings().tool_calls;
        let thread = cx.new(|cx| ThreadView::new(session.clone(), tool_calls, window, cx));
        let composer = cx.new(|cx| Composer::new(session.clone(), window, cx));
        let scroller = thread.read(cx).scroller.clone();
        composer.update(cx, |composer, cx| composer.follow(&scroller, cx));
        session.update(cx, |session, cx| session.set_visible(true, cx));
        let drafts = cx.subscribe_in(&thread, window, |lane, _, event: &ThreadEvent, window, cx| {
            if let ThreadEvent::Draft(text) = event {
                lane.composer.update(cx, |composer, cx| composer.set_draft(text.clone(), window, cx));
            }
        });
        let retitle = cx.observe(&session, |lane, session, cx| {
            let meta = &session.read(cx).meta;
            let title: SharedString = crate::ui::sidebar::title(meta).into();
            if title != lane.title || meta.cwd != lane.cwd {
                (lane.title, lane.cwd) = (title, meta.cwd.clone());
                cx.notify();
            }
        });
        let meta = &session.read(cx).meta;
        let (title, cwd) = (crate::ui::sidebar::title(meta).into(), meta.cwd.clone());
        Lane { session, thread, composer, dock, terminals, title, cwd, _subscriptions: [drafts, retitle] }
    }

    pub fn id<'a>(&self, cx: &'a App) -> &'a str {
        &self.session.read(cx).meta.id
    }

    /// Saves the draft and hides the session, as the chat does when it shows another.
    pub fn hide(&self, cx: &mut App) {
        let draft = self.composer.read(cx).input.read(cx).value().to_string();
        self.session.update(cx, |session, cx| {
            if session.meta.draft != draft {
                session.update_meta(|meta| meta.draft = draft, cx);
            }
            session.set_visible(false, cx);
        });
    }
}

impl BasePanel for Lane {
    fn panel_name(&self) -> &'static str {
        LANE
    }

    /// The tab's own close button closes it; the dock's would sit in an ellipsis menu.
    fn closable(&self, _: &App) -> bool {
        false
    }

    /// A lane does not pop out, so leaving the dock is closing.
    fn on_removed(&mut self, _: &mut Window, cx: &mut Context<Lane>) {
        self.hide(cx);
    }

    fn dump(&self, cx: &App) -> PanelState {
        PanelState { info: PanelInfo::panel(serde_json::json!({ "session": self.id(cx) })), ..PanelState::new(LANE) }
    }
}

impl Panel for Lane {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Lane>) -> impl IntoElement {
        let id = self.id(cx).to_string();
        let (dock, lane) = (self.dock.clone(), cx.entity().downgrade());
        let (area, panel, menu_id) = (self.dock.clone(), PanelId::from(cx.entity_id()), id.clone());
        h_flex()
            .id(SharedString::from(format!("lane-title-{id}")))
            .test_support()
            .gap_1()
            .child(div().max_w(px(240.)).truncate().child(self.title.clone()))
            .child(arc::icon_button(SharedString::from(format!("close-lane-{id}")), Variant::Ghost, IconName::Close, "Close lane").on_click(move |_, window, cx| {
                cx.stop_propagation();
                if let (Some(dock), Some(lane)) = (dock.upgrade(), lane.upgrade()) {
                    dock.update(cx, |dock, cx| dock.remove_panel(lane, window, cx));
                }
            }))
            .context_menu(move |menu, _, cx| dock::tab_menu(menu, &area, panel, &menu_id, cx))
    }

    fn title_suffix(&mut self, _: &mut Window, cx: &mut Context<Lane>) -> Option<impl IntoElement> {
        Some(dock::new_tab_button(&format!("lane-{}", self.id(cx)), self.terminals.clone(), &self.focus_handle(cx)))
    }
}

impl EventEmitter<PanelEvent> for Lane {}

impl Focusable for Lane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.read(cx).input.read(cx).focus_handle(cx)
    }
}

impl Render for Lane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Lane>) -> impl IntoElement {
        let id = self.id(cx).to_string();
        v_flex()
            .id(SharedString::from(format!("lane-{id}")))
            .test_support()
            .size_full()
            .child(div().px_2().child(dock::subtitle(&format!("lane-{id}"), &self.cwd, None, cx)))
            .child(div().flex_1().min_h_0().child(self.thread.clone()))
            .child(self.composer.clone())
    }
}
