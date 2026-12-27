//! The page an agent wants seen, in a small window over the chat (`floating-browser.tsx`). Its address never enters the
//! workspace's history, and the native view stays while the window moves or grows.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, FocusHandle, Focusable, Role, Subscription, Window, div, px};

use super::agents::{self, Agents};
use super::tab::Browser;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::dock::layout::{agent_tab, tab_key};
use crate::ui::nav::{self, Go, Shown, go};
use crate::ui::tabs::TabContent as _;
use crate::ui::terminal::find::tool;

pub struct Floating {
    agent: Option<String>,
    page: Entity<Browser>,
    left: bool,
    expanded: bool,
    shown: Entity<Shown>,
    _changes: [Subscription; 3],
}

impl Floating {
    pub fn new(session: String, url: String, agent: Option<String>, window: &mut Window, cx: &mut Context<Floating>) -> Floating {
        cx.default_global::<Agents>().floating = Some(agent.clone());
        let page = cx.new(|cx| Browser::floating(session, url, agent.clone(), window, cx));
        let shown = nav::shown(window, cx);
        let changes = [
            cx.observe_in(&shown, window, |this, _, window, cx| this.stay(window, cx)),
            cx.observe_global_in::<Agents>(window, |this, window, cx| this.stay(window, cx)),
            cx.on_release(|this, cx| {
                // Another one may have taken its place already.
                let agents = cx.default_global::<Agents>();
                if agents.floating.as_ref() == Some(&this.agent) {
                    agents.floating = None;
                }
            }),
        ];
        Floating { agent, page, left: false, expanded: false, shown, _changes: changes }
    }

    /// It goes once its agent's tab closed or shows in the dock.
    fn stay(&mut self, window: &mut Window, cx: &mut Context<Floating>) {
        cx.notify();
        let Some(id) = &self.agent else { return };
        let docked = |tab: &super::api::AgentTab| self.shown.read(cx).front.contains(&tab_key(&agent_tab(&tab.tab, &tab.profile)));
        if agents::tab(id, cx).is_none_or(|tab| docked(&tab)) {
            go(Go::FloatPage(None), window, cx);
        }
    }

    fn dock(&mut self, window: &mut Window, cx: &mut Context<Floating>) {
        if let Some(tab) = self.agent.as_deref().and_then(|id| agents::tab(id, cx)) {
            go(Go::Tab(agent_tab(&tab.tab, &tab.profile)), window, cx);
        }
    }
}

impl Focusable for Floating {
    fn focus_handle(&self, cx: &gpui_kit::App) -> FocusHandle {
        self.page.focus_handle(cx)
    }
}

impl Render for Floating {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Floating>) -> impl IntoElement {
        let covered = self.shown.read(cx).covered;
        self.page.update(cx, |page, cx| {
            if page.is_front() == covered {
                page.show(!covered, window, cx);
            }
        });
        if covered {
            return div().into_any_element();
        }
        let view = window.viewport_size();
        let (width, height) = (f32::from(view.width) - 32., f32::from(view.height) - 80.);
        let (width, height) = if self.expanded { (width, height) } else { (width.min(512.), height.min(448.)) };
        let look = look(cx);
        let (border, background, secondary) = (look.border, look.background, look.text_secondary);
        let name = tr("Floating browser preview", cx);
        let side = (!self.expanded).then(|| {
            tool("side", tr(if self.left { "Move preview right" } else { "Move preview left" }, cx), if self.left { "arrow-right" } else { "arrow-left" }, window, cx).on_click(cx.listener(
                |this, _, _, cx| {
                    this.left = !this.left;
                    cx.notify();
                },
            ))
        });
        let size = tool("size", tr(if self.expanded { "Reduce preview" } else { "Expand preview" }, cx), if self.expanded { "minimize" } else { "maximize" }, window, cx).on_click(cx.listener(
            |this, _, _, cx| {
                this.expanded = !this.expanded;
                cx.notify();
            },
        ));
        let dock = self.agent.is_some().then(|| tool("dock", tr("Open in right panel", cx), "panel-right", window, cx).on_click(cx.listener(|this, _, window, cx| this.dock(window, cx))));
        let close = tool("close", tr("Close floating preview", cx), "close", window, cx).on_click(|_, window, cx| go(Go::FloatPage(None), window, cx));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(border)
            .px(px(8.))
            .py(px(4.))
            .child(text(div(), 400, 12., 16.).flex_1().min_w_0().truncate().text_color(secondary).child(name.clone()))
            .children(side)
            .child(size)
            .children(dock)
            .child(close);
        div()
            .id("floating-page")
            .role(Role::Region)
            .aria_label(name)
            .occlude()
            .absolute()
            .bottom(px(16.))
            .map(|card| if self.left { card.left(px(16.)) } else { card.right(px(16.)) })
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(radius::XL)
            .border_1()
            .border_color(border)
            .bg(background)
            // `shadow-xl`.
            .shadow(vec![crate::look::shadow(0.1, 20., 25., -5.), crate::look::shadow(0.1, 8., 10., -6.)])
            .child(bar)
            .child(div().flex_1().min_h_0().child(self.page.clone()))
            .into_any_element()
    }
}
