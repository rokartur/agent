//! `@rokartur/ui/context-menu`: what a right click, Shift+F10 or the menu key opens over a thing, at the pointer or
//! under the thing.
//!
//! `context_menu(row, |items, _, _| items.item(Item::new("Rename").icon("pencil")))` gives an element its menu; `open`
//! opens one from anywhere.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::{ElementExt as _, Root, RootPlugin};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, ElementId, Entity, KeyDownEvent, MouseButton, MouseMoveEvent, Pixels, PlatformInput, Point, SharedString, Window, div, point, px, size};

use super::menu::{Build, Dress, Items, Tree, panel};
use super::motion::SNAPPY_LASTS;
use super::overlay::{Align, Floating, Initial, Kind, Motion, Place, Popup, Pose, Side, Start};
use crate::look::duration;

/// The context menus of a window: the open one, after those that still go out of view elsewhere.
#[derive(Default)]
pub struct ContextMenus {
    menus: Vec<ContextMenu>,
    opened: usize,
}

struct ContextMenu {
    key: usize,
    popup: Entity<Popup>,
    tree: Entity<Tree>,
    at: Rc<Cell<Bounds<Pixels>>>,
    content: Build,
    place: Place,
}

/// A context menu stands with its corner at the pointer, moved off the window's edges.
const AT: Place = Place { side: Side::Bottom, align: Align::Start, offset: 0., align_offset: 0., padding: 8., corner: true };

pub fn install(cx: &mut App) {
    Root::register_plugin(cx, |_, _: &mut Context<ContextMenus>| ContextMenus::default());
}

/// Opens a menu with its corner at `at`, in place of one that is open.
pub fn open(at: Point<Pixels>, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static, window: &mut Window, cx: &mut App) {
    open_named(at, None, content, window, cx);
}

/// The same with what a screen reader calls it.
pub fn open_named(at: Point<Pixels>, name: Option<SharedString>, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static, window: &mut Window, cx: &mut App) {
    show(at, name, (Dress::Context, Start::None, AT), Rc::new(content), window, cx);
}

/// Opens a button's menu at a point without a button, as the web's `createMenuController` does: its rows are a menu's,
/// the first one is chosen, and it keeps `padding` from the window's edges.
pub fn open_menu(at: Point<Pixels>, padding: f32, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static, window: &mut Window, cx: &mut App) {
    show(at, None, (Dress::Menu, Start::First, Place { padding, corner: false, ..AT }), Rc::new(content), window, cx);
}

fn show(at: Point<Pixels>, name: Option<SharedString>, (dress, start, place): (Dress, Start, Place), content: Build, window: &mut Window, cx: &mut App) {
    let Some(menus) = Root::read(window, cx).plugin::<ContextMenus>() else { return };
    close(window, cx);
    let popup = cx.new(|cx| Popup::new(Kind::Context, cx));
    popup.update(cx, |popup, _| (popup.loose, popup.start) = (true, start));
    let tree = cx.new(|_| Tree::new(&popup, dress));
    tree.update(cx, |tree, _| tree.name = name);
    menus.update(cx, |menus, cx| {
        cx.observe(&popup, |_, _, cx| cx.notify()).detach();
        cx.observe(&tree, |_, _, cx| cx.notify()).detach();
        menus.opened += 1;
        let at = Rc::new(Cell::new(Bounds::new(at, size(px(0.), px(0.)))));
        menus.menus.push(ContextMenu { key: menus.opened, popup: popup.clone(), tree, at, content, place });
        cx.notify();
    });
    Popup::ask(&popup, true, window, cx);
    // As the browser moves the pointer for the page once what is under it changed.
    window.on_next_frame(|window, _| {
        window.on_next_frame(|window, cx| {
            let rests = MouseMoveEvent { position: window.mouse_position(), modifiers: window.modifiers(), ..MouseMoveEvent::default() };
            window.dispatch_event(PlatformInput::MouseMove(rests), cx);
        })
    });
}

/// Closes the one that is open.
pub fn close(window: &mut Window, cx: &mut App) {
    if let Some(menus) = Root::read(window, cx).plugin::<ContextMenus>()
        && let Some(menu) = menus.read(cx).menus.last()
    {
        let popup = menu.popup.clone();
        Popup::close(&popup, window, cx);
    }
}

