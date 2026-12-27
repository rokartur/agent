//! The small parts of the appearance page (`appearance-controls.tsx`, `appearance.css`): a section, its rows and their
//! fold, a range, a choice, a font field and the color picker of a chip.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{Escape, InputEvent};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, ElementId, Entity, FocusHandle, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Role, SharedString,
    Subscription, Window, canvas, div, point, px, relative,
};

use super::model::{self, Limits, Settings};
use super::{has_font, preview, set};
use crate::look::{color, fade, look, radius, shadow, text};
use crate::ui::kit::dropdown_menu::dropdown_menu;
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::menu::Item;
use crate::ui::kit::popover::{Align, Popover};
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::{focus_ring, focus_visible, part, tabular};
use crate::ui::settings::layout::{anchor, glyph_button, press};

/// The parts of a card one under the other. Only two rows that follow each other have a line between them.
#[derive(Default)]
pub(super) struct Lines(Vec<(bool, AnyElement)>);

impl Lines {
    pub fn row(mut self, row: impl IntoElement) -> Lines {
        self.0.push((true, row.into_any_element()));
        self
    }

    pub fn rows(self, rows: impl IntoIterator<Item = AnyElement>) -> Lines {
        rows.into_iter().fold(self, Lines::row)
    }

    pub fn other(mut self, element: impl IntoElement) -> Lines {
        self.0.push((false, element.into_any_element()));
        self
    }

    pub fn stack(self, gap: f32, cx: &App) -> Div {
        let line = look(cx).border;
        let mut before = false;
        div().flex().flex_col().gap(px(gap)).children(self.0.into_iter().map(move |(row, element)| {
            let ruled = row && std::mem::replace(&mut before, row);
            before = row;
            div().when(ruled, |slot| slot.border_t_1().border_color(line)).child(element)
        }))
    }
}

pub(super) fn card(lines: Lines, cx: &App) -> Div {
    let look = look(cx);
    lines.stack(0., cx).rounded(radius::XL).border_1().border_color(look.border).bg(look.surface)
}

pub(super) fn section(title: &'static str, id: Option<&'static str>, lines: Lines, window: &mut Window, cx: &mut App) -> AnyElement {
    let heading = text(div(), 600, 13., 18.).id("heading").role(Role::Heading).aria_level(2).pb(px(8.)).text_color(look(cx).text_secondary).child(title);
    let body = div().flex().flex_col().child(heading).child(card(lines, cx));
    match id {
        Some(id) => anchor(body, id, window, cx),
        None => body.id(title),
    }
    .role(Role::Region)
    .aria_label(title)
    .into_any_element()
}

/// A row's own box. A stacked one has its parts one under the other.
pub(super) fn plain_row(stacked: bool) -> Div {
    let row = div().flex().px(px(16.)).py(px(12.)).min_h(px(56.));
    if stacked { row.flex_col().gap(px(10.)) } else { row.flex_wrap().items_center().justify_between().gap_x(px(16.)).gap_y(px(8.)) }
}

/// The title of a row over what it does: beside its control when there is room, above it when there is not.
pub(super) fn words(title: impl Into<SharedString>, description: impl Into<SharedString>, cx: &App) -> Div {
    let line = text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(description.into());
    div().flex().flex_col().gap(px(2.)).min_w_0().flex_1().flex_basis(px(224.)).child(text(div(), 500, 14., 20.).child(title.into())).child(line)
}

fn control(control: impl IntoElement) -> Div {
    div().flex().items_center().gap(px(10.)).flex_initial().min_w_0().max_w_full().child(control)
}

pub(super) fn row(id: Option<&'static str>, title: &'static str, description: impl Into<SharedString>, given: impl IntoElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let row = plain_row(false).child(words(title, description, cx)).child(control(given));
    match id {
        Some(id) => anchor(row, id, window, cx).role(Role::Group).aria_label(title).into_any_element(),
        None => row.id(title).into_any_element(),
    }
}

