//! `@rokartur/ui/alert`.

use std::rc::Rc;

use gpui_kit::base::{self, ElementExt as _, spring, transition, Transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Pixels, Role, SharedString, StyleRefinement, Window, div, px};

use super::line_icon::{self, line_icon};
use super::{focus_ring, focus_visible, motion, part};
use crate::look::{duration, look, radius, resting, text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Info,
    Success,
    Warning,
    Danger,
}

type Dismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// A message in a box: an icon of its tone, a title, a text under it, and what may be done about it at the end.
#[derive(IntoElement)]
pub struct Alert {
    id: ElementId,
    tone: Tone,
    role: Option<Role>,
    name: Option<SharedString>,
    title: Option<SharedString>,
    description: Option<AnyElement>,
    actions: Vec<AnyElement>,
    dismiss: Option<(SharedString, Dismiss)>,
    style: StyleRefinement,
}

impl Alert {
    pub fn new(id: impl Into<ElementId>, tone: Tone) -> Alert {
        Alert {
            id: id.into(),
            tone,
            role: None,
            name: None,
            title: None,
            description: None,
            actions: Vec::new(),
            dismiss: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Alert {
        self.title = Some(title.into());
        self
    }

    pub fn description(mut self, description: impl IntoElement) -> Alert {
        self.description = Some(description.into_any_element());
        self
    }

    /// Its name for a screen reader, when the title does not say enough.
    pub fn name(mut self, name: impl Into<SharedString>) -> Alert {
        self.name = Some(name.into());
        self
    }

    /// A danger interrupts a screen reader and the rest wait, unless this says otherwise.
    pub fn role(mut self, role: Role) -> Alert {
        self.role = Some(role);
        self
    }

    /// A cross named `name`; `dismiss` is called once the box has closed.
    pub fn on_dismiss(mut self, name: impl Into<SharedString>, dismiss: impl Fn(&mut Window, &mut App) + 'static) -> Alert {
        self.dismiss = Some((name.into(), Rc::new(dismiss)));
        self
    }
}

impl Styled for Alert {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Buttons at the end.
impl ParentElement for Alert {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

#[derive(Default)]
struct Shell {
    height: Pixels,
    leaving: bool,
}

impl RenderOnce for Alert {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shell = window.use_keyed_state(part(&self.id, "shell"), cx, |_, _| Shell::default());
        let (full, leaving) = (shell.read(cx).height, shell.read(cx).leaving);
        let open = if leaving { 0. } else { 1. };
        let height = spring(part(&self.id, "height"), open, motion::SMOOTH.with_epsilon(0.002), window, cx);
        let opacity = transition(part(&self.id, "opacity"), open, Transition::new(duration::FAST).easing(motion::easing(motion::STANDARD)), window, cx);
        if leaving && height == 0. {
            shell.update(cx, |shell, _| shell.leaving = false);
            if let Some((_, dismiss)) = self.dismiss.clone() {
                window.defer(cx, move |window, cx| dismiss(window, cx));
            }
        }

        let close = self.dismiss.map(|(name, _)| {
            let id = part(&self.id, "dismiss");
            let focus = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let ring = focus_visible(&focus, window).then(|| focus_ring(px(14.), 0., 1., cx));
            let (muted, over, back) = (look(cx).text_muted, look(cx).foreground, look(cx).surface_muted);
            let shell = shell.clone();
            base::Button::new(id)
                .track_focus(&focus)
                .accessibility_label(name)
                .relative()
                .flex_none()
                .size(px(28.))
                .my(px(-5.))
                .mr(px(-6.))
                .rounded_full()
                .text_color(muted)
                .cursor_pointer()
                .transition_colors(duration::FAST)
                .hover(move |style| style.bg(back).text_color(over))
                .on_click(move |_, _, cx| {
                    shell.update(cx, |shell, cx| {
                        shell.leaving = true;
                        cx.notify();
                    });
                })
                .child(line_icon(line_icon::CROSS, 16., 1.75))
                .children(ring)
        });

        let look = look(cx);
        let (icon, color) = match self.tone {
            Tone::Info => (line_icon::INFO_CIRCLE, look.accent),
            Tone::Success => (line_icon::CHECK, look.success),
            Tone::Warning => (line_icon::ALERT_TRIANGLE, look.warning),
            Tone::Danger => (line_icon::CROSS_CIRCLE, look.danger),
        };
        let role = self.role.unwrap_or(if self.tone == Tone::Danger { Role::Alert } else { Role::Status });
        let mut alert = text(div(), 400, 16., 24.)
            .id(self.id)
            .role(role)
            .when_some(self.name.or(self.title.clone()), |alert, name| alert.aria_label(name))
            .flex()
            .items_start()
            .gap(px(10.))
            .p(px(12.))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(look.border)
            .bg(look.surface)
            .shadow(resting());
        alert.style().refine(&self.style);
        let alert = alert
            .child(div().flex_none().mt(px(1.)).size(px(18.)).text_color(color).child(line_icon(icon, 18., 2.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .children(self.title.map(|title| text(div(), 500, 14., 20.).child(title)))
                    .children(self.description.map(|description| text(div(), 400, 12., 16.).mt(px(4.)).text_color(look.text_secondary).child(description))),
            )
            .children(self.actions)
            .children(close);
        let measured = shell.clone();
        div()
            .min_w_0()
            .opacity(opacity)
            .when(leaving, |outer| outer.overflow_hidden().h(full * height))
            .child(alert)
            .when(!leaving, |outer| outer.on_prepaint(move |bounds, _, cx| measured.update(cx, |shell, _| shell.height = bounds.size.height)))
    }
}
