//! `@rokartur/ui/split-bar` as the usage page's `ShareBar` puts it together: a title, one bar cut into shares, and a
//! button for each share that takes it out.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{ElementExt as _, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, ElementId, Entity, FocusHandle, Hsla, KeyDownEvent, MouseButton, PathBuilder, Pixels, Point, Role, SharedString, Window, canvas, div, point, px, relative};

use super::button::{Button, Drawn, Size, Variant};
use super::{focus_ring, focus_visible, label, motion, part, tabular};
use crate::look::{duration, fade, look, mix, radius, text};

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
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, segments: Vec<Segment>, value: impl Fn(f64) -> String + 'static, percent: impl Fn(f64) -> String + 'static) -> SplitBar {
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
        // The active one is as wide as its name needs, give or take what a float loses.
        let long = (end - start) * width + 0.01;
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
    /// The bar itself said what is active, no button under it.
    by_bar: bool,
}

impl State {
    fn point_at(&mut self, id: Option<SharedString>, cx: &mut Context<State>) {
        if self.active != id {
            self.active = id;
            cx.notify();
        }
    }

    /// The pointer left the bar or a button. It may have come to the next one before that.
    fn leave(&mut self, by_bar: bool, id: Option<&SharedString>, cx: &mut Context<State>) {
        if self.by_bar == by_bar && id.is_none_or(|id| self.active.as_ref() == Some(id)) {
            self.point_at(None, cx);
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

/// What stands at the end of the title: the whole, or the share the pointer is on.
#[derive(Clone)]
struct Readout {
    color: Option<Hsla>,
    name: SharedString,
    large: f64,
    own: Option<f64>,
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

/// `RollingNumber`: each digit turns to its new value like a wheel.
fn rolling(id: ElementId, value: f64, written: String, size: f32, line: f32, window: &mut Window, cx: &mut App) -> Div {
    motion::wheels(id, value, &written, size, line, 1.2, motion::Wheels::Sprung, window, cx)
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

        let shown_now = match active {
            Some(active) => {
                let Segment { id, label, value: own, color } = segments[active].clone();
                (id, Readout { color: Some(color), name: label, large: shares[active], own: Some(own) })
            }
            None => ("total".into(), Readout { color: None, name: "Total".into(), large: total, own: None }),
        };
        let pose = |there: bool, elapsed: Duration, (seen, away): (f32, f32)| {
            let quick = motion::along(elapsed, duration::FAST, motion::EASE_OUT);
            if there { (seen + (1. - seen) * quick, away * (1. - motion::sprung(elapsed, Duration::from_millis(160)))) } else { (seen * (1. - quick), away + (-6. - away) * quick) }
        };
        let readouts = motion::present(part(&id, "readout"), vec![shown_now], 6., pose, window, cx);
        let readouts = readouts.into_iter().map(|one| {
            let Readout { color, name, large, own } = one.item;
            let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), format!("readout {}", one.key).into());
            let written = if own.is_some() { percent(large) } else { value(large) };
            let large = rolling(part(&id, "large"), large, written, 18., 21.6, window, cx);
            let own = own.map(|own| rolling(part(&id, "own"), own, value(own), 14., 20., window, cx));
            let look = look(cx);
            text(div(), 400, 14., 20.)
                .when(!one.there, |readout| readout.absolute().top_0().right_0())
                .translate(px(0.), px(one.away))
                .fade_blurred(one.seen, px(motion::SUBTLE * (one.away.abs() / 6.).min(1.)))
                .flex()
                .min_w_0()
                .items_start()
                .gap(px(8.))
                .whitespace_nowrap()
                .children(color.map(|color| div().flex_none().self_center().size(px(8.)).rounded(px(2.)).bg(color)))
                .child(div().mt(px(drop)).truncate().text_color(look.text_secondary).child(name))
                .child(text(large, 500, 18., 21.6))
                .children(own.map(|own| own.mt(px(drop)).text_color(look.text_muted)))
        });
        let readout = div().relative().flex().min_w_0().ml_auto().children(readouts.collect::<Vec<_>>());

        let bars: Vec<_> = segments
            .iter()
            .zip(&slots)
            .enumerate()
            // Before the bar is measured no name fits, so they come in once it is.
            .map(|(index, (segment, slot))| {
                let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), segment.id.clone());
                let spring_of = |name, target, window: &mut Window, cx: &mut App| motion::spring(part(&id, name), target, motion::SMOOTH.with_epsilon(0.0002), window, cx);
                let start = spring_of("start", slot.start, window, cx);
                let end = spring_of("end", slot.end, window, cx);
                let inside = matches!(slot.named, Named::Full | Named::Short);
                let quick = Transition::new(duration::FAST).easing(motion::easing(motion::EASE_OUT));
                let inside = transition(part(&id, "inside"), if inside { 1. } else { 0. }, quick, window, cx);
                let full = slot.named == Named::Full;
                let long = label::width(segment.label.clone(), 0., &label::styled(window, inherited.clone(), 400, 12., look(cx).foreground), window);
                let dimmed = if active.is_some_and(|active| active != index) { 0.5 } else { 1. };
                let dimmed = transition(part(&id, "dimmed"), dimmed, Transition::new(duration::STANDARD).easing(motion::easing(motion::STANDARD)), window, cx);
                let named = motion::spring(part(&id, "named"), if full { 1. } else { 0. }, motion::MORPH.with_epsilon(0.002), window, cx);
                let figure = rolling(part(&id, "figure"), slot.share, percent(slot.share), 12., 16., window, cx);
                let (left, right) = (start * width + (start * width).min(1.), end * width - ((1. - end) * width).min(1.));
                let look = look(cx);
                let strength = if active == Some(index) { 0.62 } else { 0.42 };
                div()
                    .id(id)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .map(|bar| if width > 0. { bar.left(px(left)).w(px((right - left).max(0.))) } else { bar.left(relative(start)).w(relative(end - start)) })
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(mix(segment.color, strength, look.surface))
                    .fade(dimmed)
                    .transition_colors(duration::FAST)
                    .child(div().absolute().top_0().bottom_0().right_0().w(px(3.)).bg(segment.color).opacity((((end - start) * width - 4.) / 6.).clamp(0., 1.)))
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

        let lane = motion::spring(part(&id, "lane"), if outside.is_empty() { 0. } else { LANE }, motion::SMOOTH, window, cx);
        let pose = |there: bool, elapsed: Duration, (seen, away): (f32, f32)| {
            let quick = motion::along(elapsed, duration::FAST, motion::EASE_OUT);
            let moved = motion::sprung(elapsed, Duration::from_millis(200));
            if there { (seen + (1. - seen) * quick, away * (1. - moved)) } else { (seen * (1. - quick), away + (-4. - away) * moved) }
        };
        let outside = outside.into_iter().map(|label| (segments[label.index].id.clone(), (label.clone(), shares[label.index]))).collect();
        let under: Vec<_> = motion::present(part(&id, "under"), outside, -4., pose, window, cx)
            .into_iter()
            .filter_map(|one| {
                let (label, share) = one.item;
                let segment = segments.get(label.index)?;
                let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), format!("under {}", segment.id).into());
                let x = motion::spring(part(&id, "x"), label.x, motion::SMOOTH, window, cx);
                let anchor = motion::spring(part(&id, "anchor"), label.anchor, motion::SMOOTH, window, cx);
                let (seen, away) = (one.seen, one.away);
                let middle = x + label.width / 2.;
                let color = fade(look(cx).border_strong, seen);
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
                let figure = rolling(part(&id, "figure"), share, percent(share), 12., 16., window, cx);
                // 16.8 px high on the web, which puts its texts where 16 do; the engine would round it to 17.
                let words = text(div(), 500, 12., 16.)
                    .absolute()
                    .top(px(18.))
                    .left(px(x))
                    .translate(px(0.), px(away))
                    .fade(seen)
                    .flex()
                    .gap(px(4.))
                    .whitespace_nowrap()
                    .when(label.named, |words| words.child(div().font_weight(gpui_kit::FontWeight::NORMAL).text_color(look(cx).text_secondary).child(segment.label.clone())))
                    .child(figure);
                Some((line.absolute().size_full(), words))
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
                    .child(Drawn::new(format!("{} {figure}", segment.label), {
                        let (color, border, ink, label) = (segment.color, look.border_strong, look.text_secondary, segment.label.clone());
                        let away = elapsed.map_or(0., shake);
                        move || {
                            let swatch = div().size(px(12.)).rounded(radius::SM).border_1().border_color(border).when(on, |swatch| swatch.bg(color));
                            let name = div().when(!on, |name| name.line_through()).child(label.clone());
                            let named = div().relative().left(px(away)).flex().items_center().gap(px(8.)).text_color(ink).child(swatch).child(name);
                            div().flex().items_center().gap(px(6.)).child(named).child(div().font_features(tabular()).child(SharedString::from(figure.clone())))
                        }
                    }));
                div()
                    .id((id.clone(), format!("item {}", segment.id)))
                    .role(Role::ListItem)
                    .on_hover(move |is, _, cx| {
                        entered.update(cx, |state, cx| {
                            if !is {
                                state.leave(false, Some(&over), cx);
                            } else if on {
                                state.by_bar = false;
                                state.point_at(Some(over.clone()), cx);
                            }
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
                        state.by_bar = true;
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
                state.by_bar = true;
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
                            left.update(cx, |state, cx| state.leave(true, None, cx))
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
            // Without a share under the bar the empty lane keeps both of its gaps: no row of a grid is less than nothing high.
            .child(div().relative().mt(px(-lane.min(10.))).h(px(lane)).overflow_hidden().children(under.into_iter().map(|(line, words)| div().absolute().inset_0().child(line).child(words))))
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