/// The rows few people change, folded at the end of a section until they are asked for: a `<details>`.
pub(super) fn fold(open: bool, toggle: impl Fn(&mut Window, &mut App) + 'static, rows: impl FnOnce(&mut Window, &mut App) -> Lines, window: &mut Window, cx: &mut App) -> AnyElement {
    let color = look(cx).foreground;
    // The browser's own marker: a triangle two thirds of the text's size, standing on its baseline.
    let marker = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let size = bounds.size.width;
            let corners = if open { [(0., 0.07), (0.5, 0.93), (1., 0.07)] } else { [(0., 0.), (0., 1.), (0.86, 0.5)] };
            let corners = corners.map(|(x, y)| bounds.origin + point(size * x, size * y));
            let mut path = PathBuilder::fill();
            path.move_to(corners[0]);
            path.line_to(corners[1]);
            path.line_to(corners[2]);
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(9.75))
    .mt(px(1.));
    let summary = press("advanced", "Advanced", radius::SM, 1., window, cx).data("tag", "summary");
    let summary = text(summary, 500, 14., 20.).w_full().justify_start().gap(px(2.5)).aria_expanded(open).on_click(move |_, window, cx| toggle(window, cx)).child(marker).child("Advanced");
    let rows = open.then(|| rows(window, cx).stack(12., cx).mt(px(12.)));
    plain_row(true).gap_0().child(summary).children(rows).into_any_element()
}

/// One of a few values, by their labels.
pub(super) fn choice<T: Copy + PartialEq + 'static>(
    label: &'static str,
    options: &'static [(T, &'static str)],
    value: T,
    change: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> SegmentedControl {
    let chosen = options.iter().position(|(option, _)| *option == value).unwrap_or_default();
    // The muted gray is a shade short of 4.5:1 on the track in the light theme.
    SegmentedControl::new(label, label, options.iter().map(|(_, label)| *label), chosen).idle(look(cx).text_secondary).on_choose(move |at, window, cx| change(options[at].0, window, cx))
}

pub(super) fn toggle(label: &'static str, on: bool, change: impl Fn(bool, &mut Settings) + 'static) -> Switch {
    Switch::new(label, on).name(label).on_change(move |on, _, cx| drop(set(cx, |settings| change(on, settings))))
}

pub(super) fn percent(value: u16) -> String {
    format!("{value}%")
}

pub(super) fn pixels(value: u16) -> String {
    format!("{value} px")
}

pub(super) fn milliseconds(value: u16) -> String {
    if value == 0 { "Off".into() } else { format!("{value} ms") }
}

type Move = Rc<dyn Fn(u16, &mut Window, &mut App)>;

/// A range as the browser's: it previews as it moves, and commits once when a drag ends and with every key.
#[derive(IntoElement)]
pub(super) struct Range {
    label: SharedString,
    value: u16,
    limits: Limits,
    step: u16,
    format: fn(u16) -> String,
    preview: Move,
    commit: Move,
}

const THUMB: f32 = 16.;

#[derive(Default)]
struct Drag {
    bounds: Bounds<Pixels>,
    /// How far from the middle of the thumb it was taken, and the value it is at.
    held: Option<(f32, u16)>,
}

impl Range {
    pub fn new(
        label: impl Into<SharedString>,
        value: u16,
        limits: Limits,
        format: fn(u16) -> String,
        preview: impl Fn(u16, &mut Window, &mut App) + 'static,
        commit: impl Fn(u16, &mut Window, &mut App) + 'static,
    ) -> Range {
        Range { label: label.into(), value, limits, step: 1, format, preview: Rc::new(preview), commit: Rc::new(commit) }
    }

    /// A range over a setting.
    pub fn of(label: impl Into<SharedString>, value: u16, limits: Limits, format: fn(u16) -> String, field: fn(&mut Settings) -> &mut u16) -> Range {
        Range::new(
            label,
            value,
            limits,
            format,
            move |value, _, cx| preview(cx, Some(|settings: &mut Settings| *field(settings) = value)),
            move |value, _, cx| drop(set(cx, |settings| *field(settings) = value)),
        )
    }

    pub fn step(mut self, step: u16) -> Range {
        self.step = step;
        self
    }
}

/// The value a share of the way between the limits, on a step.
fn value_at(share: f32, (least, most): Limits, step: u16) -> u16 {
    let steps = (share.clamp(0., 1.) * f32::from(most - least) / f32::from(step)).round() as u16;
    (least + steps * step).min(most)
}

