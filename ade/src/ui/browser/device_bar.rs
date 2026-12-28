//! The browser tab's device toolbar and the rails around the page under it (`browser-device-toolbar.tsx`): a preset or a
//! size typed in, the page turned on its side, its shape locked, and the edges dragged or stepped with the arrow keys.
//! The controls, their names and their order are T3 Code's (license in web/public/licenses/t3-code-MIT.txt).

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, CursorStyle, Entity, FocusHandle, Focusable as _, KeyDownEvent, MouseButton, MouseDownEvent, PathBuilder, Pixels, Role, SharedString, Subscription, Window,
    canvas, div, point, px,
};

use super::viewport::{self, Direction, Extent, LONGEST, Layout, PRESETS, Preset, RAIL, SHORTEST, TOOLBAR_HEIGHT, Viewport, extent};
use crate::i18n::tr;
use crate::look::{duration, fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::tooltip::tip;
use crate::ui::kit::{focus_ring, focus_visible, tabular};

const RESPONSIVE: &str = "responsive";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Width,
    Height,
}

/// What the two size fields hold while the user types, and which one was typed in last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub width: String,
    pub height: String,
    pub axis: Option<Axis>,
}

impl Typed {
    fn of(size: Extent) -> Typed {
        Typed { width: size.width.to_string(), height: size.height.to_string(), axis: None }
    }
}

/// A typed number as a field of numbers reads it: an empty one is 0, text is none.
fn number(typed: &str) -> f64 {
    let typed = typed.trim();
    if typed.is_empty() { 0. } else { typed.parse().unwrap_or(f64::NAN) }
}

fn may_be(value: f64) -> bool {
    value.fract() == 0. && (SHORTEST..=LONGEST).contains(&value)
}

/// The size the fields ask for, None when it is not one: with a locked shape the field typed in last decides the other.
pub fn typed_size(typed: &Typed, ratio: Option<f64>) -> Option<Extent> {
    let size = extent(number(&typed.width), number(&typed.height));
    if !may_be(size.width) || !may_be(size.height) {
        return None;
    }
    let size = match (ratio, typed.axis) {
        (Some(_), Some(axis)) => {
            let direction = if axis == Axis::Height { Direction { x: 0, y: 1 } } else { Direction { x: 1, y: 0 } };
            viewport::resize(size, extent(0., 0.), 1., direction, ratio)
        }
        _ => size,
    };
    viewport::is_size(size).then_some(size)
}

/// The fields after `value` was typed into one: with a locked shape the other follows, once the value is a size.
pub fn type_dimension(now: Extent, current: Option<&Typed>, axis: Axis, value: &str, ratio: Option<f64>) -> Typed {
    let mut next = current.cloned().unwrap_or_else(|| Typed::of(now));
    next.axis = Some(axis);
    match axis {
        Axis::Width => next.width = value.into(),
        Axis::Height => next.height = value.into(),
    }
    let typed = number(value);
    if ratio.is_none() || !may_be(typed) {
        return next;
    }
    match axis {
        Axis::Width => next.height = viewport::resize(now, extent(typed - now.width, 0.), 1., Direction { x: 1, y: 0 }, ratio).height.to_string(),
        Axis::Height => next.width = viewport::resize(now, extent(0., typed - now.height), 1., Direction { x: 0, y: 1 }, ratio).width.to_string(),
    }
    next
}

/// The viewport on its side: a preset stays that preset.
pub fn rotated(viewport: Viewport) -> Viewport {
    let turned = |size: Extent| extent(size.height, size.width);
    match viewport {
        Viewport::Fill => Viewport::Fill,
        Viewport::Free(size) => Viewport::Free(turned(size)),
        Viewport::Preset(id, size) => Viewport::Preset(id, turned(size)),
    }
}

/// The preset the list shows as chosen: "responsive" for a size that is no preset's.
pub fn selected(viewport: Viewport) -> &'static str {
    match viewport {
        Viewport::Preset(id, _) => id,
        _ => RESPONSIVE,
    }
}

/// Gets the viewport and the locked shape, as width over height, whenever the user changed them.
type Act = Rc<dyn Fn(Viewport, Option<f64>, &mut Window, &mut App)>;

pub struct Toolbar {
    viewport: Viewport,
    ratio: Option<f64>,
    typed: Option<Typed>,
    fields: [Entity<InputState>; 2],
    /// What the toolbar has room for goes by the tab's width.
    pub width: f32,
    focus: FocusHandle,
    act: Act,
    _typing: [Subscription; 2],
}