/// Opens it under a thing, where the keyboard has it.
pub fn open_under(thing: Bounds<Pixels>, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static, window: &mut Window, cx: &mut App) {
    open(under(thing), content, window, cx);
}

fn under(thing: Bounds<Pixels>) -> Point<Pixels> {
    point(thing.left() + px(12.), thing.bottom() + px(8.))
}

/// Whether `event` asks for a context menu.
pub fn asked_by(event: &KeyDownEvent) -> bool {
    event.keystroke.key == "menu" || event.keystroke.key == "f10" && event.keystroke.modifiers.shift
}

/// Gives an element its context menu. The keys work while the focus is in it.
pub fn context_menu<E: InteractiveElement + ParentElement>(element: E, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static) -> E {
    named_context_menu(element, None, content)
}

/// The same with what a screen reader calls the menu.
pub fn named_context_menu<E: InteractiveElement + ParentElement>(element: E, name: Option<SharedString>, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static) -> E {
    let content: Build = Rc::new(content);
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let (pointed, measured) = (content.clone(), bounds.clone());
    let called = name.clone();
    element
        .on_prepaint(move |bounds, _, _| measured.set(bounds))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            let content = pointed.clone();
            open_named(event.position, called.clone(), move |items, window, cx| content(items, window, cx), window, cx);
            cx.stop_propagation();
        })
        .on_key_down(move |event, window, cx| {
            if asked_by(event) {
                let content = content.clone();
                open_named(under(bounds.get()), name.clone(), move |items, window, cx| content(items, window, cx), window, cx);
                cx.stop_propagation();
            }
        })
}

/// Gives an element a button's menu (`open_menu`): at the pointer for a right click, under the element for the keys.
pub fn right_click_menu<E: InteractiveElement + ParentElement>(element: E, padding: f32, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static) -> E {
    let content: Build = Rc::new(content);
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let (pointed, measured) = (content.clone(), bounds.clone());
    element
        .on_prepaint(move |bounds, _, _| measured.set(bounds))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            let content = pointed.clone();
            open_menu(event.position, padding, move |items, window, cx| content(items, window, cx), window, cx);
            cx.stop_propagation();
        })
        .on_key_down(move |event, window, cx| {
            if asked_by(event) {
                let content = content.clone();
                open_menu(bounds.get().bottom_left(), padding, move |items, window, cx| content(items, window, cx), window, cx);
                cx.stop_propagation();
            }
        })
}

const MOTION: Motion = Motion { enter: duration::FAST, exit: duration::INSTANT, slide: std::time::Duration::ZERO, from: 0., to: 0., grow: SNAPPY_LASTS, small: 0.96, shrunk: 0.98 };

impl RootPlugin for ContextMenus {
    fn has_open_layers(&self, cx: &App) -> bool {
        self.menus.iter().any(|menu| menu.popup.read(cx).is_open())
    }
}

impl Render for ContextMenus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ContextMenus>) -> impl IntoElement {
        let mut floating = Vec::new();
        self.menus.retain(|menu| {
            Popup::sync(&menu.popup, None, None, Initial::Panel, window, cx);
            Tree::follow(&menu.tree, &menu.popup, cx);
            let (id, open) = (ElementId::from(("context-menu", menu.key)), menu.popup.read(cx).is_open());
            let shown = if menu.tree.read(cx).dress == Dress::Menu { Motion::POPUP.sample_popup(&id, open, window, cx) } else { MOTION.sample_sprung(&id, open, window, cx) };
            let Some(Pose { opacity, scale, .. }) = shown else { return open };
            let (tree, content) = (menu.tree.clone(), menu.content.clone());
            let panel = Floating {
                at: menu.at.clone(),
                place: menu.place,
                popup: menu.popup.clone(),
                depth: 0,
                shift: 0.,
                scale,
                leaves: false,
                build: Some(Box::new(move |anchor, window, cx| panel(&tree, 0, &content, anchor, opacity, window, cx))),
            };
            // Over the dialogs, one of which it may have been opened on.
            floating.push(div().id(id).child(panel.over_dialogs()));
            true
        });
        div().children(floating)
    }
}