/// Where a key takes the value, as Chromium has it: a page is a tenth of the whole.
fn keyed(key: &str, value: u16, (least, most): Limits, step: u16) -> Option<u16> {
    let page = ((most - least) / 10).max(step) / step * step;
    Some(match key {
        "left" | "down" => value.saturating_sub(step).max(least),
        "right" | "up" => (value + step).min(most),
        "pagedown" => value.saturating_sub(page).max(least),
        "pageup" => (value + page).min(most),
        "home" => least,
        "end" => most,
        _ => return None,
    })
}

impl RenderOnce for Range {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Range { label, value, limits, step, format, preview, commit } = self;
        let id = ElementId::Name(label.clone());
        let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let drag = window.use_keyed_state(part(&id, "drag"), cx, |_, _| Drag::default());
        let ring = focus_visible(&focus, window).then(|| focus_ring(px(THUMB / 2.), 2., 2., cx));
        let (least, most) = limits;
        let share = f32::from(value - least) / f32::from(most - least);
        let look = look(cx);
        let track = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(10.))
            .h(px(4.))
            .rounded(px(2.))
            .overflow_hidden()
            .bg(look.surface_muted)
            .child(div().h_full().w(relative(share)).rounded_l(px(2.)).bg(look.accent))
            .child(div().absolute().inset_0().rounded(px(2.)).border_1().border_color(look.border));
        let thumb = div()
            .absolute()
            .top(px(4.))
            .left(relative(share))
            .ml(px(-THUMB * share))
            .size(px(THUMB))
            .rounded_full()
            .bg(look.surface_raised)
            .border_2()
            .border_color(look.accent)
            .shadow(vec![shadow(0.2, 1., 2., 0.)])
            .children(ring);
        let secondary = look.text_secondary;
        // The value a pointer at `x` asks for, `off` from the middle of the thumb.
        let at = move |bounds: Bounds<Pixels>, x: Pixels, off: f32| value_at((f32::from(x - bounds.left()) - off - THUMB / 2.) / (f32::from(bounds.size.width) - THUMB), limits, step);
        let down = {
            let (drag, preview) = (drag.clone(), preview.clone());
            move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                let bounds = drag.read(cx).bounds;
                let middle = THUMB / 2. + share * (f32::from(bounds.size.width) - THUMB);
                let off = f32::from(event.position.x - bounds.left()) - middle;
                let off = if off.abs() <= THUMB / 2. { off } else { 0. };
                let next = at(bounds, event.position.x, off);
                drag.update(cx, |drag, _| drag.held = Some((off, next)));
                if next != value {
                    preview(next, window, cx);
                }
            }
        };
        let follow = {
            let (drag, commit) = (drag.clone(), commit.clone());
            canvas(
                {
                    let drag = drag.clone();
                    move |bounds, _, cx| drag.update(cx, |drag, _| drag.bounds = bounds)
                },
                move |_, _, window, _| {
                    let moved = drag.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        let Some((off, now)) = moved.read(cx).held.filter(|_| phase.bubble()) else { return };
                        let next = at(moved.read(cx).bounds, event.position.x, off);
                        if next != now {
                            moved.update(cx, |drag, _| drag.held = Some((off, next)));
                            preview(next, window, cx);
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                        if phase.bubble()
                            && let Some((_, now)) = drag.update(cx, |drag, _| drag.held.take())
                        {
                            commit(now, window, cx);
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        };
        let slider = div()
            .id(id)
            .track_focus(&focus.clone().tab_stop(true))
            .role(Role::Slider)
            .aria_label(label)
            .aria_value(format(value))
            .aria_numeric_value(value.into())
            .aria_min_numeric_value(least.into())
            .aria_max_numeric_value(most.into())
            .aria_numeric_value_step(step.into())
            .relative()
            .flex_1()
            .flex_basis(px(200.))
            .w(px(200.))
            .min_w_0()
            .max_w_full()
            .h(px(24.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, down)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let Some(next) = keyed(&event.keystroke.key, value, limits, step) else { return };
                cx.stop_propagation();
                if next != value {
                    commit(next, window, cx);
                }
            })
            .child(track)
            .child(thumb)
            .child(follow);
        let shown = text(div(), 400, 13., 19.5).min_w(px(52.)).flex_none().text_right().font_features(tabular()).text_color(secondary).child(format(value));
        div().flex().items_center().gap(px(10.)).min_w_0().max_w_full().child(slider).child(shown)
    }
}

// ---- fonts ----

/// A list of families as the user reads it: without the quotes CSS needs.
fn unquoted(list: &str) -> String {
    model::families(list).join(", ")
}

/// What the line under a font field says of what is typed in it.
fn font_note(typed: &str, installed: impl Fn(&str) -> bool) -> String {
    if typed.trim().is_empty() {
        return "Using the default.".into();
    }
    let names = model::families(typed);
    if names.is_empty() {
        return "Not a font name: use plain names separated by commas.".into();
    }
    let missing: Vec<String> = names.into_iter().filter(|name| !installed(name)).collect();
    if missing.is_empty() { "Installed.".into() } else { format!("Not found on this device: {}. The next font in the list is used.", missing.join(", ")) }
}

/// The families of one kind of text: shown while they are typed, kept when the field is left or Enter is pressed, and
/// dropped by Escape.
pub(super) struct FontField {
    label: SharedString,
    input: Entity<InputState>,
    field: fn(&mut Settings) -> &mut String,
    suggestions: &'static [&'static str],
    typing: bool,
    /// Escape leaves the field, and what was typed is not kept then.
    cancelled: bool,
    _typed: Subscription,
}

