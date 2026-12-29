//! `@rokartur/ui/button`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{self, ElementExt as _, Transition, transition};
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, Hsla, Pixels, SharedString, StyleRefinement, ViewElement, Window, div, px, transparent_black};

use super::tooltip::Keys;
use super::{focus_ring, focus_visible, motion, part, spinner};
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
    tip_keys: Option<Keys>,
    title: bool,
    pressed: Option<bool>,
    lit: Option<bool>,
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
            tip_keys: None,
            title: false,
            pressed: None,
            lit: None,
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

    /// The shortcut in its tooltip.
    pub fn tip_keys(mut self, keys: Keys) -> Button {
        self.tip_keys = Some(keys);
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

    /// One that is on has a ground of its own, which grows into view and out of it.
    pub fn lit(mut self, on: bool) -> Button {
        self.lit = Some(on);
        self.pressed(on)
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
        let lit = self.lit.map(|on| transition(part(&self.id, "lit"), if on { 1f32 } else { 0. }, Transition::new(duration::STANDARD).easing(motion::easing(motion::ENTER)), window, cx));
        let look = look(cx);
        let clear = transparent_black();
        let ground = look.surface_pressed;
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
        };
        let corners = self.style.corner_radii.top_left.map_or(radius::CONTROL.into(), |corner| corner.to_pixels(window.rem_size()));
        let ring = (focus_visible(&focus, window) && !self.disabled).then(|| focus_ring(corners, 1., 1., cx));
        let content = Content::draw(&self.id, self.children, spinning, window, cx);
        let turning = turning(&self.id, spinning, color, window, cx);
        let wide = window.use_keyed_state(part(&self.id, "wide"), cx, |_, _| Rc::<Cell<Pixels>>::default()).read(cx).clone();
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
        // What a popup stands at keeps its size. The others get smaller by about as many px, whatever their width.
        let down = match wide.get() {
            _ if self.loading || self.expanded.is_some() => 1.,
            wide if wide > px(240.) => 0.98,
            wide if wide > px(0.) && wide <= px(48.) => 0.92,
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
            .when_some(self.tip, |button, tip| if self.title { super::tooltip::title(button, tip) } else { super::tooltip::Tooltip::text(tip).keys(self.tip_keys).focus(&focus).on(button) })
            .when_some(self.click.filter(|_| !self.loading), |button, click| button.on_click(move |event, window, cx| click(event, window, cx)))
            .children(lit.filter(|lit| *lit > 0.).map(|lit| div().absolute().inset(px(-1.)).rounded(corners).bg(ground).scale(0.88 + 0.12 * lit).opacity(lit)))
            .child(content)
            .children(turning)
            .children(ring)
            .on_prepaint(move |bounds, _, _| wide.set(bounds.size.width + px(2.)))
            .map(|button| match self.finish {
                Some(finish) => finish(button),
                None => button,
            })
    }
}

/// The spinner of a button that is busy, which grows into view and out of it.
fn turning(id: &ElementId, spinning: bool, color: Hsla, window: &mut Window, cx: &mut App) -> Option<impl IntoElement + use<>> {
    let turned = motion::swapped(part(id, "turning"), &if spinning { "spins" } else { "rests" }.into(), Duration::from_millis(250), window, cx);
    let (scale, seen, blur) = match turned {
        Some((_, elapsed)) if spinning => {
            let come = motion::along(elapsed, duration::FAST, motion::ENTER);
            (0.6 + 0.4 * motion::sprung(elapsed, Duration::from_millis(160)), come, 0.)
        }
        Some((_, elapsed)) if elapsed < duration::FAST => {
            let gone = motion::along(elapsed, duration::FAST, motion::STANDARD);
            (1. - 0.2 * gone, 1. - gone, motion::SUBTLE * gone)
        }
        _ if spinning => (1., 1., 0.),
        _ => return None,
    };
    let ring = spinner::ring(12., 1.5, Duration::from_millis(900), color, cx);
    Some(div().absolute().inset_0().flex().items_center().justify_center().child(div().scale(scale).fade_blurred(seen, px(blur)).child(ring)))
}

