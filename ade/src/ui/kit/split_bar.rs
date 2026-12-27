//! `@rokartur/ui/split-bar` as the usage page's `ShareBar` puts it together: a title, one bar cut into shares, and a
//! button for each share that takes it out.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{ElementExt as _, Transition, spring, transition};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, Hsla, KeyDownEvent, MouseButton, PathBuilder, Pixels, Point, Role, SharedString, Window, canvas,
    div, point, px,
};

use super::button::{Button, Size, Variant};
use super::{focus_ring, focus_visible, label, motion, part, tabular};
use crate::look::{duration, look, mix, radius, text};

/// The lane under the bar for the shares too narrow to name inside of it.
const LANE: f32 = 40.;
const BETWEEN: f32 = 12.;
const SHAKE: Duration = Duration::from_millis(225);

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub id: SharedString,
    pub label: SharedString,
    pub value: f64,
    pub color: Hsla,
}

type Format = Rc<dyn Fn(f64) -> String>;

#[derive(IntoElement)]
pub struct SplitBar {
    id: ElementId,
    title: SharedString,
    segments: Vec<Segment>,
    value: Format,
    percent: Format,
}

impl SplitBar {
    /// `value` writes a segment's value and the total, `percent` a share, 1 being all.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        segments: Vec<Segment>,
        value: impl Fn(f64) -> String + 'static,
        percent: impl Fn(f64) -> String + 'static,
    ) -> SplitBar {
        SplitBar { id: id.into(), title: title.into(), segments, value: Rc::new(value), percent: Rc::new(percent) }
    }
}

/// How a segment is named.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Named {
    No,
    Full,
    Short,
    Outside,
}

#[derive(Clone, Debug, PartialEq)]
struct Slot {
    share: f64,
    start: f32,
    end: f32,
    named: Named,
}

/// Where each share stands in a bar of `width`. The one at `active` widens toward room for its name, at most to 42 % of
/// the bar and 90 % in all, and the rest give way.
fn slots(names: &[SharedString], shares: &[f64], active: Option<usize>, width: f32, measure: &dyn Fn(&str) -> f32, percent: &dyn Fn(f64) -> String) -> Vec<Slot> {
    let mut widths: Vec<f32> = shares.iter().map(|share| *share as f32).collect();
    if let Some(active) = active.filter(|_| width > 0.) {
        let share = widths[active];
        let room = (measure(&format!("{} {}", names[active], percent(shares[active]))) + 30.) / width;
        let widened = (share + 0.045).max(room.min(0.42)).min(0.9);
        if widened > share && share < 1. {
            let give_way = (1. - widened) / (1. - share);
            for (index, width) in widths.iter_mut().enumerate() {
                *width = if index == active { widened } else { *width * give_way };
            }
        }
    }
    let mut start = 0.;
    let slot = |(index, share): (usize, &f64)| {
        let end = f32::min(1., start + widths[index]);
        let long = (end - start) * width;
        let figure = percent(*share);
        let named = if end <= start {
            Named::No
        } else if long >= measure(&format!("{} {figure}", names[index])) + 30. {
            Named::Full
        } else if long >= measure(&figure) + 26. {
            Named::Short
        } else {
            Named::Outside
        };
        let slot = Slot { share: *share, start, end, named };
        start = end;
        slot
    };
    shares.iter().enumerate().map(slot).collect()
}

#[derive(Clone, Debug, PartialEq)]
struct Outside {
    index: usize,
    named: bool,
    /// The middle of its share.
    anchor: f32,
    width: f32,
    x: f32,
}