impl FontField {
    pub fn new(label: impl Into<SharedString>, field: fn(&mut Settings) -> &mut String, suggestions: &'static [&'static str], window: &mut Window, cx: &mut Context<FontField>) -> FontField {
        let kept = unquoted(field(&mut super::appearance(cx).shown.clone()));
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Default").default_value(kept));
        let typed = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            let (typed, field) = (input.read(cx).value().to_string(), this.field);
            match event {
                InputEvent::Focus => this.typing = true,
                InputEvent::Change if this.typing => {
                    cx.defer(move |cx| preview(cx, Some(|settings: &mut Settings| *field(settings) = typed)));
                }
                InputEvent::PressEnter { .. } => window.blur(cx),
                InputEvent::Blur => {
                    this.typing = false;
                    if !std::mem::take(&mut this.cancelled) {
                        cx.defer(move |cx| drop(set(cx, |settings| *field(settings) = typed)));
                    }
                }
                _ => {}
            }
            cx.notify();
        });
        FontField { label: label.into(), input, field, suggestions, typing: false, cancelled: false, _typed: typed }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancelled = true;
        window.blur(cx);
        // Back to what is kept, once the preview is gone.
        cx.defer(|cx| preview(cx, None::<fn(&mut Settings)>));
    }
}

impl Render for FontField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kept = unquoted((self.field)(&mut super::appearance(cx).shown.clone()));
        if !self.typing && *self.input.read(cx).value() != *kept {
            self.input.update(cx, |input, cx| input.set_value(kept, window, cx));
        }
        let note = font_note(&self.input.read(cx).value(), |name| has_font(name, cx));
        let installed: Vec<&'static str> = self.suggestions.iter().copied().filter(|name| has_font(name, cx)).collect();
        let (field, typing) = (self.field, self.typing);
        let name: SharedString = format!("Fonts for {}", self.label).into();
        let fonts = dropdown_menu("fonts").trigger(move |trigger| Arrow { name, typing, trigger }).content(move |items, _, _| {
            items.items(installed.iter().map(|font| {
                let font = *font;
                Item::new(font).on_select(move |_, cx| drop(set(cx, |settings| *field(settings) = font.into())))
            }))
        });
        div()
            .min_w_0()
            .flex_1()
            .relative()
            .group(FONT_FIELD)
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.cancel(window, cx)))
            .child(Input::new(&self.input, self.label.clone()).labelled().description(note).pr(px(32.)))
            // Over the end of the field, whose label is 26 px high.
            .child(div().absolute().right(px(6.)).top(px(32.)).child(fonts))
    }
}

const FONT_FIELD: &str = "font field";

/// The arrow of a field with suggestions: there while the field is under the pointer or in use, as the browser's.
#[derive(IntoElement)]
struct Arrow {
    name: SharedString,
    typing: bool,
    trigger: crate::ui::kit::overlay::Trigger,
}

