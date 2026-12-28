//! `@rokartur/ui/tabs`.

use std::rc::Rc;

use gpui_kit::base::{self, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, FocusHandle, Hsla, KeyDownEvent, Role, SharedString, Window, div, px};

use super::overlay::arrive;
use super::strip::{PADDING, Strip, key_target, pill};
use super::{focus_ring, focus_ring_from, focus_visible, motion, part};
use crate::look::page::length;
use crate::look::{duration, look, mix, radius, text};
use crate::ui::icons::icon;

/// The width of a button at the end of a row that is too wide.
const EDGE: f32 = 33.;

type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A row of tabs, and under it what the chosen one shows.
#[derive(IntoElement)]
pub struct Tabs {
    id: ElementId,
    name: SharedString,
    tabs: Vec<(SharedString, bool)>,
    chosen: usize,
    idle: Option<Hsla>,
    choose: Option<Choose>,
    content: Option<AnyElement>,
}

impl Tabs {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, chosen: usize) -> Tabs {
        Tabs { id: id.into(), name: name.into(), tabs: Vec::new(), chosen, idle: None, choose: None, content: None }
    }

    pub fn tab(mut self, label: impl Into<SharedString>, disabled: bool) -> Tabs {
        self.tabs.push((label.into(), disabled));
        self
    }

    /// The color of the tabs that are not chosen, the muted one without it.
    pub fn idle(mut self, color: Hsla) -> Tabs {
        self.idle = Some(color);
        self
    }

    /// What the chosen tab shows.
    pub fn content(mut self, content: impl IntoElement) -> Tabs {
        self.content = Some(content.into_any_element());
        self
    }

    pub fn on_choose(mut self, choose: impl Fn(usize, &mut Window, &mut App) + 'static) -> Tabs {
        self.choose = Some(Rc::new(choose));
        self
    }
}

