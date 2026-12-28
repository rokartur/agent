//! `@rokartur/ui/button`.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, DefiniteLength, ElementId, FocusHandle, Length, Pixels, SharedString, StyleRefinement, Window, div, px, transparent_black};

use super::{focus_ring, focus_visible};
use crate::look::elements::{self, Hook};
use crate::look::{duration, fade, look, mix_srgb, radius, text};
use crate::ui::icons::icon;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    #[default]
    Primary,
    Secondary,
    Ghost,
    Danger,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    Sm,
    #[default]
    Md,
    Lg,
}

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button; what the web wrote in its `className` is written over it with the style methods, last wins.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    variant: Variant,
    size: Size,
    disabled: bool,
    loading: bool,
    name: Option<SharedString>,
    label: Option<SharedString>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
    hover: StyleRefinement,
    focus: Option<FocusHandle>,
    tip: Option<SharedString>,
    title: bool,
    pressed: Option<bool>,
    expanded: Option<bool>,
    data: Vec<(&'static str, String)>,
    click: Option<Click>,
    finish: Option<Finish>,
}

type Finish = Box<dyn FnOnce(base::Button) -> base::Button>;

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Button {
        Button {
            id: id.into(),
            variant: Variant::default(),
            size: Size::default(),
            disabled: false,
            loading: false,
            name: None,
            label: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
            hover: StyleRefinement::default(),
            focus: None,
            tip: None,
            title: false,
            pressed: None,
            expanded: None,
            data: Vec::new(),
            click: None,
            finish: None,
        }
    }

    pub fn variant(mut self, variant: Variant) -> Button {
        self.variant = variant;
        self
    }

    pub fn size_of(mut self, size: Size) -> Button {
        self.size = size;
        self
    }

    /// Its text, which is also its name where `name` gives no other.
    pub fn label(mut self, label: impl Into<SharedString>) -> Button {
        let label = label.into();
        self.children.push(label.clone().into_any_element());
        self.label = Some(label);
        self
    }

    /// Its name for a screen reader and the driver, `aria-label`.
    pub fn name(mut self, name: impl Into<SharedString>) -> Button {
        self.name = Some(name.into());
        self
    }

    /// An icon among its children, by Lucide name.
    pub fn icon(self, name: &str, size: f32) -> Button {
        self.child(icon(name, size))
    }

    pub fn disabled(mut self, disabled: bool) -> Button {
        self.disabled = disabled;
        self
    }

    /// Shows the spinner in place of its content and takes no clicks.
    pub fn loading(mut self, loading: bool) -> Button {
        self.loading = loading;
        self
    }

    /// Written over the look it has under the pointer, `hover:` in the web's classes.
    pub fn hovered(mut self, build: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Button {
        self.hover = build(self.hover);
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Button {
        self.focus = Some(focus.clone());
        self
    }

    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Button {
        self.tip = Some(tip.into());
        self
    }

    /// The same as the web's `title`: it takes no click from what is under it and does not come with the focus.
    pub fn title(mut self, title: impl Into<SharedString>) -> Button {
        self.title = true;
        self.tooltip(title)
    }

    /// The last word on the drawn button: its state for a screen reader, or names the tests know it by.
    pub fn finish(mut self, build: impl FnOnce(base::Button) -> base::Button + 'static) -> Button {
        self.finish = Some(Box::new(build));
        self
    }

    /// Whether it is on, for one that turns something on and off, `aria-pressed`.
    pub fn pressed(mut self, pressed: bool) -> Button {
        self.pressed = Some(pressed);
        self
    }

    /// Whether what it opens is open, `aria-expanded`.
    pub fn expanded(mut self, expanded: bool) -> Button {
        self.expanded = Some(expanded);
        self
    }

    /// A name for the end to end tests, as `InteractiveElement::data`.
    pub fn data(mut self, name: &'static str, value: impl std::fmt::Display) -> Button {
        if cfg!(debug_assertions) {
            self.data.push((name, value.to_string()));
        }
        self
    }

    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
        self.click = Some(Rc::new(click));
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus.unwrap_or_else(|| window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone());
        let spinning = busy_indicator(&self.id, self.loading, window, cx);
        let look = look(cx);
        let clear = transparent_black();
        let (border, back, color, hover, pressed) = match self.variant {
            Variant::Primary => (clear, look.accent, look.accent_foreground, (fade(look.accent, 0.88), look.accent_foreground), fade(look.accent, 0.8)),
            Variant::Secondary => {
                let (back, hover) = if look.dark { (clear, fade(look.control_track, 0.3)) } else { (look.background, look.surface_muted) };
                (look.border, back, look.foreground, (hover, look.foreground), look.surface_pressed)
            }
            Variant::Ghost => {
                let hover = if look.dark { fade(look.surface_muted, 0.5) } else { look.surface_muted };
                (clear, clear, look.text_secondary, (hover, look.foreground), look.surface_pressed)
            }
            Variant::Danger => {
                let (back, hover) = if look.dark { (0.2, 0.3) } else { (0.1, 0.2) };
                (clear, fade(look.danger, back), look.danger, (fade(look.danger, hover), look.danger), fade(look.danger, 0.25))
            }
        };
        // The web fades the button as one picture; here the text would fade over the faded button, so it takes the color
        // the two make on the window's ground.
        let faded = self.disabled && self.variant == Variant::Primary;
        let (back, color) = if faded { (fade(back, 0.45), mix_srgb(color, 0.45, look.background)) } else { (back, color) };
        let (height, padding) = match self.size {
            Size::Sm => (28., 10.),
            Size::Md => (32., 12.),
            Size::Lg => (36., 16.),
        };
        let corners = self.style.corner_radii.top_left.map_or(radius::CONTROL.into(), |corner| corner.to_pixels(window.rem_size()));
        let ring = (focus_visible(&focus, window) && !self.disabled).then(|| focus_ring(corners, 1., 1., cx));
        let mut button = base::Button::new(self.id)
            .track_focus(&focus)
            .disabled(self.disabled)
            .relative()
            .flex_none()
            .min_h(px(height))
            .px(px(padding))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(border)
            .bg(back)
            .text_color(color)
            .whitespace_nowrap()
            .when(self.disabled && !faded, |button| button.opacity(0.45))
            .when(!self.disabled, |button| button.cursor_pointer())
            .transition_colors(duration::FAST);
        button = text(button, 500, 14., 20.);
        button.style().refine(&self.style);
        let button = elements::hook(button, Hook::Button, cx);
        let over = self.hover;
        // What a popup stands at keeps its size.
        let down = match self.style.size.width {
            _ if self.loading || self.expanded.is_some() => 1.,
            Some(Length::Definite(DefiniteLength::Fraction(_))) => 0.98,
            Some(Length::Definite(DefiniteLength::Absolute(width))) if width.to_pixels(window.rem_size()) > px(240.) => 0.98,
            Some(Length::Definite(DefiniteLength::Absolute(width))) if width.to_pixels(window.rem_size()) <= px(48.) => 0.92,
            _ => 0.97,
        };
        button
            .hover(move |style| {
                let mut style = style.bg(hover.0).text_color(hover.1);
                style.refine(&over);
                style
            })
            .active(move |style| style.bg(pressed).text_color(hover.1).scale(down))
            .when_some(self.name.or(self.label), |button, name| button.accessibility_label(name))
            .when_some(self.pressed, |button, pressed| button.aria_toggled(if pressed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False }))
            .when_some(self.expanded, |button, expanded| button.aria_expanded(expanded))
            .when(!self.data.is_empty(), |button| button.child(super::known_by(self.data)))
            .when_some(self.tip, |button, tip| if self.title { super::tooltip::title(button, tip) } else { super::tooltip::Tooltip::text(tip).focus(&focus).on(button) })
            .when_some(self.click.filter(|_| !self.loading), |button, click| button.on_click(move |event, window, cx| click(event, window, cx)))
            .child(div().flex().min_w_0().items_center().justify_center().gap(px(6.)).when(spinning, |content| content.opacity(0.)).children(self.children))
            .when(spinning, |button| button.child(div().absolute().inset_0().flex().items_center().justify_center().child(spinner(px(12.), color))))
            .children(ring)
            .map(|button| match self.finish {
                Some(finish) => finish(button),
                None => button,
            })
    }
}