impl RenderOnce for Arrow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (open, focus) = (self.trigger.open, self.trigger.focus);
        let shown = open || self.typing || focus.is_focused(window);
        let button = glyph_button("fonts", "chevron-down", 14., self.name, window, cx).track_focus(&focus).aria_expanded(open);
        button.when(!shown, |button| button.opacity(0.).group_hover(FONT_FIELD, |style| style.opacity(1.)))
    }
}

// ---- colors ----

/// The color a chip shows for a palette's value, which may be `ACCENT[aa]`.
pub(super) fn chip_color(value: &str, cx: &App) -> Option<Hsla> {
    super::themes::is_color(value).then(|| color::parse(&value.replace("ACCENT", &crate::look::accent_text(cx)), &|_| None)).flatten().map(color::hsla)
}

/// The chip of a color with a picker behind it: the browser had the system's own.
pub(super) fn chip(token: &'static str, label: &'static str, shown: Option<Hsla>, change: impl Fn(String, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let look = look(cx);
    let (border, name) = (look.border_strong, SharedString::from(format!("Pick {label} color")));
    let title = name.clone();
    let change = Rc::new(change);
    let id = move |part: &str| ElementId::Name(format!("{token} {part}").into());
    Popover::new(id("picker"))
        .align(Align::Start)
        .name(name.clone())
        .w(px(300.))
        .trigger(move |trigger| {
            gpui_kit::base::Button::new(id("chip"))
                .track_focus(&trigger.focus)
                .accessibility_label(name)
                .size(px(28.))
                .flex_none()
                .rounded(radius::MD)
                .border_1()
                .border_color(border)
                .bg(shown.unwrap_or_else(gpui_kit::transparent_black))
                .cursor_pointer()
        })
        .content(move |_, window, cx| {
            // Its own three numbers: a gray has no hue to read back from the color.
            let start = shown.filter(|color| color.a > 0.).unwrap_or_else(gpui_kit::black);
            let picked = window.use_keyed_state(id("picked"), cx, |_, _| [(start.h * 360.).round() as u16, (start.s * 100.).round() as u16, (start.l * 100.).round() as u16]);
            let now = *picked.read(cx);
            let slider = |at: usize, label: &'static str, most: u16, format: fn(u16) -> String| {
                let (picked, change) = (picked.clone(), change.clone());
                let go: Move = Rc::new(move |value, window, cx| {
                    let [h, s, l] = picked.update(cx, |picked, cx| {
                        picked[at] = value;
                        cx.notify();
                        *picked
                    });
                    change(color::hex(color::of(gpui_kit::hsla(f32::from(h) / 360., f32::from(s) / 100., f32::from(l) / 100., 1.))), window, cx);
                });
                let ended = go.clone();
                let range = Range::new(label, now[at], (0, most), format, move |value, window, cx| go(value, window, cx), move |value, window, cx| ended(value, window, cx));
                div().flex().flex_col().child(text(div(), 400, 12., 16.).text_color(crate::look::look(cx).text_secondary).child(label)).child(range)
            };
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(text(div(), 500, 14., 20.).child(title))
                .child(slider(0, "Hue", 360, |value| format!("{value}°")))
                .child(slider(1, "Saturation", 100, percent))
                .child(slider(2, "Lightness", 100, percent))
        })
        .into_any_element()
}

/// The panel whose movement shows how long panels take, on its stage.
pub(super) fn panel_demo(open: bool, lasts: Duration, window: &mut Window, cx: &mut App) -> AnyElement {
    use gpui_kit::base::motion::{Transition, transition};
    // `ease-out`. Its end is where the panel is: with no time given it is there at once.
    let away = if open { 0. } else { 1. };
    let away = if lasts.is_zero() { away } else { transition("panel demo", away, Transition::new(lasts).easing(crate::ui::kit::motion::easing([0., 0., 0.58, 1.])), window, cx) };
    let look = look(cx);
    let panel = div()
        .id("panel demo")
        .data("testid", "panel-demo")
        .data("class", "appearance-panel-demo")
        .data("open", open)
        .absolute()
        .top(px(6.))
        .bottom(px(6.))
        .left(relative(-0.418 * away))
        .ml(px(6.))
        .w(relative(0.38))
        .rounded(radius::MD)
        .bg(look.surface_muted)
        .border_1()
        .border_color(look.border_strong);
    div().relative().h(px(56.)).rounded(radius::LG).border_1().border_color(look.border).bg(look.background).overflow_hidden().child(panel).into_any_element()
}

