//! The map of linked computers (`linked-hosts-map.tsx`): this one in the middle, every computer it links to or that
//! links to it around it, a line from the computer that works to the one it works on, as thick as the access it has
//! there. It zooms with the buttons, `+`, `-` and `0`, a pinch, or Ctrl or ⌘ and the wheel; a drag of the empty map
//! pans; Shift with a drag or a click selects several; the arrow keys move between computers; the plus of this computer
//! dragged onto another links it. What the other computers sent is drawn as text.

use std::collections::{HashMap, HashSet};

use ade_host::linked_hosts::LinkedHostsView;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PinchEvent, Pixels,
    Point, Role, ScrollDelta, ScrollEvent, Stateful, Subscription, Window, base, canvas, div, fill, point, px, size,
};

use super::layout::{Edge, Kind, LOCAL, Node, Place, in_rectangle, map_of, matches, next};
use crate::look::{Tokens, fade, look, radius, text};
use crate::ui::environments::parts::{environment_icon, note, small, status, truncated, xs};
use crate::ui::icons::icon;
use crate::ui::kit::badge::Tone;
use crate::ui::kit::button::Variant;
use crate::ui::kit::empty_state::EmptyState;
use crate::ui::kit::input::InputState;
use crate::ui::kit::search_field::SearchField;
use crate::ui::kit::tooltip::tip;
use crate::ui::kit::{focus_ring, focus_visible};

/// How near a drop must land to a computer to mean it.
const DROP: f32 = 32.;
/// A pointer that moved less than this between down and up clicked.
const SLOP: f32 = 4.;
const HEIGHT: f32 = 320.;

/// What the map asks of its page.
pub enum Asks {
    /// Link this computer to the one of this id, or to one not on the map.
    Link(Option<String>),
    /// "Link several…", with the computers selected.
    Several(Vec<String>),
}

#[derive(Clone, Copy)]
enum Drag {
    Pan { from: (f32, f32), place: Place, moved: bool },
    Box { from: (f32, f32), to: (f32, f32) },
    Link { at: (f32, f32), moved: bool },
}

pub struct LinkedMap {
    /// The computer whose details show under the map.
    pub focus: Option<String>,
    /// The computers selected for "Link several…", in the order they were.
    selected: Vec<String>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    /// Where the owner put it; None fits all of it in the frame.
    manual: Option<Place>,
    query: Entity<InputState>,
    drag: Option<Drag>,
    bounds: Bounds<Pixels>,
    handles: HashMap<String, FocusHandle>,
    plus: FocusHandle,
    _hears: Subscription,
}

impl EventEmitter<Asks> for LinkedMap {}