/// What a button is made of, as far as it can be drawn a second time.
#[derive(Clone)]
enum Part {
    Words(SharedString),
    Icon(Box<Icon>),
    Drawn(Drawn),
}

/// Something in a button that is more than words: another `key` says that it changed, and what it was is drawn once more
/// while it leaves.
#[derive(Clone, IntoElement)]
pub struct Drawn {
    key: SharedString,
    draw: Rc<dyn Fn() -> AnyElement>,
}

impl Drawn {
    pub fn new<E: IntoElement>(key: impl Into<SharedString>, draw: impl Fn() -> E + 'static) -> Drawn {
        Drawn { key: key.into(), draw: Rc::new(move || draw().into_any_element()) }
    }
}

impl RenderOnce for Drawn {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        (self.draw)()
    }
}

/// What stands in a button. New words take the place of the old ones in motion, and the button gets as wide as they are.
struct Content {
    /// The words, and where the icons are among them: another icon alone changes at once.
    key: SharedString,
    parts: Vec<Part>,
    was: Option<(Vec<Part>, Instant)>,
    wide: f32,
    /// From how wide to how wide it is on its way.
    moving: Option<(f32, f32, Instant)>,
}

/// So long after the words have changed, another width is theirs.
const ARMED: Duration = Duration::from_millis(700);
const MORPH: Duration = Duration::from_millis(210);

impl Content {
    fn draw(id: &ElementId, mut children: Vec<AnyElement>, hidden: bool, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let row = || div().flex().items_center().justify_center().gap(px(6.));
        let shown = |slot: gpui_kit::Div| slot.id("content").opacity(if hidden { 0. } else { 1. }).transition_colors(duration::FAST);
        let parts: Vec<Option<Part>> = children.iter_mut().map(part_of).collect();
        let key: String = parts
            .iter()
            .map(|part| match part {
                Some(Part::Words(words) | Part::Drawn(Drawn { key: words, .. })) => words.as_ref(),
                _ => "<>",
            })
            .collect();
        let now = cx.background_executor().now();
        let state = window.use_keyed_state(part(id, "content"), cx, |_, _| Content { key: key.clone().into(), parts: Vec::new(), was: None, wide: 0., moving: None });
        let reduced = look(cx).reduced_motion;
        let (was, wide, moving) = state.update(cx, |state, _| {
            let parts: Vec<Part> = parts.into_iter().flatten().collect();
            if state.key.as_ref() != key {
                let old = std::mem::replace(&mut state.parts, parts);
                state.was = (!reduced).then_some((old, now));
                state.key = key.into();
            } else {
                state.parts = parts;
            }
            let passed = |since: Instant| now.saturating_duration_since(since);
            if state.was.as_ref().is_some_and(|(_, since)| passed(*since) >= ARMED) {
                state.was = None;
            }
            let on_way = state.moving.map(|(from, to, since)| from + (to - from) * motion::sprung(passed(since), MORPH));
            if state.moving.zip(on_way).is_some_and(|((_, to, _), at)| (to - at).abs() < 0.01) {
                state.moving = None;
            }
            (state.was.as_ref().map(|(was, since)| (was.clone(), passed(*since))), state.wide, on_way.filter(|_| state.moving.is_some()))
        });
        let measured = state.clone();
        let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let next = f32::from(bounds.size.width);
            let begun = measured.update(cx, |state, _| {
                // Its edges stand at whole pixels of the screen, so what moves is not always as wide.
                if state.moving.is_some_and(|(_, to, _)| (to - next).abs() < 0.75) {
                    return false;
                }
                let before = std::mem::replace(&mut state.wide, next);
                if (before - next).abs() < 0.01 {
                    return false;
                }
                state.moving = state.was.as_ref().filter(|_| before > 0. && next > 0. && (before - next).abs() >= 0.75).map(|_| (moving.unwrap_or(before), next, now));
                state.moving.is_some()
            });
            if begun {
                window.request_animation_frame();
            }
        };
        let Some((was, elapsed)) = was.filter(|(_, elapsed)| *elapsed < duration::STANDARD || moving.is_some()) else {
            return shown(row().min_w_0().children(children).on_prepaint(measure));
        };
        window.request_animation_frame();
        let words = |parts: &[Part]| parts.iter().any(|part| matches!(part, Part::Words(words) | Part::Drawn(Drawn { key: words, .. }) if !words.trim().is_empty()));
        // Words come from below and leave upwards, a mere icon grows and shrinks.
        let icon = !words(&state.read(cx).parts);
        let pose = |row: gpui_kit::Div, seen: f32, moved: f32, away: f32| {
            if icon { row.scale(moved).fade_blurred(seen, px(motion::SUBTLE * (1. - seen))) } else { row.translate(px(0.), px(away)).fade_blurred(seen, px(motion::SOFT * (1. - seen))) }
        };
        let come = motion::along(elapsed, if icon { duration::FAST } else { duration::STANDARD }, motion::ENTER);
        let grown = 0.6 + 0.4 * motion::sprung(elapsed, Duration::from_millis(160));
        let gone = (elapsed < duration::FAST).then(|| motion::along(elapsed, duration::FAST, motion::STANDARD));
        let old = gone.map(|gone| {
            let parts = was.into_iter().map(|part| match part {
                Part::Words(words) => words.into_any_element(),
                Part::Icon(icon) => (*icon).into_any_element(),
                Part::Drawn(drawn) => drawn.into_any_element(),
            });
            pose(row().absolute().top_0().left(px(ROOM)).h_full().children(parts), 1. - gone, 1. - 0.4 * gone, -3. * gone)
        });
        let new = pose(row().flex_none().children(children), come, grown, 4. * (1. - come)).on_prepaint(measure);
        // Nothing of it shows more than 10 px beside the place it has.
        shown(row().relative().flex_none().m(px(-ROOM)).py(px(ROOM)).w(px(moving.unwrap_or(wide) + 2. * ROOM)).overflow_hidden().children(old).child(new))
    }
}

