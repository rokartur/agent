//! A lane: another session's surface as a column of the center, beside the main chat. The window title, the diff, the
//! files and the terminals stay with the main chat's session.

use gpui_kit::component::dock::{BasePanel, DockArea, Panel, PanelEvent, PanelId, PanelInfo, PanelState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::*;

use crate::ui::arc::{self, Variant};
use crate::ui::dock::{self, LANE};
use crate::ui::surface::Surface;
use crate::ui::term::Terminals;

pub struct Lane {
    pub surface: Entity<Surface>,
    /// The dock its close button takes it out of.
    dock: WeakEntity<DockArea>,
    /// The window's terminals, which run the quick commands of its `+` menu.
    pub terminals: WeakEntity<Terminals>,
    /// The session's title and folder as last drawn: the tab redraws when they change, not on every streamed chunk.
    title: SharedString,
    cwd: String,
    _retitle: Subscription,
    /// What the window listens to on the surface; they end with the lane.
    _watched: Vec<Subscription>,
}

impl Lane {
    /// Shows `surface` until the lane leaves the dock.
    pub fn new(surface: Entity<Surface>, dock: WeakEntity<DockArea>, terminals: WeakEntity<Terminals>, watched: Vec<Subscription>, cx: &mut Context<Lane>) -> Lane {
        let session = surface.read(cx).session.clone();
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
        Lane { surface, dock, terminals, title, cwd, _retitle: retitle, _watched: watched }
    }

    pub fn id<'a>(&self, cx: &'a App) -> &'a str {
        &self.surface.read(cx).session.read(cx).meta.id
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
        self.surface.update(cx, |surface, cx| surface.hide(cx));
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
        self.surface.read(cx).composer.read(cx).input.read(cx).focus_handle(cx)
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
            .child(div().flex_1().min_h_0().child(self.surface.clone()))
    }
}
