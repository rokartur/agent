//! `@rokartur/ui/context-menu`: what a right click, Shift+F10 or the menu key opens over a thing, at the pointer or
//! under the thing.
//!
//! `context_menu(row, |items, _, _| items.item(Item::new("Rename").icon("pencil")))` gives an element its menu; `open`
//! opens one from anywhere.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::{ElementExt as _, Root, RootPlugin};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, ElementId, Entity, KeyDownEvent, MouseButton, Pixels, Point, SharedString, Window, div, point, px, size};

use super::menu::{self, Build, Dress, Items, Tree, panel};
use super::motion::SNAPPY_LASTS;
use super::overlay::{Align, Floating, Initial, Kind, Motion, Place, Popup, Pose, Side, Start};
use crate::look::duration;

/// The context menu of a window; one is open at a time.
pub struct ContextMenus {
    popup: Entity<Popup>,
    tree: Entity<Tree>,
    at: Rc<Cell<Bounds<Pixels>>>,
    content: Option<Build>,
    place: Place,
}

/// A context menu stands with its corner at the pointer, moved off the window's edges.
const AT: Place = Place { side: Side::Bottom, align: Align::Start, offset: 0., align_offset: 0., padding: 8., corner: true };

pub fn install(cx: &mut App) {
    Root::register_plugin(cx, |_, cx: &mut Context<ContextMenus>| {
        let popup = cx.new(|cx| Popup::new(Kind::Context, cx));
        popup.update(cx, |popup, _| popup.loose = true);
        cx.observe(&popup, |_, _, cx| cx.notify()).detach();
        let tree = cx.new(|_| Tree::new(&popup, Dress::Context));
        cx.observe(&tree, |_, _, cx| cx.notify()).detach();
        ContextMenus { popup, tree, at: Rc::default(), content: None, place: AT }
    });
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
    let popup = menus.read(cx).popup.clone();
    Popup::close(&popup, window, cx);
    menus.update(cx, |menus, cx| {
        menus.at.set(Bounds::new(at, size(px(0.), px(0.))));
        menus.content = Some(content);
        menus.place = place;
        menus.popup.update(cx, |popup, _| popup.start = start);
        menus.tree.update(cx, |tree, _| (tree.name, tree.dress) = (name, dress));
        cx.notify();
    });
    Popup::ask(&popup, true, window, cx);
}

/// Closes the one that is open.
pub fn close(window: &mut Window, cx: &mut App) {
    if let Some(menus) = Root::read(window, cx).plugin::<ContextMenus>() {
        let popup = menus.read(cx).popup.clone();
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

const MOTION: Motion = Motion { enter: duration::FAST, exit: duration::INSTANT, slide: std::time::Duration::ZERO, from: 0., to: 0., grow: SNAPPY_LASTS, small: 0.96, shrunk: 0.98 };

impl RootPlugin for ContextMenus {
    fn has_open_layers(&self, cx: &App) -> bool {
        self.popup.read(cx).is_open()
    }
}

impl Render for ContextMenus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ContextMenus>) -> impl IntoElement {
        Popup::sync(&self.popup, None, None, Initial::Panel, window, cx);
        Tree::follow(&self.tree, &self.popup, cx);
        let (id, open) = (ElementId::from("context-menu"), self.popup.read(cx).is_open());
        let shown = if self.tree.read(cx).dress == Dress::Menu { menu::MOTION.sample(&id, open, window, cx) } else { MOTION.sample_sprung(&id, open, window, cx) };
        let floating = shown.zip(self.content.clone()).map(|(Pose { opacity, scale, .. }, content)| {
            let tree = self.tree.clone();
            Floating {
                at: self.at.clone(),
                place: self.place,
                popup: self.popup.clone(),
                depth: 0,
                shift: 0.,
                scale,
                leaves: false,
                build: Some(Box::new(move |anchor, window, cx| panel(&tree, 0, &content, anchor, opacity, window, cx))),
            }
        });
        // Over the dialogs, one of which it may have been opened on.
        div().children(floating.map(|floating| floating.over_dialogs()))
    }
}