const ROOM: f32 = 10.;

fn part_of(child: &mut AnyElement) -> Option<Part> {
    if let Some(words) = child.downcast_mut::<SharedString>() {
        return Some(Part::Words(words.clone()));
    }
    if let Some(words) = child.downcast_mut::<&'static str>() {
        return Some(Part::Words((*words).into()));
    }
    if let Some(drawn) = child.downcast_mut::<ViewElement<Drawn>>().and_then(|drawn| drawn.view().cloned()) {
        return Some(Part::Drawn(drawn));
    }
    child.downcast_mut::<ViewElement<Icon>>().and_then(|icon| icon.view().cloned()).map(|icon| Part::Icon(Box::new(icon)))
}

/// `useBusyIndicator`: the spinner waits 100 ms before it shows, and then stays for 280 ms at least.
pub fn busy_indicator(id: &ElementId, busy: bool, window: &mut Window, cx: &mut App) -> bool {
    struct Shown {
        visible: bool,
        since: std::time::Instant,
        turn: Option<(bool, gpui_kit::Task<()>)>,
    }
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "busy".into()), cx, |_, _| Shown { visible: false, since: now, turn: None });
    let shown = state.read(cx);
    let visible = shown.visible;
    if busy == visible {
        if shown.turn.is_some() {
            state.update(cx, |shown, _| shown.turn = None);
        }
    } else if shown.turn.as_ref().is_none_or(|(to, _)| *to != busy) {
        let wait = if busy { Duration::from_millis(100) } else { Duration::from_millis(280).saturating_sub(now.saturating_duration_since(shown.since)) };
        state.update(cx, |shown, cx| {
            let task = cx.spawn(async move |state, cx| {
                cx.background_executor().timer(wait).await;
                let _ = state.update(cx, |shown: &mut Shown, cx| {
                    (shown.visible, shown.since) = (busy, cx.background_executor().now());
                    cx.notify();
                });
            });
            shown.turn = Some((busy, task));
        });
    }
    visible
}