impl LinkedMap {
    pub fn new(window: &mut Window, cx: &mut Context<LinkedMap>) -> LinkedMap {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Find a computer"));
        let hears = cx.subscribe_in(&query, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.find(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        // The frame before it is measured.
        let bounds = Bounds::new(Point::default(), size(px(640.), px(HEIGHT)));
        LinkedMap {
            focus: None,
            selected: Vec::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            manual: None,
            query,
            drag: None,
            bounds,
            handles: HashMap::new(),
            plus: cx.focus_handle(),
            _hears: hears,
        }
    }

    /// Forgets a computer that is gone from the list.
    pub fn forget(&mut self, id: &str, cx: &mut Context<LinkedMap>) {
        self.selected.retain(|selected| selected != id);
        if self.focus.as_deref() == Some(id) {
            self.focus = None;
        }
        cx.notify();
    }

    fn size(&self) -> (f32, f32) {
        (self.bounds.size.width.into(), self.bounds.size.height.into())
    }

    fn place(&self) -> Place {
        let (width, height) = self.size();
        self.manual.unwrap_or_else(|| Place::fit(&self.nodes, width, height))
    }

    /// A point of the window in the frame.
    fn local(&self, at: Point<Pixels>) -> (f32, f32) {
        ((at.x - self.bounds.origin.x).into(), (at.y - self.bounds.origin.y).into())
    }

    fn zoom(&mut self, factor: f32, at: Option<Point<Pixels>>, cx: &mut Context<LinkedMap>) {
        let (width, height) = self.size();
        let at = at.map_or((width / 2., height / 2.), |at| self.local(at));
        self.manual = Some(self.place().zoom(factor, at));
        cx.notify();
    }

    fn matches(&self, cx: &App) -> Option<Vec<String>> {
        matches(&self.nodes, &self.query.read(cx).value())
    }

    /// Goes to the first computer the search names.
    fn find(&mut self, window: &mut Window, cx: &mut Context<LinkedMap>) {
        let Some(first) = self.matches(cx).and_then(|found| self.nodes.iter().find(|node| found.contains(&node.id))) else { return };
        let ((width, height), scale) = (self.size(), self.place().scale);
        self.manual = Some(Place { scale, x: width / 2. - first.x * scale, y: height / 2. - first.y * scale });
        self.focus_node(&first.id.clone(), window, cx);
        cx.notify();
    }

    fn focus_node(&self, id: &str, window: &mut Window, cx: &mut App) {
        if let Some(handle) = self.handles.get(id) {
            window.focus(handle, cx);
        }
    }

    fn node_at(&self, (x, y): (f32, f32)) -> Option<&Node> {
        let place = self.place();
        self.nodes.iter().find(|node| {
            let of = place.of(node);
            (of.0 - x).hypot(of.1 - y) <= DROP
        })
    }

    fn tick(&mut self, id: &str, cx: &mut Context<LinkedMap>) {
        let before = self.selected.len();
        self.selected.retain(|selected| selected != id);
        if self.selected.len() == before && id != LOCAL {
            self.selected.push(id.into());
        }
        cx.notify();
    }

    fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<LinkedMap>) {
        if self.drag.is_some() {
            return;
        }
        let at = self.local(event.position);
        self.drag = Some(if event.modifiers.shift { Drag::Box { from: at, to: at } } else { Drag::Pan { from: at, place: self.place(), moved: false } });
        cx.notify();
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<LinkedMap>) {
        // The button went up over another window: the drag is over and did nothing.
        if event.pressed_button.is_none() {
            self.drag = None;
            return cx.notify();
        }
        let at = self.local(event.position);
        match &mut self.drag {
            Some(Drag::Box { to, .. }) => *to = at,
            Some(Drag::Link { at: to, moved }) => (*to, *moved) = (at, true),
            Some(Drag::Pan { from, place, moved }) => {
                let (dx, dy) = (at.0 - from.0, at.1 - from.1);
                if !*moved && dx.hypot(dy) < SLOP {
                    return;
                }
                *moved = true;
                self.manual = Some(Place { x: place.x + dx, y: place.y + dy, ..*place });
            }
            None => return,
        }
        cx.notify();
    }

    fn released(&mut self, event: &MouseUpEvent, cx: &mut Context<LinkedMap>) {
        match self.drag.take() {
            Some(Drag::Box { from, to }) => {
                for id in in_rectangle(&self.nodes, self.place(), from, to) {
                    if id != LOCAL && !self.selected.contains(&id) {
                        self.selected.push(id);
                    }
                }
            }
            Some(Drag::Pan { moved: false, .. }) => self.focus = None,
            Some(Drag::Link { moved, .. }) => {
                let target = if moved { self.node_at(self.local(event.position)).filter(|node| node.id != LOCAL).map(|node| node.id.clone()) } else { None };
                cx.emit(Asks::Link(target));
            }
            _ => {}
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<LinkedMap>) {
        let current = self.handles.iter().find(|(_, handle)| handle.is_focused(window)).map(|(id, _)| id.clone());
        match event.keystroke.key.as_str() {
            key @ ("up" | "down" | "left" | "right") => {
                let Some(next) = next(&self.nodes, current.as_deref(), key) else { return };
                self.focus_node(&next, window, cx);
            }
            "+" | "=" => return self.zoom(1.25, None, cx),
            "-" => return self.zoom(0.8, None, cx),
            "0" => self.manual = None,
            "space" => match current {
                Some(id) if id != LOCAL => self.tick(&id, cx),
                _ => return,
            },
            "escape" if !self.selected.is_empty() => self.selected.clear(),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The map with `details` of the computer in focus under it. `locked` offers no link: linked environments are off.
    pub fn draw(&mut self, view: &LinkedHostsView, locked: bool, details: Option<AnyElement>, window: &mut Window, cx: &mut Context<LinkedMap>) -> AnyElement {
        (self.nodes, self.edges) = map_of(view);
        if self.nodes.len() == 1 {
            let link = small("link", Variant::Primary, "Link a computer").on_click(cx.listener(|_, _, _, cx| cx.emit(Asks::Link(None))));
            let empty = EmptyState::new("map", "No linked environments").description("Link a computer running Agent, or invite one to link to this computer, and it appears here.");
            return if locked { empty } else { empty.action(link) }.into_any_element();
        }
        let ids: HashSet<&str> = self.nodes.iter().map(|node| node.id.as_str()).collect();
        self.handles.retain(|id, _| ids.contains(id.as_str()));
        for node in &self.nodes {
            if !self.handles.contains_key(&node.id) {
                self.handles.insert(node.id.clone(), cx.focus_handle());
            }
        }
        let found = self.matches(cx);
        let border = look(cx).border;
        div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(radius::XL)
            .border_1()
            .border_color(border)
            .child(self.toolbar(found.as_deref(), locked, cx).border_b_1().border_color(border))
            .child(self.frame(found.as_deref(), locked, window, cx))
            .child(self.legend(cx).border_t_1().border_color(border))
            .children(details)
            .into_any_element()
    }

    fn toolbar(&self, found: Option<&[String]>, locked: bool, cx: &mut Context<LinkedMap>) -> Div {
        let said = match found.map(<[String]>::len) {
            None => String::new(),
            Some(0) => "No computer by that name".into(),
            Some(1) => "1 match".into(),
            Some(count) => format!("{count} matches"),
        };
        let selected = (!self.selected.is_empty()).then(|| {
            let clear = small("clear", Variant::Ghost, "Clear").on_click(cx.listener(|this, _, _, cx| {
                this.selected.clear();
                cx.notify();
            }));
            xs().flex().items_center().gap(px(4.)).child(status("selected", div().child(format!("{} selected", self.selected.len())))).child(clear)
        });
        let several = (!locked).then(|| {
            small("several", Variant::Secondary, "Link several…")
                .tooltip("Shift-click or Shift-drag to select several")
                .on_click(cx.listener(|this, _, _, cx| cx.emit(Asks::Several(this.selected.clone()))))
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(12.))
            .gap_y(px(6.))
            .px(px(12.))
            .py(px(6.))
            .child(div().w(px(192.)).child(SearchField::new(&self.query, "Find a computer on the map")))
            .child(status("found", note(said, cx).min_w_0()))
            .child(div().ml_auto().flex().items_center().gap(px(8.)).children(selected).children(several))
    }

    fn legend(&self, cx: &mut Context<LinkedMap>) -> Div {
        let what = "A line goes from the computer that works to the one it works on, thicker for more access; dashed when it does not answer or ended. A link reaches one computer and stops there.";
        let button = |id: &'static str, label: &'static str, name: &'static str| small(id, Variant::Ghost, label).name(name);
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .child(button("out", "−", "Zoom out").on_click(cx.listener(|this, _, _, cx| this.zoom(0.8, None, cx))))
            .child(button("in", "+", "Zoom in").on_click(cx.listener(|this, _, _, cx| this.zoom(1.25, None, cx))))
            .child(button("fit", "Fit", "Fit the map to view").disabled(self.manual.is_none()).on_click(cx.listener(|this, _, _, cx| {
                this.manual = None;
                cx.notify();
            })));
        div().flex().flex_wrap().items_center().justify_between().gap(px(12.)).px(px(12.)).py(px(4.)).child(note(what, cx).flex_1().min_w_0()).child(buttons)
    }

    fn frame(&mut self, found: Option<&[String]>, locked: bool, window: &mut Window, cx: &mut Context<LinkedMap>) -> Stateful<Div> {
        let place = self.place();
        let over = match self.drag {
            Some(Drag::Link { at, moved: true }) => self.node_at(at).cloned(),
            _ => None,
        };
        let nodes: Vec<_> = self.nodes.iter().enumerate().map(|(index, node)| self.node(index, node, found, over.as_ref(), window, cx).into_any_element()).collect();
        let hub = self.nodes.first().map(|node| place.of(node)).unwrap_or_default();
        let plus = (!locked).then(|| self.plus(hub, window, cx));
        let look = look(cx);
        let selection = match self.drag {
            Some(Drag::Box { from, to }) => Some(
                div()
                    .absolute()
                    .left(px(from.0.min(to.0)))
                    .top(px(from.1.min(to.1)))
                    .w(px((to.0 - from.0).abs()))
                    .h(px((to.1 - from.1).abs()))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(look.accent)
                    .bg(fade(look.accent, 0.1)),
            ),
            _ => None,
        };
        let about = "Arrow keys move between computers. Enter shows a computer's details. Space selects it for linking several at once. Plus and minus zoom, zero fits the map.";
        div()
            .id("frame")
            .role(Role::Group)
            .aria_label("Map of linked environments")
            .aria_description(about)
            .data("place", format!("{} {} {}", place.x, place.y, place.scale))
            .relative()
            .h(px(HEIGHT))
            .overflow_hidden()
            .map(|frame| if self.drag.is_some() { frame.cursor_grabbing() } else { frame.cursor_grab() })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.press(event, cx)))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                // Plain scrolling stays the page's.
                if event.modifiers.control || event.modifiers.platform {
                    let by = match event.delta {
                        ScrollDelta::Pixels(delta) => f32::from(delta.y),
                        ScrollDelta::Lines(delta) => delta.y * 40.,
                        ScrollDelta::Pages(delta) => delta.y * HEIGHT,
                    };
                    this.zoom((by / 300.).exp(), Some(event.position), cx);
                    cx.stop_propagation();
                }
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| this.zoom(1. + event.delta, Some(event.position), cx)))
            .capture_key_down(cx.listener(|this, event, window, cx| this.key(event, window, cx)))
            .child(self.ground(place, found, over.as_ref(), cx))
            .children(nodes)
            .children(plus)
            .children(selection)
    }

    /// The dots, the lines, and the ear for a drag that leaves the frame.
    fn ground(&self, place: Place, found: Option<&[String]>, over: Option<&Node>, cx: &Context<LinkedMap>) -> impl IntoElement + use<> {
        let tokens = look(cx).tokens.clone();
        let lines: Vec<Line> = self.edges.iter().filter_map(|edge| Line::of(edge, &self.nodes, place, found, &tokens)).collect();
        let link = match self.drag {
            Some(Drag::Link { at, moved: true }) => self.nodes.first().map(|hub| (place.of(hub), over.map_or(at, |node| place.of(node)))),
            _ => None,
        };
        let (this, heard, dragging) = (cx.weak_entity(), cx.weak_entity(), self.drag.is_some());
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if this.bounds.size != bounds.size {
                    cx.notify();
                }
                this.bounds = bounds;
            });
        };
        let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
            dots(bounds, place, tokens.border, window);
            for line in &lines {
                line.paint(bounds.origin, window);
            }
            if let Some((from, to)) = link {
                stroke(bounds.origin, &[from, to], 2., Some(&[px(6.), px(4.)]), tokens.accent, window);
            }
            if dragging {
                let up = heard.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = heard.update(cx, |this, cx| this.moved(event, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let _ = up.update(cx, |this, cx| this.released(event, cx));
                    }
                });
            }
        };
        canvas(measure, paint).absolute().inset_0().size_full()
    }

    fn node(&self, index: usize, node: &Node, found: Option<&[String]>, over: Option<&Node>, window: &Window, cx: &Context<LinkedMap>) -> impl IntoElement + use<> {
        let look = look(cx);
        let (x, y) = self.place().of(node);
        let (ticked, target) = (self.selected.contains(&node.id), over.is_some_and(|over| over.id == node.id));
        let focused = self.focus.as_ref() == Some(&node.id);
        let role = match node.kind {
            Kind::Local => "This computer",
            Kind::In => "Links to this computer",
            Kind::Both => "Linked both ways",
            Kind::Out => "Linked from this computer",
        };
        let border = if ticked || target { look.accent } else if focused { look.foreground } else { look.border };
        let handle = &self.handles[&node.id];
        let ring = focus_visible(handle, window).then(|| focus_ring(px(8.), 1., 0., cx));
        // `ring-2`: two pixels around the border.
        let marked = (ticked || target).then(|| div().absolute().inset(px(-3.)).rounded(px(10.)).border(px(2.)).border_color(look.accent));
        let (this, id, muted) = (cx.weak_entity(), node.id.clone(), look.surface_muted);
        let button = base::Button::new("node")
            .accessibility_label(format!("{}. {role}. {}", node.label, node.detail))
            .data("node", &node.id)
            .when(node.kind != Kind::Local, |button| button.aria_toggled(ticked.into()))
            .track_focus(handle)
            .on_click(move |event: &ClickEvent, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    if event.modifiers().shift && id != LOCAL {
                        return this.tick(&id, cx);
                    }
                    this.focus = Some(id.clone());
                    cx.notify();
                });
            })
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .max_w(px(160.))
            .gap(px(2.))
            .rounded(px(8.))
            .border_1()
            .border_color(border)
            .bg(look.surface)
            .px(px(8.))
            .py(px(4.))
            .shadow_sm()
            .hover(move |style| style.bg(muted))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(environment_icon(&node.icon, if node.kind == Kind::Local { "desktop" } else { "laptop" }, 16.))
                    .child(div().size(px(6.)).rounded_full().bg(color(node.tone, look))),
            )
            .child(text(truncated(node.label.clone()), 500, 12., 16.).max_w(px(144.)))
            .children(ring)
            .children(marked);
        let dimmed = found.is_some_and(|found| !found.contains(&node.id));
        let button = tip(div().id("tip").flex_none().block_mouse_except_scroll(), node.detail.clone().into()).when(dimmed, |node| node.opacity(0.4)).child(button);
        // A point its box is centred on, `-translate-1/2`.
        div().id(("node", index)).absolute().left(px(x)).top(px(y)).size(px(0.)).flex().items_center().justify_center().child(button)
    }

    fn plus(&self, (x, y): (f32, f32), window: &Window, cx: &Context<LinkedMap>) -> impl IntoElement + use<> {
        let look = look(cx);
        let ring = focus_visible(&self.plus, window).then(|| focus_ring(px(12.), 1., 0., cx));
        let muted = look.surface_muted;
        let button = base::Button::new("plus")
            .accessibility_label("Link a computer to this one")
            .track_focus(&self.plus)
            // The pointer links as it goes up, after a drag or without one.
            .on_click(cx.listener(|_, event, _, cx| {
                if let ClickEvent::Keyboard(_) = event {
                    cx.emit(Asks::Link(None));
                }
            }))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded_full()
            .border_1()
            .border_color(look.border)
            .bg(look.surface)
            .shadow_sm()
            .cursor_crosshair()
            .hover(move |style| style.bg(muted))
            .child(icon("plus", 12.))
            .children(ring);
        let what = "Drag onto a computer to link it, or click to link one not on the map";
        tip(div().id("link"), what.into())
            .absolute()
            .left(px(x + 30. - 12.))
            .top(px(y + 22. - 12.))
            .block_mouse_except_scroll()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.drag = Some(Drag::Link { at: this.local(event.position), moved: false });
                    cx.notify();
                }),
            )
            .child(button)
    }
}