/// A turning arc of three quarters, 900 ms a turn: `animate-spin` over a border without its right side.
pub fn spinner(size: Pixels, color: gpui_kit::Hsla) -> impl IntoElement {
    use gpui_kit::component::{Sizable as _, spinner::Spinner};
    Spinner::new().with_size(size).color(color)
}

/// `useBusyIndicator`: the spinner waits 100 ms before it shows, and then stays for 280 ms at least.
pub fn busy_indicator(id: &ElementId, busy: bool, window: &mut Window, cx: &mut App) -> bool {
    struct Shown {
        visible: bool,
        since: std::time::Instant,
        turn: Option<(bool, gpui_kit::Task<()>)>,
    }
    let state = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "busy".into()), cx, |_, _| Shown { visible: false, since: std::time::Instant::now(), turn: None });
    let shown = state.read(cx);
    let visible = shown.visible;
    if busy == visible {
        if shown.turn.is_some() {
            state.update(cx, |shown, _| shown.turn = None);
        }
    } else if shown.turn.as_ref().is_none_or(|(to, _)| *to != busy) {
        let wait = if busy { Duration::from_millis(100) } else { Duration::from_millis(280).saturating_sub(shown.since.elapsed()) };
        state.update(cx, |shown, cx| {
            let task = cx.spawn(async move |state, cx| {
                cx.background_executor().timer(wait).await;
                let _ = state.update(cx, |shown: &mut Shown, cx| {
                    (shown.visible, shown.since) = (busy, std::time::Instant::now());
                    cx.notify();
                });
            });
            shown.turn = Some((busy, task));
        });
    }
    visible
}
