//! `@rokartur/ui/empty-state`: what stands where there is nothing to list yet.

use gpui_kit::base::{Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, SharedString, StyleRefinement, Window, div, px};

use super::label::Label;
use super::{motion, part};
use crate::look::{duration, look, radius, text};

#[derive(IntoElement)]
pub struct EmptyState {
    id: ElementId,
    icon: Option<AnyElement>,
    title: SharedString,
    description: Option<SharedString>,
    body: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    style: StyleRefinement,
}

impl EmptyState {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> EmptyState {
        EmptyState {
            id: id.into(),
            icon: None,
            title: title.into(),
            description: None,
            body: Vec::new(),
            actions: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub fn icon(mut self, icon: impl IntoElement) -> EmptyState {
        self.icon = Some(icon.into_any_element());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> EmptyState {
        self.description = Some(description.into());
        self
    }

    /// A button in the row under the text.
    pub fn action(mut self, action: impl IntoElement) -> EmptyState {
        self.actions.push(action.into_any_element());
        self
    }
}

impl Styled for EmptyState {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What the web put in the body after the description.
impl ParentElement for EmptyState {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

impl RenderOnce for EmptyState {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // `starting:`: the first frame is the state it comes from.
        let shown = window.use_keyed_state(part(&self.id, "shown"), cx, |_, _| false);
        let come = *shown.read(cx) || self.icon.is_none();
        if !come {
            shown.update(cx, |shown, cx| {
                *shown = true;
                cx.notify();
            });
        }
        let enter = Transition::new(duration::CONSIDERED).easing(motion::easing(motion::ENTER));
        let opacity = transition(part(&self.id, "icon"), if come || look(cx).reduced_motion { 1. } else { 0. }, enter, window, cx);
        let title = motion::crossfade(part(&self.id, "title"), &self.title, 16., |text| Label::new(text).tracking(-0.03).balance(), window, cx);
        let description = self.description.map(|description| motion::crossfade(part(&self.id, "description"), &description, 14., |text| Label::new(text).balance(), window, cx));
        let look = look(cx);
        // clamp(24px, 8vw, 40px)
        let padding = (window.viewport_size().width * 0.08).clamp(px(24.), px(40.));
        let mut root = div().id(self.id).flex().flex_col().items_center().w_full().px(px(16.)).py(padding).text_center();
        root.style().refine(&self.style);
        root.children(self.icon.map(|icon| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(48.))
                .rounded(radius::PANEL)
                .border_1()
                .border_color(look.border)
                .bg(look.surface_muted)
                .text_color(look.text_secondary)
                .opacity(opacity)
                .child(icon)
        }))
        .child(
            div()
                .w_full()
                .child(text(div(), 500, 16., 17.6).mt(px(16.)).font_family(look.popup.family.clone()).text_color(look.foreground).child(title))
                .children(description.map(|description| text(div(), 400, 14., 20.).mt(px(6.)).mx_auto().max_w(px(288.)).text_color(look.text_secondary).child(description)))
                .children(self.body),
        )
        .when(!self.actions.is_empty(), |root| root.child(div().flex().flex_wrap().justify_center().gap(px(10.)).mt(px(16.)).children(self.actions)))
    }
}