/// The names under the bar: all of them while they fit in one line, then the shares alone. They push each other apart, and
/// then back from the edge.
fn outside(names: &[SharedString], slots: &[Slot], width: f32, measure: &dyn Fn(&str) -> f32, percent: &dyn Fn(f64) -> String) -> Vec<Outside> {
    let build = |named: bool| -> Vec<Outside> {
        let of = slots.iter().enumerate().filter(|(_, slot)| slot.named == Named::Outside);
        of.map(|(index, slot)| {
            let figure = percent(slot.share);
            let long = measure(&if named { format!("{} {figure}", names[index]) } else { figure }) + 6.;
            Outside { index, named, anchor: (slot.start + slot.end) / 2. * width, width: long, x: 0. }
        })
        .collect()
    };
    let mut labels = build(true);
    let needed = labels.iter().map(|label| label.width).sum::<f32>() + BETWEEN * labels.len().saturating_sub(1) as f32;
    if needed > width {
        labels = build(false);
    }
    let mut from = 0.;
    for label in &mut labels {
        label.x = f32::max(from, label.anchor - label.width / 2.);
        from = label.x + label.width + BETWEEN;
    }
    let mut limit = width;
    for label in labels.iter_mut().rev() {
        if label.x + label.width > limit {
            label.x = f32::max(0., limit - label.width);
        }
        limit = label.x - BETWEEN;
    }
    labels
}

#[derive(Default)]
struct State {
    width: f32,
    origin: Pixels,
    hidden: Vec<SharedString>,
    active: Option<SharedString>,
    said: SharedString,
    refused: Option<(SharedString, Instant)>,
    focused: bool,
}

impl State {
    fn point_at(&mut self, id: Option<SharedString>, cx: &mut Context<State>) {
        if self.active != id {
            self.active = id;
            cx.notify();
        }
    }

    /// Takes a segment out or puts it back; the last one stays.
    fn toggle(&mut self, segment: &Segment, shown: usize, cx: &mut Context<State>) {
        if let Some(at) = self.hidden.iter().position(|id| *id == segment.id) {
            self.hidden.remove(at);
            self.said = format!("{} shown.", segment.label).into();
        } else if shown <= 1 {
            self.said = format!("{} is the only share shown, so it stays on.", segment.label).into();
            self.refused = Some((segment.id.clone(), cx.background_executor().now()));
        } else {
            self.hidden.push(segment.id.clone());
            self.said = format!("{} hidden.", segment.label).into();
        }
        cx.notify();
    }
}

/// How far a refused label is from its place.
fn shake(elapsed: Duration) -> f32 {
    const STOPS: [f32; 5] = [0., -3., 3., -2., 0.];
    let at = elapsed.as_secs_f32() / SHAKE.as_secs_f32() * 4.;
    let step = at as usize;
    if step >= 4 {
        return 0.;
    }
    STOPS[step] + (STOPS[step + 1] - STOPS[step]) * motion::easing(motion::STANDARD).sample(at - step as f32)
}

/// `RollingNumber`: each digit turns to its new value like a wheel, the way the whole number went.
fn rolling(id: ElementId, value: f64, written: String, size: f32, line: f32, window: &mut Window, cx: &mut App) -> Div {
    struct Wheel {
        digit: u32,
        target: f32,
    }
    let last = window.use_keyed_state(part(&id, "value"), cx, |_, _| (value, true));
    if last.read(cx).0 != value {
        last.update(cx, |last, _| *last = (value, value >= last.0));
    }
    let up = last.read(cx).1;
    let count = written.chars().count();
    let chars: Vec<AnyElement> = written
        .chars()
        .enumerate()
        .map(|(index, char)| {
            let Some(digit) = char.to_digit(10) else { return SharedString::from(char.to_string()).into_any_element() };
            // A place counts from the right, so that a number that grows a digit keeps the wheels it has.
            let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), (count - index).to_string().into());
            let wheel = window.use_keyed_state(id.clone(), cx, |_, _| Wheel { digit, target: digit as f32 });
            if wheel.read(cx).digit != digit {
                wheel.update(cx, |wheel, _| {
                    let steps = if up { (digit + 10 - wheel.digit) % 10 } else { (wheel.digit + 10 - digit) % 10 };
                    wheel.target += if up { steps as f32 } else { -(steps as f32) };
                    wheel.digit = digit;
                });
            }
            let target = wheel.read(cx).target;
            let at = spring(part(&id, "turn"), target, motion::SMOOTH.with_epsilon(0.002), window, cx);
            if at == target {
                return SharedString::from(char.to_string()).into_any_element();
            }
            let glyphs = [at.floor(), at.ceil()].map(|glyph| {
                let away = glyph - at;
                div()
                    .absolute()
                    .left_0()
                    .top(px(away * size))
                    .opacity((1. - 1.2 * away.abs()).max(0.))
                    .child(SharedString::from((glyph.rem_euclid(10.) as u32).to_string()))
            });
            div().relative().child(div().opacity(0.).child("0")).children(glyphs).into_any_element()
        })
        .collect();
    div().flex().flex_none().line_height(px(line)).whitespace_nowrap().font_features(tabular()).children(chars)
}