fn color(tone: Tone, look: &Tokens) -> Hsla {
    match tone {
        Tone::Success => look.success,
        Tone::Warning => look.warning,
        Tone::Danger => look.danger,
        _ => look.border_strong,
    }
}

/// `radial-gradient(circle, border 1px, transparent 1.5px)` in tiles of 24 px at the map's scale.
fn dots(bounds: Bounds<Pixels>, place: Place, color: Hsla, window: &mut Window) {
    let tile = 24. * place.scale;
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let first = |offset: f32| (offset + tile / 2.).rem_euclid(tile);
    let mut y = first(place.y);
    while y < height + 2. {
        let mut x = first(place.x);
        while x < width + 2. {
            dot(bounds.origin, (x, y), 1.25, color, window);
            x += tile;
        }
        y += tile;
    }
}

fn dot(origin: Point<Pixels>, (x, y): (f32, f32), radius: f32, color: Hsla, window: &mut Window) {
    let bounds = Bounds::new(origin + point(px(x - radius), px(y - radius)), size(px(radius * 2.), px(radius * 2.)));
    window.paint_quad(fill(bounds, color).corner_radii(px(radius)));
}

/// A line through two points, or a curve from the first to the last with the one between as its control.
fn stroke(origin: Point<Pixels>, points: &[(f32, f32)], width: f32, dash: Option<&[Pixels]>, color: Hsla, window: &mut Window) {
    let at = |(x, y): (f32, f32)| origin + point(px(x), px(y));
    let mut path = PathBuilder::stroke(px(width));
    if let Some(dash) = dash {
        path = path.dash_array(dash);
    }
    path.move_to(at(points[0]));
    match points {
        [_, control, to] => path.curve_to(at(*to), at(*control)),
        [_, to] => path.line_to(at(*to)),
        _ => return,
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// An edge as it is painted.
struct Line {
    from: (f32, f32),
    control: (f32, f32),
    to: (f32, f32),
    width: f32,
    dashed: bool,
    color: Hsla,
}

impl Line {
    fn of(edge: &Edge, nodes: &[Node], place: Place, found: Option<&[String]>, look: &Tokens) -> Option<Line> {
        let node = |id: &str| nodes.iter().find(|node| node.id == id);
        let (from, to) = (place.of(node(&edge.from)?), place.of(node(&edge.to)?));
        // Two computers linked both ways get two lines, bent apart, each with its own end.
        let other = if edge.from == LOCAL { &edge.to } else { &edge.from };
        let bend = if node(other)?.kind == Kind::Both { 18. } else { 0. };
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = match dx.hypot(dy) {
            0. => 1.,
            length => length,
        };
        let control = ((from.0 + to.0) / 2. - dy / length * bend, (from.1 + to.1) / 2. + dx / length * bend);
        // A line steps back while a search names neither of its ends.
        let dimmed = found.is_some_and(|found| !found.contains(&edge.from) && !found.contains(&edge.to));
        let color = color(edge.tone, look);
        let dashed = matches!(edge.tone, Tone::Danger | Tone::Neutral) && edge.id.starts_with("out:");
        Some(Line { from, control, to, width: edge.width(), dashed, color: if dimmed { fade(color, 0.25) } else { color } })
    }

    fn paint(&self, origin: Point<Pixels>, window: &mut Window) {
        let dash = [px(5.), px(4.)];
        stroke(origin, &[self.from, self.control, self.to], self.width, self.dashed.then_some(&dash[..]), self.color, window);
        let end = (self.to.0 + (self.control.0 - self.to.0) * 0.22, self.to.1 + (self.control.1 - self.to.1) * 0.22);
        dot(origin, end, 2. + self.width, self.color, window);
    }
}