impl RenderOnce for Tabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.tabs.len();
        let chosen = self.chosen;
        let handles = window.use_keyed_state(part(&self.id, "tabs"), cx, |_, _| Vec::<FocusHandle>::new());
        let handles = handles.update(cx, |handles, cx| {
            handles.resize_with(count, || cx.focus_handle());
            handles.clone()
        });
        let labels: Vec<_> = self.tabs.iter().map(|(label, _)| label.clone()).collect();
        let off: Vec<_> = self.tabs.iter().map(|(_, off)| *off).collect();
        let font = window.text_style().font();
        let strip = Strip::new(&self.id, &labels, font, Some(chosen), EDGE + 1., window, cx);
        let (x, width) = strip.places.get(chosen).copied().unwrap_or_default();
        let slide = || Transition::new(duration::CONSIDERED).easing(motion::spring_curve());
        let x = transition(part(&self.id, "x"), f32::from(x), slide(), window, cx);
        let width = transition(part(&self.id, "width"), f32::from(width), slide(), window, cx);
        let resting = self.idle.unwrap_or(look(cx).text_muted);
        let mut rings = Vec::with_capacity(count);
        for (index, handle) in handles.iter().enumerate() {
            let id = ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), format!("focus {index}").into());
            // The text goes to its own color at the same time.
            let ink = ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), format!("ink {index}").into());
            let ink = transition(ink, if index == chosen { 1. } else { 0. }, Transition::new(duration::FAST).easing(motion::easing(motion::STANDARD)), window, cx);
            let from = mix(look(cx).foreground, ink, resting);
            rings.push(focus_ring_from(id, from, duration::FAST, focus_visible(handle, window), radius::CONTROL, 0., -2., window, cx));
        }
        // The content of a tab to the right comes from the right, and the other way around.
        let turned = window.use_keyed_state(part(&self.id, "content"), cx, |_, _| (chosen, 0_usize, 0.));
        let (was, turn, side) = *turned.read(cx);
        let (turn, side) = if was == chosen { (turn, side) } else { (turn + 1, if was > chosen { -8. } else { 8. }) };
        if was != chosen {
            turned.update(cx, |turned, _| *turned = (chosen, turn, side));
        }
        let mut come = |name: &str, motion: Transition| arrive(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), format!("content {name} {turn}").into()), turn == 0, motion, window, cx);
        let seen = come("seen", Transition::new(duration::STANDARD).easing(motion::easing(motion::ENTER)));
        let away = side * (1. - come("place", slide()));
        let overflow = strip.before || strip.after;
        let edges = overflow.then(|| {
            [(false, "Scroll tabs left", strip.before), (true, "Scroll tabs right", strip.after)].map(|(end, name, more)| {
                let id = part(&self.id, if end { "right" } else { "left" });
                let handle = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
                let ring = (more && focus_visible(&handle, window)).then(|| focus_ring(radius::CONTROL, 0., -3., cx));
                let look = look(cx);
                let row = self.id.clone();
                let edge = base::Button::new(id)
                    .track_focus(&handle)
                    .disabled(!more)
                    .accessibility_label(name)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(EDGE))
                    .bg(look.surface_muted)
                    .text_color(look.foreground)
                    .when(!more, |edge| edge.opacity(0.))
                    .when(more, |edge| edge.cursor_pointer())
                    .on_click(move |_, window, cx| Strip::page(&row, end, window, cx))
                    .child(icon(if end { "chevron-right" } else { "chevron-left" }, length(16.)))
                    .children(ring);
                if end { edge.right_0().rounded_r(radius::CONTROL) } else { edge.left_0().rounded_l(radius::CONTROL) }
            })
        });

        let look = look(cx);
        let (ground, over) = (look.surface_muted, look.foreground);
        let idle = self.idle.unwrap_or(look.text_muted);
        let choose = self.choose;
        // The tab the Tab key stops at: the chosen one, or the first that can be when it cannot.
        let stop = if off.get(chosen) == Some(&false) { Some(chosen) } else { off.iter().position(|off| !off) };
        let on_key = {
            let (choose, handles) = (choose.clone(), handles.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let Some(at) = handles.iter().position(|handle| handle.is_focused(window)).filter(|_| !event.keystroke.modifiers.modified()) else {
                    return;
                };
                let Some(next) = key_target(&event.keystroke.key, false, at, &off) else { return };
                cx.stop_propagation();
                window.prevent_default();
                handles[next].focus(window, cx);
                if let Some(choose) = &choose
                    && next != chosen
                {
                    choose(next, window, cx);
                }
            }
        };
        let tabs = self.tabs.into_iter().zip(handles).zip(rings).enumerate().map(|(index, (((label, disabled), handle), ring))| {
            let choose = choose.clone();
            text(base::Button::new((self.id.clone(), index.to_string())), 500, 14., 20.)
                .role(Role::Tab)
                .track_focus(&handle)
                .tab_stop(Some(index) == stop)
                .disabled(disabled)
                .accessibility_label(label.clone())
                .aria_selected(index == chosen)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(count)
                .relative()
                .flex_none()
                .h(px(28.))
                .px(px(10.))
                .rounded(radius::CONTROL)
                .whitespace_nowrap()
                .text_color(if index == chosen { over } else { idle })
                .transition_colors(duration::FAST)
                .when(disabled, |tab| tab.opacity(0.45))
                .when(!disabled, |tab| tab.cursor_pointer().hover(move |style| style.text_color(over)))
                .when_some(choose, |tab, choose| tab.on_click(move |_, window, cx| choose(index, window, cx)))
                .child(label)
                .children(ring)
        });
        let list = div()
            .id(part(&self.id, "list"))
            .role(Role::TabList)
            .aria_label(self.name)
            .relative()
            .flex()
            .flex_none()
            .p(px(PADDING))
            .on_key_down(on_key)
            .child(pill(px(x), px(width), cx))
            .children(tabs);
        let row = div()
            .relative()
            .flex()
            .min_w_0()
            .max_w_full()
            .rounded(radius::PANEL)
            .bg(ground)
            .child(strip.view(&self.id, div().flex().child(list)))
            .when(strip.before, |row| row.child(Strip::fade(ground, EDGE + 2., false).rounded_l(radius::PANEL)))
            .when(strip.after, |row| row.child(Strip::fade(ground, EDGE + 2., true).rounded_r(radius::PANEL)))
            .children(edges.into_iter().flatten());
        div().relative().w_full().when(count > 0, |tabs| tabs.child(div().flex().child(row))).children(self.content.map(|content| {
            text(div(), 400, 14., 20.).id(part(&self.id, "panel")).role(Role::TabPanel).translate(px(away), px(0.)).fade(seen).mt(px(12.)).text_color(look.text_secondary).child(content)
        }))
    }
}