/// What a kind of text looks like, in the font and size it has.
pub(super) fn sample(kind: Sample, cx: &App) -> AnyElement {
    let look = look(cx);
    let choice = &look.choice;
    let (font, size, lines): (_, _, &[&str]) = match kind {
        Sample::Interface => (&look.sans, choice.interface_size, &["Sessions, projects and settings read at this size. The quick brown fox."]),
        Sample::Prompt => (&look.composer, choice.prompt_size, &["Explain why the build fails on Windows."]),
        Sample::Code => (&look.mono, choice.code_size, &["const answer = 42; // diff and editor text", "function add(a, b) { return a + b }"]),
        Sample::Terminal => (&look.terminal, choice.terminal_size, &["$ agent --resume", "ready"]),
    };
    let size = choice.fixed(size);
    let own_width = matches!(kind, Sample::Code | Sample::Terminal);
    let terminal = kind == Sample::Terminal;
    let name = match kind {
        Sample::Interface => "interface",
        Sample::Prompt => "prompt",
        Sample::Code => "code",
        Sample::Terminal => "terminal",
    };
    let frame = div().id(("sample", kind as usize)).data("testid", format!("sample-{name}")).px(px(12.)).py(px(10.)).rounded(radius::LG).border_1().border_dashed().border_color(look.border_strong);
    frame
        .bg(if terminal { gpui_kit::rgb(0x101014).into() } else { look.background })
        .when(terminal, |frame| frame.text_color(gpui_kit::rgb(0xe6e6ea)))
        .font(font.clone())
        .text_size(px(size))
        .line_height(px(size * 1.5))
        .when(own_width, |frame| frame.overflow_x_scroll().whitespace_nowrap())
        .children(lines.iter().map(|line| div().child(*line)))
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sample {
    Interface,
    Prompt,
    Code,
    Terminal,
}

/// Small words in the second color, `text-xs text-secondary`.
pub(super) fn aside(words: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(words.into())
}

/// The ring of the card that is chosen: 2 px of the accent, one of them past its edge.
pub(super) fn chosen_ring(cx: &App) -> Div {
    div().absolute().inset(px(-2.)).rounded(px(11.)).border_2().border_color(look(cx).accent)
}

/// How many cards of at least `least` stand beside each other in `room`, 12 px between them.
pub(super) fn columns(room: f32, least: f32) -> u16 {
    ((room + 12.) / (least + 12.)).floor().max(1.) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_stands_on_its_steps() {
        assert_eq!(value_at(-1., (50, 200), 1), 50);
        assert_eq!(value_at(0.5, (50, 200), 1), 125);
        assert_eq!(value_at(2., (50, 200), 1), 200);
        assert_eq!([0.01, 0.02, 0.51].map(|share| value_at(share, (0, 400), 10)), [0, 10, 200]);
    }

    #[test]
    fn the_keys_of_a_range_are_the_browser_s() {
        let go = |key, value| keyed(key, value, (0, 400), 10);
        assert_eq!([go("end", 0), go("left", 400), go("home", 390), go("right", 0), go("left", 0)], [Some(400), Some(390), Some(0), Some(10), Some(0)]);
        assert_eq!([go("pageup", 0), go("pagedown", 30), go("a", 3)], [Some(40), Some(0), None]);
        assert_eq!(keyed("pageup", 12, (12, 20), 1), Some(13));
    }

    #[test]
    fn a_font_field_says_what_it_uses() {
        let note = |typed: &str| font_note(typed, |name| name == "Inter");
        assert_eq!(note("  "), "Using the default.");
        assert_eq!(note("x; } body { color: red"), "Not a font name: use plain names separated by commas.");
        assert_eq!(note("Nope Sans, Inter"), "Not found on this device: Nope Sans. The next font in the list is used.");
        assert_eq!(note("Inter"), "Installed.");
        assert_eq!(unquoted(&model::clean_families("SF Pro Text, Inter")), "SF Pro Text, Inter");
    }

    #[test]
    fn as_many_cards_as_there_is_room_for() {
        assert_eq!([columns(726., 168.), columns(726., 150.), columns(100., 168.), columns(348., 168.)], [4, 4, 1, 2]);
    }
}