impl Toolbar {
    pub fn new(act: impl Fn(Viewport, Option<f64>, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut Context<Toolbar>) -> Toolbar {
        let fields = [Axis::Width, Axis::Height].map(|_| cx.new(|cx| InputState::new(window, cx)));
        let typing = [(Axis::Width, 0), (Axis::Height, 1)].map(|(axis, at)| {
            cx.subscribe_in(&fields[at], window, move |bar: &mut Toolbar, field, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let value = field.read(cx).value().to_string();
                    bar.type_in(axis, &value, window, cx);
                }
                InputEvent::PressEnter { .. } => bar.apply_typed(window, cx),
                // The other field and the buttons are still the toolbar: what is half typed stays until they are left.
                InputEvent::Blur => cx.defer_in(window, |bar, window, cx| {
                    if !bar.focus.contains_focused(window, cx) {
                        bar.apply_typed(window, cx);
                    }
                }),
                InputEvent::Focus => {}
            })
        });
        Toolbar { viewport: Viewport::Fill, ratio: None, typed: None, fields, width: 0., focus: cx.focus_handle(), act: Rc::new(act), _typing: typing }
    }

    /// Shows what the page has now.
    pub fn follow(&mut self, viewport: Viewport, ratio: Option<f64>, width: f32, window: &mut Window, cx: &mut Context<Toolbar>) {
        if (self.viewport, self.ratio, self.width) == (viewport, ratio, width) {
            return;
        }
        let moved = self.viewport != viewport;
        (self.viewport, self.ratio, self.width) = (viewport, ratio, width);
        if moved && self.typed.is_none() {
            self.write(window, cx);
        }
        cx.notify();
    }

    fn size(&self) -> Extent {
        self.viewport.size().unwrap_or(extent(0., 0.))
    }

    fn presented(&self) -> Typed {
        self.typed.clone().unwrap_or_else(|| Typed::of(self.size()))
    }

    /// Puts what the fields should hold into them, leaving alone the one that says it already.
    fn write(&mut self, window: &mut Window, cx: &mut Context<Toolbar>) {
        let Typed { width, height, .. } = self.presented();
        for (field, value) in self.fields.clone().iter().zip([width, height]) {
            if field.read(cx).value() != value.as_str() {
                field.update(cx, |field, cx| field.set_value(value, window, cx));
            }
        }
    }

    fn type_in(&mut self, axis: Axis, value: &str, window: &mut Window, cx: &mut Context<Toolbar>) {
        let held = self.presented();
        if value == if axis == Axis::Width { &held.width } else { &held.height } {
            return;
        }
        self.typed = Some(type_dimension(self.size(), self.typed.as_ref(), axis, value, self.ratio));
        self.write(window, cx);
        cx.notify();
    }

    fn apply(&mut self, viewport: Viewport, ratio: Option<f64>, window: &mut Window, cx: &mut Context<Toolbar>) {
        self.typed = None;
        (self.viewport, self.ratio) = (viewport, ratio);
        self.write(window, cx);
        cx.notify();
        (self.act.clone())(viewport, ratio, window, cx);
    }

    fn apply_typed(&mut self, window: &mut Window, cx: &mut Context<Toolbar>) {
        if self.typed.is_none() {
            return;
        }
        match typed_size(&self.presented(), self.ratio).filter(|size| *size != self.size()) {
            Some(size) => self.apply(Viewport::Free(size), self.ratio, window, cx),
            None => {
                self.typed = None;
                self.write(window, cx);
                cx.notify();
            }
        }
    }

    fn select(&mut self, value: &str, window: &mut Window, cx: &mut Context<Toolbar>) {
        if value == RESPONSIVE {
            if !matches!(self.viewport, Viewport::Free(_)) {
                self.apply(Viewport::Free(self.size()), self.ratio, window, cx);
            }
        } else if let Some(preset) = Preset::of(value) {
            let ratio = self.ratio.map(|_| preset.size.width / preset.size.height);
            self.apply(Viewport::preset(preset, None), ratio, window, cx);
        }
    }

    fn rotate(&mut self, window: &mut Window, cx: &mut Context<Toolbar>) {
        let retyped = typed_size(&self.presented(), self.ratio).filter(|size| *size != self.size());
        let source = retyped.map_or(self.viewport, Viewport::Free);
        self.apply(rotated(source), self.ratio.map(|ratio| 1. / ratio), window, cx);
    }

    fn lock(&mut self, window: &mut Window, cx: &mut Context<Toolbar>) {
        let Some(size) = typed_size(&self.presented(), self.ratio) else { return };
        self.ratio = if self.ratio.is_some() { None } else { Some(size.width / size.height) };
        cx.notify();
        (self.act.clone())(self.viewport, self.ratio, window, cx);
    }

    fn field(&self, axis: Axis, valid: bool, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let state = &self.fields[usize::from(axis == Axis::Height)];
        let look = look(cx);
        let ring = focus_visible(&state.focus_handle(cx), window).then(|| focus_ring(radius::MD, 0., 0., cx));
        let name = tr(if axis == Axis::Width { "Viewport width" } else { "Viewport height" }, cx);
        let inside = text(gpui_kit::component::input::Input::new(state), 400, 12., 16.)
            .font_features(tabular())
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .aria_label(name)
            .role(Role::SpinButton)
            .size_full()
            .p_0()
            .text_center()
            .font_family(look.mono.family.clone());
        div()
            .relative()
            .flex_none()
            .w(px(if self.width >= 360. { 56. } else { 52. }))
            .h(px(24.))
            .rounded(radius::MD)
            .border_1()
            .border_color(if valid { look.border_subtle } else { look.danger })
            .px(px(4.))
            .child(inside)
            .children(ring)
    }

    fn preset_list(&self, cx: &mut Context<Toolbar>) -> impl IntoElement + use<> {
        let bar = cx.weak_entity();
        let presets = PRESETS.iter().enumerate().map(|(at, preset)| {
            let choice = Choice::new(preset.id, preset.label).row(div().whitespace_nowrap().child(format!("{}  {}", preset.label, preset.detail())));
            if at == 0 { choice.group(tr("Standard", cx)) } else { choice }
        });
        let choices: Vec<Choice> = std::iter::once(Choice::new(RESPONSIVE, tr("Responsive", cx))).chain(presets).collect();
        Select::new("preset", tr("Browser device preset", cx), selected(self.viewport))
            .options(choices)
            .on_change(move |value, window, cx| {
                let _ = bar.update(cx, |bar, cx| bar.select(value, window, cx));
            })
            .flex_none()
            .w(px(if self.width >= 440. { 144. } else { 96. }))
            .min_h(px(24.))
            .border_0()
            .bg(gpui_kit::transparent_black())
            .px(px(6.))
            .py_0()
            .text_size(px(12.))
            .line_height(px(16.))
    }
}