impl RenderOnce for SplitBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SplitBar { id, title, segments, value, percent } = self;
        let state: Entity<State> = window.use_keyed_state(part(&id, "state"), cx, |_, _| State::default());
        let focus: FocusHandle = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let focused = focus.is_focused(window);
        if state.read(cx).focused != focused {
            state.update(cx, |state, cx| {
                state.focused = focused;
                if !focused {
                    state.point_at(None, cx);
                }
            });
        }
        let now = cx.background_executor().now();
        let (width, hidden, active, said, refused) = {
            let state = state.read(cx);
            (state.width, state.hidden.clone(), state.active.clone(), state.said.clone(), state.refused.clone())
        };
        let shows = |segment: &Segment| !hidden.contains(&segment.id) && segment.value > 0.;
        let shown: Vec<Segment> = segments.iter().filter(|segment| shows(segment)).cloned().collect();
        let total: f64 = shown.iter().map(|segment| segment.value).sum();
        let shares: Vec<f64> = segments.iter().map(|segment| if shows(segment) && total > 0. { segment.value / total } else { 0. }).collect();
        let active = segments.iter().position(|segment| Some(&segment.id) == active.as_ref() && shows(segment));
        let names: Vec<_> = segments.iter().map(|segment| segment.label.clone()).collect();

        let inherited = window.text_style().font();
        let style = |weight, size| label::styled(window, inherited.clone(), weight, size, look(cx).foreground);
        let small = style(500, 12.);
        let (slots, outside) = {
            let measure = |text: &str| f32::from(label::width(text.to_owned(), 0., &small, window));
            let slots = slots(&names, &shares, active, width, &measure, &*percent);
            let outside = if width > 0. { outside(&names, &slots, width, &measure, &*percent) } else { Vec::new() };
            (slots, outside)
        };
        // The readout's texts share the baseline of its large figure.
        let drop = label::baseline(&style(500, 18.), 21.6, window) - label::baseline(&style(400, 14.), 20., window);

        let readout = {
            let key: SharedString = active.map_or("total".into(), |active| segments[active].id.clone());
            let (come, away) = motion::swapped(part(&id, "readout"), &key, duration::CONSIDERED, window, cx).map_or((1., 0.), |(_, elapsed)| {
                let moved = motion::spring_curve().sample(elapsed.as_secs_f32() / duration::CONSIDERED.as_secs_f32());
                (motion::along(elapsed, duration::FAST, motion::STANDARD), 6. * (1. - moved))
            });
            let (name, large) = match active {
                Some(active) => (names[active].clone(), rolling(part(&id, "share"), shares[active], percent(shares[active]), 18., 21.6, window, cx)),
                None => ("Total".into(), rolling(part(&id, "total"), total, value(total), 18., 21.6, window, cx)),
            };
            let own = active.map(|active| rolling(part(&id, "own"), segments[active].value, value(segments[active].value), 14., 20., window, cx));
            let look = look(cx);
            text(div(), 400, 14., 20.)
                .relative()
                .top(px(away))
                .opacity(come)
                .flex()
                .min_w_0()
                .items_start()
                .gap(px(8.))
                .ml_auto()
                .whitespace_nowrap()
                .children(active.map(|active| div().flex_none().self_center().size(px(8.)).rounded(px(2.)).bg(segments[active].color)))
                .child(div().mt(px(drop)).truncate().text_color(look.text_secondary).child(name))
                .child(text(large, 500, 18., 21.6))
                .children(own.map(|own| own.mt(px(drop)).text_color(look.text_muted)))
        };

        let bars: Vec<_> = segments
            .iter()
            .zip(&slots)
            .enumerate()
            .filter(|_| width > 0.)
            .map(|(index, (segment, slot))| {
                let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), segment.id.clone());
                let spring_of = |name, target, window: &mut Window, cx: &mut App| spring(part(&id, name), target, motion::SMOOTH.with_epsilon(0.0002), window, cx);
                let start = spring_of("start", slot.start, window, cx);
                let end = spring_of("end", slot.end, window, cx);
                let inside = matches!(slot.named, Named::Full | Named::Short);
                let quick = Transition::new(duration::FAST).easing(motion::easing(motion::STANDARD));
                let inside = transition(part(&id, "inside"), if inside { 1. } else { 0. }, quick, window, cx);
                let full = slot.named == Named::Full;
                let long = label::width(segment.label.clone(), 0., &label::styled(window, inherited.clone(), 400, 12., look(cx).foreground), window);
                let named = spring(part(&id, "named"), if full { 1. } else { 0. }, motion::MORPH.with_epsilon(0.002), window, cx);
                let figure = rolling(part(&id, "figure"), slot.share, percent(slot.share), 12., 16., window, cx);
                let (left, right) = (start * width + (start * width).min(1.), end * width - ((1. - end) * width).min(1.));
                let look = look(cx);
                let strength = if active == Some(index) { 0.62 } else { 0.42 };
                div()
                    .id(id)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(left))
                    .w(px((right - left).max(0.)))
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(mix(segment.color, strength, look.surface))
                    .opacity(if active.is_some_and(|active| active != index) { 0.5 } else { 1. })
                    .transition_colors(duration::FAST)
                    .child(
                        div().absolute().top_0().bottom_0().right_0().w(px(3.)).bg(segment.color).opacity((((end - start) * width - 4.) / 6.).clamp(0., 1.)),
                    )
                    .when(inside > 0., |bar| {
                        bar.child(
                            div()
                                .absolute()
                                .top(px(14.))
                                .left(px(start * width + 10. - left))
                                .flex()
                                .opacity(inside)
                                .child(
                                    div()
                                        .flex_none()
                                        .overflow_hidden()
                                        .w(long * named)
                                        .mr(px(5. * named))
                                        .opacity(named)
                                        .font_weight(gpui_kit::FontWeight::NORMAL)
                                        .whitespace_nowrap()
                                        .child(segment.label.clone()),
                                )
                                .child(figure),
                        )
                    })
            })
            .collect();

        let lane = spring(part(&id, "lane"), if outside.is_empty() { 0. } else { LANE }, motion::SMOOTH, window, cx);
        let under: Vec<_> = outside
            .iter()
            .map(|label| {
                let segment = &segments[label.index];
                let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), format!("under {}", segment.id).into());
                let x = spring(part(&id, "x"), label.x, motion::SMOOTH, window, cx);
                let anchor = spring(part(&id, "anchor"), label.anchor, motion::SMOOTH, window, cx);
                let middle = x + label.width / 2.;
                let color = look(cx).border_strong;
                let line = canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let at = |x: f32, y: f32| -> Point<Pixels> { bounds.origin + point(px(x), px(y)) };
                        let mut path = PathBuilder::stroke(px(1.));
                        path.move_to(at(anchor, 0.));
                        path.cubic_bezier_to(at(middle, 15.), at(anchor, 10.), at(middle, 6.));
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                    },
                );
                let figure = rolling(part(&id, "figure"), shares[label.index], percent(shares[label.index]), 12., 16.8, window, cx);
                let words = text(div(), 500, 12., 16.8)
                    .absolute()
                    .top(px(18.))
                    .left(px(x))
                    .flex()
                    .gap(px(4.))
                    .whitespace_nowrap()
                    .when(label.named, |words| {
                        words.child(div().font_weight(gpui_kit::FontWeight::NORMAL).text_color(look(cx).text_secondary).child(segment.label.clone()))
                    })
                    .child(figure);
                (line.absolute().size_full(), words)
            })
            .collect();

        let legend: Vec<_> = segments
            .iter()
            .enumerate()
            .map(|(index, segment)| {
                let on = !hidden.contains(&segment.id);
                let elapsed = refused.as_ref().filter(|(id, _)| *id == segment.id).map(|(_, since)| now.saturating_duration_since(*since));
                let elapsed = elapsed.filter(|elapsed| *elapsed < SHAKE && !look(cx).reduced_motion);
                if elapsed.is_some() {
                    window.request_animation_frame();
                }
                let figure = if on { percent(shares[index]) } else { "Off".into() };
                let look = look(cx);
                let (entered, clicked, own, count) = (state.clone(), state.clone(), segment.clone(), shown.len());
                let over = segment.id.clone();
                let button = Button::new((id.clone(), format!("toggle {}", segment.id)))
                    .variant(Variant::Ghost)
                    .size_of(Size::Sm)
                    .name(format!("{} {figure}", segment.label))
                    .on_click(move |_, _, cx| clicked.update(cx, |state, cx| state.toggle(&own, count, cx)))
                    .child(
                        div()
                            .relative()
                            .left(px(elapsed.map_or(0., shake)))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_color(look.text_secondary)
                            .child(
                                div()
                                    .size(px(12.))
                                    .rounded(radius::SM)
                                    .border_1()
                                    .border_color(look.border_strong)
                                    .when(on, |swatch| swatch.bg(segment.color)),
                            )
                            .child(div().when(!on, |name| name.line_through()).child(segment.label.clone())),
                    )
                    .child(div().font_features(tabular()).child(figure));
                div()
                    .id((id.clone(), format!("item {}", segment.id)))
                    .role(Role::ListItem)
                    .on_hover(move |is, _, cx| {
                        entered.update(cx, |state, cx| {
                            let id = (*is && on).then(|| over.clone());
                            state.point_at(id, cx);
                        })
                    })
                    .child(button)
            })
            .collect();

        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::CONTROL, 0., 1., cx));
        let spoken = shown.iter().map(|segment| format!("{} {}", segment.label, percent(segment.value / total))).collect::<Vec<_>>().join(", ");
        let (measured, seen, left, pressed, keys) = (state.clone(), state.clone(), state.clone(), state.clone(), state);
        let places: Rc<Vec<(SharedString, f32, f32)>> = Rc::new(segments.iter().zip(&slots).map(|(segment, slot)| (segment.id.clone(), slot.start, slot.end)).collect());
        let find = {
            move |at: Pixels, state: &Entity<State>, cx: &mut App| {
                state.update(cx, |state, cx| {
                    let x = f32::from(at - state.origin) / state.width;
                    if let Some((id, ..)) = places.iter().find(|(_, start, end)| end > start && x >= *start && x < *end) {
                        let id = Some(id.clone());
                        state.point_at(id, cx);
                    }
                })
            }
        };
        let find_pressed = find.clone();
        let on_key = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            let last = shown.len().checked_sub(1);
            let Some(last) = last.filter(|_| !event.keystroke.modifiers.modified()) else { return };
            let at = active.and_then(|active| shown.iter().position(|segment| segment.id == segments[active].id));
            let to = match event.keystroke.key.as_str() {
                "right" | "down" => at.map_or(0, |at| (at + 1) % shown.len()),
                "left" | "up" => at.filter(|at| *at > 0).map_or(last, |at| at - 1),
                "home" => 0,
                "end" => last,
                "escape" => return keys.update(cx, |state, cx| state.point_at(None, cx)),
                "enter" | "space" => {
                    if let Some(at) = at {
                        window.prevent_default();
                        cx.stop_propagation();
                        keys.update(cx, |state, cx| state.toggle(&shown[at], shown.len(), cx));
                    }
                    return;
                }
                _ => return,
            };
            window.prevent_default();
            cx.stop_propagation();
            let segment = &shown[to];
            keys.update(cx, |state, cx| {
                state.said = format!("{}, {}, {}.", segment.label, percent(segment.value / total), value(segment.value)).into();
                state.point_at(Some(segment.id.clone()), cx);
            });
        };

        let look = look(cx);
        div()
            .id(id.clone())
            .role(Role::Figure)
            .aria_label(title.clone())
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(10.))
            .text_color(look.foreground)
            .child(div().flex().flex_wrap().min_w_0().items_end().justify_between().gap_x(px(12.)).gap_y(px(6.)).child(text(div(), 500, 16., 24.).child(title.clone())).child(readout))
            .child(
                text(div(), 500, 12., 16.)
                    .id(part(&id, "track"))
                    .role(Role::Group)
                    .aria_label(format!("{title}: {spoken}. Use the arrow keys to read each share."))
                    .track_focus(&focus.tab_stop(true))
                    .on_key_down(on_key)
                    .on_mouse_move(move |event, _, cx| find(event.position.x, &seen, cx))
                    .on_mouse_down(MouseButton::Left, move |event, _, cx| find_pressed(event.position.x, &pressed, cx))
                    .on_hover(move |is, _, cx| {
                        if !is {
                            left.update(cx, |state, cx| state.point_at(None, cx))
                        }
                    })
                    .relative()
                    .h(px(44.))
                    .child(div().relative().size_full().overflow_hidden().rounded(radius::CONTROL).bg(look.surface_muted).children(bars))
                    .on_prepaint(move |bounds, _, cx| {
                        measured.update(cx, |state, cx| {
                            state.origin = bounds.origin.x;
                            if state.width != f32::from(bounds.size.width) {
                                state.width = bounds.size.width.into();
                                cx.notify();
                            }
                        })
                    })
                    .children(ring),
            )
            .child(
                div().relative().mt(px(-10.)).h(px(lane)).overflow_hidden().children(under.into_iter().map(|(line, words)| div().absolute().inset_0().child(line).child(words))),
            )
            .child(div().id(part(&id, "legend")).role(Role::List).aria_label(format!("{title} segments")).ml(px(-8.)).flex().flex_wrap().gap_x(px(4.)).gap_y(px(2.)).children(legend))
            .child(div().id(part(&id, "said")).role(Role::Status).aria_label(said).absolute().size(px(1.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(text: &str) -> f32 {
        text.chars().count() as f32 * 6.
    }

    fn percent(share: f64) -> String {
        format!("{:.1}%", share * 100.)
    }

    fn names() -> Vec<SharedString> {
        ["Input", "Cache read", "Cache write", "Output"].map(Into::into).to_vec()
    }

    #[test]
    fn shares_take_their_part_and_a_name_that_fits() {
        let slots = slots(&names(), &[0.5, 0.4, 0.08, 0.02], None, 400., &measure, &percent);
        assert_eq!(slots.iter().map(|slot| slot.named).collect::<Vec<_>>(), [Named::Full, Named::Full, Named::Outside, Named::Outside]);
        assert!((slots[3].end - 1.).abs() < 1e-5);
        assert_eq!(slots[1].start, 0.5);
    }

    #[test]
    fn the_active_share_makes_room_for_its_name() {
        let slots = slots(&names(), &[0.5, 0.4, 0.08, 0.02], Some(3), 400., &measure, &percent);
        // "Output 2.0%" is 66 px and needs 30 more.
        assert!((slots[3].end - slots[3].start - 0.24).abs() < 1e-5);
        assert_eq!(slots[3].named, Named::Full);
        assert!((slots[0].end - 0.5 * 0.76 / 0.98).abs() < 1e-5);
    }

    #[test]
    fn a_share_that_is_out_takes_no_room() {
        let slots = slots(&names(), &[0., 1., 0., 0.], None, 400., &measure, &percent);
        assert_eq!(slots[0], Slot { share: 0., start: 0., end: 0., named: Named::No });
        assert_eq!((slots[1].start, slots[1].end), (0., 1.));
    }

    #[test]
    fn names_under_the_bar_stay_apart_and_inside() {
        let slots = slots(&names(), &[0.5, 0.4, 0.08, 0.02], None, 400., &measure, &percent);
        let labels = outside(&names(), &slots, 400., &measure, &percent);
        assert!(labels.iter().all(|label| label.named));
        assert!(labels[0].x + labels[0].width + BETWEEN <= labels[1].x + 1e-3);
        assert!(labels[1].x + labels[1].width <= 400.);
        // In a narrow bar the shares go alone.
        assert!(outside(&names(), &slots, 100., &measure, &percent).iter().all(|label| !label.named));
    }

    #[test]
    fn a_refused_label_shakes_and_rests() {
        assert_eq!(shake(Duration::ZERO), 0.);
        assert!(shake(SHAKE.mul_f32(0.25)) < -2.9);
        assert_eq!(shake(SHAKE), 0.);
    }
}
