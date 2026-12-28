//! `@rokartur/ui/segmented-control`.

use std::rc::Rc;

use gpui_kit::base::{self};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FocusHandle, Hsla, KeyDownEvent, Role, SharedString, Toggled, Window, div, px};

use super::strip::{PADDING, Strip, key_target, pill};
use super::{focus_ring, focus_visible, motion, part};
use crate::look::{look, radius, text};

/// How much of an option fades at an edge it goes past, and how far from the edges the chosen one stays.
const FADE: f32 = 20.;

type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One of a few options, all in sight. It names them by their place in the row.
#[derive(IntoElement)]
pub struct SegmentedControl {
    id: ElementId,
    name: SharedString,
    options: Vec<SharedString>,
    chosen: usize,
    idle: Option<Hsla>,
    tint: Option<Hsla>,
    choose: Option<Choose>,
}

impl SegmentedControl {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, options: impl IntoIterator<Item = impl Into<SharedString>>, chosen: usize) -> SegmentedControl {
        SegmentedControl { id: id.into(), name: name.into(), options: options.into_iter().map(Into::into).collect(), chosen, idle: None, tint: None, choose: None }
    }

    /// The color of the options that are not chosen, the muted one without it.
    pub fn idle(mut self, color: Hsla) -> SegmentedControl {
        self.idle = Some(color);
        self
    }

    /// What lies over the pill of the chosen option, under its text: the header of a page tints its pressed buttons.
    pub fn tint(mut self, color: Hsla) -> SegmentedControl {
        self.tint = Some(color);
        self
    }

    pub fn on_choose(mut self, choose: impl Fn(usize, &mut Window, &mut App) + 'static) -> SegmentedControl {
        self.choose = Some(Rc::new(choose));
        self
    }
}

impl RenderOnce for SegmentedControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.options.len();
        let handles = window.use_keyed_state(part(&self.id, "options"), cx, |_, _| Vec::<FocusHandle>::new());
        let handles = handles.update(cx, |handles, cx| {
            handles.resize_with(count, || cx.focus_handle());
            handles.clone()
        });
        let chosen = self.chosen.min(count.saturating_sub(1));
        // The row is in the font of what is around it.
        let font = window.text_style().font();
        let strip = Strip::new(&self.id, &self.options, font, Some(chosen), FADE, window, cx);
        let (x, width) = strip.places.get(chosen).copied().unwrap_or_default();
        let x = motion::spring(part(&self.id, "x"), f32::from(x), motion::MORPH, window, cx);
        let width = motion::spring(part(&self.id, "width"), f32::from(width), motion::MORPH, window, cx);
        let rings: Vec<_> = handles.iter().map(|handle| focus_visible(handle, window).then(|| focus_ring(radius::CONTROL, 0., 1., cx))).collect();

        let look = look(cx);
        let (ground, over) = (look.surface_muted, look.foreground);
        let idle = self.idle.unwrap_or(look.text_muted);
        let choose = self.choose;
        let on_key = {
            let (choose, handles) = (choose.clone(), handles.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let Some(next) = key_target(&event.keystroke.key, true, chosen, &vec![false; count]) else { return };
                cx.stop_propagation();
                window.prevent_default();
                if let Some(choose) = &choose {
                    choose(next, window, cx);
                }
                handles[next].focus(window, cx);
            }
        };
        let options = self.options.into_iter().zip(handles).zip(rings).enumerate().map(|(index, ((label, handle), ring))| {
            let choose = choose.clone();
            text(base::Button::new((self.id.clone(), index.to_string())), 500, 14., 20.)
                .track_focus(&handle)
                .tab_stop(index == chosen)
                .accessibility_label(label.clone())
                .aria_toggled(if index == chosen { Toggled::True } else { Toggled::False })
                .relative()
                .flex_none()
                .h(px(28.))
                .px(px(10.))
                .rounded(radius::CONTROL)
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(if index == chosen { over } else { idle })
                .hover(move |style| style.text_color(over))
                .when_some(choose, |option, choose| option.on_click(move |_, window, cx| choose(index, window, cx)))
                .child(label)
                .children(ring)
        });
        let list = div()
            .relative()
            .flex()
            .flex_none()
            .p(px(PADDING))
            .child(pill(px(x), px(width), cx))
            .children(self.tint.map(|color| pill(px(x), px(width), cx).border_0().shadow_none().bg(color)))
            .children(options);
        div()
            .id(self.id.clone())
            .role(Role::Group)
            .aria_label(self.name)
            .relative()
            .flex()
            .min_w_0()
            .max_w_full()
            .rounded(radius::PANEL)
            .bg(ground)
            .on_key_down(on_key)
            .child(strip.view(&self.id, list))
            .when(strip.before, |root| root.child(Strip::fade(ground, FADE, false).rounded_l(radius::PANEL)))
            .when(strip.after, |root| root.child(Strip::fade(ground, FADE, true).rounded_r(radius::PANEL)))
    }
}