/// One of the toolbar's buttons of 24 px. Its press leaves the keyboard in a size field, which would otherwise apply
/// what is half typed there.
fn tool(id: &'static str, name: &'static str, title: &'static str, glyph: &str, pressed: Option<bool>, off: bool, cx: &App) -> gpui_kit::base::Button {
    let look = look(cx);
    let (muted, foreground, on) = (look.surface_muted, look.foreground, pressed == Some(true));
    let button = gpui_kit::base::Button::new(id)
        .accessibility_label(tr(name, cx))
        .when_some(pressed, |button, pressed| button.aria_toggled(if pressed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False }))
        .disabled(off)
        .flex()
        .flex_none()
        .size(px(24.))
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .text_color(if on { foreground } else { look.text_secondary })
        .when(on, |button| button.bg(muted))
        .when(off, |button| button.opacity(0.4))
        .hover(move |style| style.bg(muted).text_color(foreground))
        .transition_colors(duration::FAST)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .child(icon(glyph, 14.));
    tip(button, tr(title, cx))
}

impl Render for Toolbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Toolbar>) -> impl IntoElement {
        let valid = typed_size(&self.presented(), self.ratio).is_some();
        let locked = self.ratio.is_some();
        let look = look(cx);
        let (background, border, muted) = (look.background, look.border_subtle, look.text_muted);
        let (width, height) = (self.field(Axis::Width, valid, window, cx), self.field(Axis::Height, valid, window, cx));
        let sizes = div()
            .id("sizes")
            .role(Role::Form)
            .aria_label(tr("Viewport dimensions", cx))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(width)
            .child(text(div(), 400, 12., 16.).text_color(muted).child("×"))
            .child(height);
        let lock = tool(
            "lock",
            if locked { "Unlock viewport aspect ratio" } else { "Lock viewport aspect ratio" },
            if locked { "Unlock aspect ratio" } else { "Lock aspect ratio" },
            if locked { "link-2" } else { "link-2-off" },
            Some(locked),
            !valid,
            cx,
        )
        .on_click(cx.listener(|bar, _, window, cx| bar.lock(window, cx)));
        let rotate = tool("rotate", "Rotate viewport", "Rotate viewport", "rotate-cw-square", None, false, cx).on_click(cx.listener(|bar, _, window, cx| bar.rotate(window, cx)));
        let close = tool("close", "Close device toolbar", "Close device toolbar", "close", None, false, cx).on_click(cx.listener(|bar, _, window, cx| bar.apply(Viewport::Fill, None, window, cx)));
        div()
            .id("device-toolbar")
            .role(Role::Toolbar)
            .aria_label(tr("Browser device toolbar", cx))
            .track_focus(&self.focus)
            .flex()
            .items_center()
            .w(px(self.width))
            .h(px(TOOLBAR_HEIGHT as f32))
            .border_b_1()
            .border_color(border)
            .bg(background)
            .child(
                div()
                    .id("controls")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(2.))
                    .overflow_x_scroll()
                    .pl(px(6.))
                    .when(self.width >= 560., |bar| bar.child(crate::look::page::text(div(), 500, 11., 16.5).flex_none().mr(px(2.)).text_color(muted).child(tr("Dimensions", cx))))
                    .child(self.preset_list(cx))
                    .child(sizes)
                    .child(lock)
                    .child(rotate),
            )
            // It stays in reach when the others scroll.
            .child(div().flex().flex_none().px(px(6.)).bg(background).child(close))
    }
}

pub struct Rail {
    pub direction: Direction,
    pub label: &'static str,
    cursor: CursorStyle,
    x: i8,
    y: i8,
}

/// The rails beside and below the page, and the two corners between them.
pub const RAILS: [Rail; 5] = [
    Rail { direction: Direction { x: -1, y: 0 }, label: "Resize browser viewport from left edge", cursor: CursorStyle::ResizeLeftRight, x: -1, y: 0 },
    Rail { direction: Direction { x: 1, y: 0 }, label: "Resize browser viewport from right edge", cursor: CursorStyle::ResizeLeftRight, x: 1, y: 0 },
    Rail { direction: Direction { x: 0, y: 1 }, label: "Resize browser viewport from bottom edge", cursor: CursorStyle::ResizeUpDown, x: 0, y: 1 },
    Rail { direction: Direction { x: -1, y: 1 }, label: "Resize browser viewport from bottom-left corner", cursor: CursorStyle::ResizeUpRightDownLeft, x: -1, y: 1 },
    Rail { direction: Direction { x: 1, y: 1 }, label: "Resize browser viewport from bottom-right corner", cursor: CursorStyle::ResizeUpLeftDownRight, x: 1, y: 1 },
];

/// What an arrow key moves a rail by, in pixels of the screen; None for one that is not the rail's.
pub fn step(direction: Direction, event: &KeyDownEvent, zoom: f64) -> Option<Extent> {
    let step = if event.keystroke.modifiers.shift { 50. } else { 10. } * zoom;
    match event.keystroke.key.as_str() {
        "left" if direction.x != 0 => Some(extent(-step, 0.)),
        "right" if direction.x != 0 => Some(extent(step, 0.)),
        "up" if direction.y != 0 => Some(extent(0., -step)),
        "down" if direction.y != 0 => Some(extent(0., step)),
        _ => None,
    }
}

pub enum Rails {
    Press(Direction, MouseDownEvent),
    Key(Direction, KeyDownEvent),
}

/// Two strokes across a corner of 12 px, the shorter one nearer to it.
fn corner(mirrored: bool) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let color = window.text_style().color;
        let at = |x: f32, y: f32| bounds.origin + point(px(if mirrored { 12. - x } else { x }), px(y));
        // Lines of 12 and 8 px, turned by 45 degrees around their middles.
        for (from, to) in [((1.757, 12.743), (10.243, 4.257)), ((6.172, 14.328), (11.828, 8.672))] {
            let mut path = PathBuilder::stroke(px(1.));
            path.move_to(at(from.0, from.1));
            path.line_to(at(to.0, to.1));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    };
    canvas(|_, _, _| (), paint).size(px(12.))
}

/// The rails around a page laid out at `layout`; `active` is the one being dragged or stepped.
pub fn rails(layout: Layout, active: Option<Direction>, act: impl Fn(Rails, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let act = Rc::new(act);
    let look = look(cx);
    let (muted, foreground, lit) = (look.text_muted, look.foreground, fade(look.foreground, 0.05));
    let length = |length: f64| -> Pixels { px(length as f32) };
    RAILS
        .iter()
        .map(|rail| {
            let (pressed, keyed) = (act.clone(), act.clone());
            let direction = rail.direction;
            let focus = window.use_keyed_state(rail.label, cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let focused = focus_visible(&focus, window);
            let color = if active == Some(direction) || focused { foreground } else { muted };
            let (left, wide) = match rail.x {
                -1 => (layout.x - RAIL, RAIL),
                0 => (layout.x, layout.size.width),
                _ => (layout.x + layout.size.width, RAIL),
            };
            let (top, high) = if rail.y == 0 { (layout.y, layout.size.height) } else { (layout.y + layout.size.height, RAIL) };
            let name: SharedString = format!("{}. {}", tr(rail.label, cx), tr("Use arrow keys to resize.", cx)).into();
            let line = move |wide: f32, high: f32| div().w(px(wide)).h(px(high)).rounded_full().bg(color).group_hover("rail", move |style| style.bg(foreground));
            let grip = match (rail.x, rail.y) {
                (_, 0) => div().flex().items_center().justify_center().gap(px(1.)).child(line(1., 24.)).child(line(1., 24.)),
                (0, _) => div().flex().flex_col().items_center().justify_center().gap(px(1.)).child(line(24., 1.)).child(line(24., 1.)),
                (side, _) => div().text_color(color).group_hover("rail", move |style| style.text_color(foreground)).child(corner(side < 0)),
            };
            div()
                .id(rail.label)
                .data("browser-resize", format!("{}{}", ["north", "", "south"][(rail.direction.y + 1) as usize], ["west", "", "east"][(rail.direction.x + 1) as usize]))
                .group("rail")
                .role(Role::Button)
                .aria_label(name)
                .track_focus(&focus.tab_stop(true))
                .absolute()
                .left(length(left))
                .top(length(top))
                .w(length(wide))
                .h(length(high))
                .flex()
                .items_center()
                .justify_center()
                .when(focused, |rail| rail.bg(lit))
                .cursor(rail.cursor)
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    pressed(Rails::Press(direction, event.clone()), window, cx);
                })
                .on_key_down(move |event, window, cx| keyed(Rails::Key(direction, event.clone()), window, cx))
                .child(grip)
                .into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(width: &str, height: &str, axis: Option<Axis>) -> Typed {
        Typed { width: width.into(), height: height.into(), axis }
    }

    #[test]
    fn a_typed_size_counts_once_both_fields_are_sizes() {
        assert_eq!(typed_size(&typed("800", "600", None), None), Some(extent(800., 600.)));
        assert_eq!(typed_size(&typed("80", "600", None), None), None);
        assert_eq!(typed_size(&typed("800.5", "600", None), None), None);
        assert_eq!(typed_size(&typed("", "600", None), None), None);
        assert_eq!(typed_size(&typed("wide", "600", None), None), None);
        assert_eq!(typed_size(&typed("3840", "3840", None), None), None);
    }

    #[test]
    fn a_locked_shape_moves_the_other_field() {
        let now = extent(800., 400.);
        assert_eq!(type_dimension(now, None, Axis::Width, "1000", Some(2.)), typed("1000", "500", Some(Axis::Width)));
        assert_eq!(type_dimension(now, None, Axis::Height, "500", Some(2.)), typed("1000", "500", Some(Axis::Height)));
        assert_eq!(type_dimension(now, None, Axis::Width, "10", Some(2.)), typed("10", "400", Some(Axis::Width)));
        assert_eq!(type_dimension(now, None, Axis::Width, "1000", None), typed("1000", "400", Some(Axis::Width)));
        assert_eq!(typed_size(&typed("1000", "400", Some(Axis::Width)), Some(2.)), Some(extent(1000., 500.)));
        assert_eq!(typed_size(&typed("1000", "400", Some(Axis::Height)), Some(2.)), Some(extent(800., 400.)));
    }

    #[test]
    fn a_turned_preset_stays_that_preset() {
        let phone = Viewport::preset(Preset::of("iphone-se").unwrap(), None);
        assert_eq!(rotated(phone), Viewport::Preset("iphone-se", extent(667., 375.)));
        assert_eq!((selected(rotated(phone)), selected(Viewport::Free(extent(375., 667.)))), ("iphone-se", RESPONSIVE));
    }

    #[test]
    fn an_arrow_steps_only_the_sides_of_its_rail() {
        let key = |keys: &'static str| KeyDownEvent { keystroke: gpui_kit::Keystroke::parse(keys).unwrap(), is_held: false, prefer_character_input: false };
        let (east, corner) = (Direction { x: 1, y: 0 }, Direction { x: -1, y: 1 });
        assert_eq!(step(east, &key("right"), 1.), Some(extent(10., 0.)));
        assert_eq!(step(east, &key("shift-left"), 2.), Some(extent(-100., 0.)));
        assert_eq!(step(east, &key("up"), 1.), None);
        assert_eq!(step(corner, &key("down"), 1.), Some(extent(0., 10.)));
        assert_eq!(step(corner, &key("a"), 1.), None);
    }
}
