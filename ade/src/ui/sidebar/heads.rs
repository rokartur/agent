//! What stands between the threads: the shelves' headings, the folders of projects, thread groups, the headings that do
//! not fold and the buttons for more rows (`sidebar-row.tsx`).

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, FocusHandle, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, SharedString, Stateful, Window, base, div, px};

use super::Sidebar;
use super::list::GAP;
use super::marks::{Tones, chevron, group_color, group_mark, group_tint, project_mark, status_glyph};
use super::menu::Place;
use super::model::{Dragged, Folder, GroupItem, More, Shelf};
use super::prefs::{ProjectSort, key};
use super::row::{drags, edge};
use crate::i18n::{tr, tr_with};
use crate::look::{look, mix_srgb, radius, text};
use crate::ui::bots;
use crate::ui::icons::icon;
use crate::ui::kit::{context_menu, focus_ring, focus_visible, tabular, tooltip};

/// A line that folds something: it has the keyboard, and what a drag over it shows.
fn head(name: &str, focus: &FocusHandle, window: &Window, cx: &App) -> base::Button {
    let ring = focus_visible(focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
    base::Button::new(ElementId::Name(name.to_string().into())).track_focus(focus).relative().flex().items_center().justify_start().min_w_0().rounded(radius::MD).children(ring)
}

/// How a heading shows that a drag would land on it.
fn landing<E: Styled>(element: E, target: bool, tones: &Tones) -> E {
    if target { element.bg(tones.hover).shadow(edge(tones.target)) } else { element }
}

fn tail_focus(item: &str, name: &str, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state(SharedString::from(format!("{name}:{item}")), cx, |_, cx| cx.focus_handle()).read(cx).clone()
}

fn count(count: usize, size: f32, color: Hsla) -> Div {
    text(div(), 400, size, 16.).data("class", "sb-count").flex_none().font_features(tabular()).text_color(color).child(count.to_string())
}

impl Sidebar {
    /// Pinned, Needs you or Idle.
    pub fn boundary(&self, label: &'static str, rows: usize, target: bool, tones: &Tones, cx: &App) -> AnyElement {
        let muted = look(cx).text_muted;
        let line = text(div(), 500, 12., 16.).flex().items_center().gap(px(8.)).h(px(32.)).px(px(10.)).text_color(muted).rounded(radius::MD);
        landing(line, target, tones).child(tr(label, cx)).children((rows > 0).then(|| count(rows, 12., muted))).into_any_element()
    }

    /// Working, Snoozed or Settled: its label, its count and the fold.
    pub fn shelf_head(&mut self, shelf: Shelf, rows: usize, expanded: bool, item: &str, tones: &Tones, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (muted, target) = (look(cx).text_muted, self.targets(item));
        let focus = self.list.focus(item, cx);
        let label = tr(shelf.label(), cx);
        let fold = chevron(SharedString::from(format!("fold:{item}")), expanded, 12.);
        let button = text(head(item, &focus, window, cx), 500, 12., 16.)
            .accessibility_label(format!("{label} {rows}"))
            .aria_expanded(expanded)
            .data("testid", format!("sidebar-{}-shelf-toggle", shelf.name()))
            .gap(px(8.))
            .h(px(32.))
            .mx(px(2.))
            .px(px(8.))
            .text_color(muted)
            .on_click(cx.listener(move |sidebar, _, _, cx| sidebar.toggle_shelf(shelf, cx)))
            .child(label)
            .child(count(rows, 12., muted))
            .child(div().flex_1())
            .child(fold);
        landing(button, target, tones).into_any_element()
    }

    pub fn toggle_shelf(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        let mut shelves = self.facts.prefs.shelves;
        match shelf {
            Shelf::Working => shelves.working = !shelves.working,
            Shelf::Snoozed => shelves.snoozed = !shelves.snoozed,
            Shelf::Settled => shelves.settled = !shelves.settled,
            // The archive and the hidden projects do not fold: a switch lists them.
            _ => return,
        }
        super::prefs::set(key::SHELVES, shelves, cx);
    }

    /// The button at a heading's end, which shows while the heading is pointed at or has the keyboard.
    fn tail(&self, item: &str, name: &'static str, label: SharedString, glyph: &str, shown: bool, over: Option<Hsla>, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let focus = tail_focus(item, name, window, cx);
        let shown = shown || focus.is_focused(window);
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., -2., cx));
        let look = look(cx);
        let foreground = look.foreground;
        let button = base::Button::new(name)
            .track_focus(&focus)
            .accessibility_label(label.clone())
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(radius::SM)
            .text_color(look.text_muted)
            .opacity(if shown { 1. } else { 0. })
            .hover(move |button| over.into_iter().fold(button.text_color(foreground), |button, over| button.bg(over)))
            .child(icon(glyph, 14.))
            .children(ring);
        div().id((name, 1usize)).flex().flex_none().child(tooltip::tip(button, label))
    }

    /// A line that is a button over the whole of it, with a second one at its end.
    fn heading(&mut self, item: &str, cx: &mut Context<Self>) -> (Stateful<Div>, bool) {
        let shown = self.list.hovered.as_deref() == Some(item);
        let name = item.to_string();
        let line = div().id(ElementId::Name(format!("{item}:line").into())).flex().items_center().gap(px(4.)).h(px(30.)).pr(px(4.)).rounded(radius::MD).on_hover(cx.listener(
            move |sidebar, over: &bool, _, cx| {
                if *over {
                    sidebar.list.hovered = Some(name.clone());
                } else if sidebar.list.hovered.as_deref() == Some(&name) {
                    sidebar.list.hovered = None;
                }
                cx.notify();
            },
        ));
        (line, shown)
    }

    pub fn folder_head(&mut self, folder: &Folder, item: &str, tones: &Tones, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (line, shown) = self.heading(item, cx);
        let focus = self.list.focus(item, cx);
        let shown = shown || focus.is_focused(window);
        let target = self.targets(item) || bots::landing_project(cx).as_deref() == Some(&*folder.project);
        let own = self.facts.prefs.project_icons.get(&folder.project).cloned();
        let look_now = look(cx);
        let (muted, foreground, secondary) = (look_now.text_muted, look_now.foreground, look_now.text_secondary);
        let status = folder.urgency.filter(|_| folder.collapsed);
        let small = |id: &'static str, name: &'static str, glyph: &str, cx: &App| {
            div().id(id).role(gpui_kit::Role::Image).aria_label(tr(name, cx)).flex().flex_none().text_color(muted).child(icon(glyph, 12.))
        };
        let figures = if folder.collapsed && self.bots.is_some() { bots::miniatures(&folder.project, &self.bots_listed(cx), window, cx) } else { None };
        let fold = chevron(SharedString::from(format!("fold:{item}")), !folder.collapsed, 14.);
        let mut name = tr_with("{name} project", &[("name", &folder.label)], cx).to_string();
        for (says, on) in [("Pinned", folder.pinned), ("Hidden", folder.hidden)] {
            if on {
                name = format!("{name} {}", tr(says, cx));
            }
        }
        if let Some(status) = status {
            name = format!("{name} {}", tr(super::marks::status_label(status), cx));
        }
        let (toggled, pointed, asked, bounds) = (folder.project.clone(), folder.project.clone(), folder.project.clone(), item.to_string());
        let held = focus.clone();
        let toggle = text(head(item, &focus, window, cx), 400, 12., 16.)
            .accessibility_label(name)
            .aria_expanded(!folder.collapsed)
            .data("class", "sb-folder-toggle")
            .flex_1()
            .gap(px(6.))
            .h_full()
            .px(px(8.))
            .text_color(secondary)
            .on_click(cx.listener(move |sidebar, _, _, cx| sidebar.toggle_folder(&toggled, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |sidebar, event: &MouseDownEvent, window, cx| {
                    held.focus(window, cx);
                    sidebar.open_project_menu(&pointed, Place::At(event.position), window, cx)
                }),
            )
            .on_key_down(cx.listener(move |sidebar, event: &KeyDownEvent, window, cx| {
                if context_menu::asked_by(event) {
                    cx.stop_propagation();
                    sidebar.open_project_menu(&asked, Place::Under(sidebar.list.bounds(&bounds)), window, cx);
                }
            }))
            .child(project_mark(&folder.label, own.as_deref(), folder.monogram.is_none(), cx))
            .child(div().data("class", "sb-folder-name").min_w_0().truncate().font_weight(gpui_kit::FontWeight::MEDIUM).text_color(foreground).child(folder.label.clone()))
            .children(folder.pinned.then(|| small("pinned", "Pinned", "pin", cx)))
            .children(folder.hidden.then(|| small("hidden", "Hidden", "eye-off", cx)))
            .children(status.map(|status| div().data("class", "sb-urgency").child(status_glyph(status, cx))))
            .children((status.is_none() && folder.count > 0).then(|| count(folder.count, 11., muted)))
            .children(figures)
            .child(div().text_color(muted).child(fold));
        let project = folder.project.clone();
        let new = self
            .tail(item, "new", tr_with("New thread in {project}", &[("project", &folder.label)], cx), "plus", shown, Some(tones.hover), window, cx)
            .on_click(cx.listener(move |sidebar, _, window, cx| sidebar.start_in(project.clone(), None, window, cx)));
        let over = tones.hover;
        let line = landing(line.hover(move |line| line.bg(over)), target, tones).data("class", "sb-folder").data("project", &folder.project).child(toggle).child(new);
        let line = bots::lands_in_project(line, &folder.project, cx);
        let moves = self.facts.prefs.project_sort == ProjectSort::Manual && !folder.hidden;
        let line = line.data("draggable", moves);
        if moves { drags(line, Dragged::Folder(folder.project.clone()), folder.label.clone(), cx).into_any_element() } else { line.into_any_element() }
    }

    /// `open` is whether rows of the group follow under it.
    pub fn group_head(&mut self, group: &GroupItem, open: bool, item: &str, tones: &Tones, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (line, shown) = self.heading(item, cx);
        let focus = self.list.focus(item, cx);
        let shown = shown || focus.is_focused(window) || tail_focus(item, "actions", window, cx).is_focused(window);
        let target = self.targets(item);
        let of = &group.group;
        let look_now = look(cx);
        let (muted, foreground, secondary) = (look_now.text_muted, look_now.foreground, look_now.text_secondary);
        let color = of.color.as_deref().filter(|_| self.facts.prefs.group_tint).and_then(|color| group_color(color, cx));
        let tint = color.map(group_tint);
        let tones = color.map_or(*tones, |color| tones.of_group(color));
        let over = mix_srgb(tint.unwrap_or(gpui_kit::transparent_black()), 0.955, foreground);
        let status = group.urgency.filter(|_| of.collapsed);
        let fold = chevron(SharedString::from(format!("fold:{item}")), !of.collapsed, 14.);
        let name = format!("{} {}", of.name, status.map_or_else(|| group.rows.len().to_string(), |status| tr(super::marks::status_label(status), cx).to_string()));
        let shared = Rc::new(group.clone());
        let (toggled, pointed, asked) = (of.id.clone(), shared.clone(), shared.clone());
        let held = focus.clone();
        let toggle = text(head(item, &focus, window, cx), 400, 12., 16.)
            .accessibility_label(name)
            .aria_expanded(!of.collapsed)
            .data("class", "sb-group-toggle")
            .flex_1()
            .gap(px(6.))
            .h_full()
            .px(px(8.))
            .text_color(secondary)
            .on_click(cx.listener(move |sidebar, _, _, cx| sidebar.toggle_group(&toggled, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |sidebar, event: &MouseDownEvent, window, cx| {
                    held.focus(window, cx);
                    sidebar.open_group_menu(pointed.clone(), Place::At(event.position), window, cx)
                }),
            )
            .child(div().text_color(muted).child(fold))
            .child(group_mark(of.icon.as_deref(), of.color.as_deref(), 13., cx))
            .child(div().data("class", "sb-group-name").flex_1().min_w_0().truncate().font_weight(gpui_kit::FontWeight::MEDIUM).text_color(foreground).child(of.name.clone()))
            // The actions take its place.
            .child(
                match status {
                    Some(status) => div().data("class", "sb-urgency").child(status_glyph(status, cx)),
                    None => count(group.rows.len(), 11., muted),
                }
                .when(shown, |end| end.opacity(0.)),
            );
        let (label, place) = (tr_with("Group actions for {name}", &[("name", &of.name)], cx), format!("actions:{item}"));
        let (this, measured) = (cx.weak_entity(), place.clone());
        let actions = self.tail(item, "actions", label, "ellipsis", shown, None, window, cx).data("class", "sb-group-actions");
        let actions = base::ElementExt::on_prepaint(actions, move |bounds, _, cx| {
            let _ = this.update(cx, |sidebar, _| sidebar.list.place(&measured, bounds));
        })
        .on_click(cx.listener(move |sidebar, _, window, cx| sidebar.open_group_menu(asked.clone(), Place::Under(sidebar.list.bounds(&place)), window, cx)));
        let line = line.relative().pr_0().when_some(tint, |line, tint| line.bg(tint)).when(open, |line| line.rounded_b(px(0.))).hover(move |line| line.bg(over));
        let line = landing(line, target, &tones)
            .child(toggle)
            // They lie over the toggle, which would fold the group with the same press.
            .child(div().absolute().top(px(3.)).right(px(4.)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(actions))
            // The heading and its rows are one block over the gap between lines.
            .children(tint.filter(|_| open).map(|tint| div().absolute().left_0().right_0().bottom(px(-GAP)).h(px(GAP)).bg(tint)));
        let line = line
            .data("class", "sb-group")
            .data("group", &of.id)
            .when_some(of.color.as_ref(), |line, color| line.data("color", color))
            .when(tint.is_some(), |line| line.data("tint", true))
            .when(open, |line| line.data("open", true));
        // In Pinned and Active the heading moves its members with it.
        let moves = matches!(group.shelf, Shelf::Pinned | Shelf::Active);
        if moves { drags(line, Dragged::Group(of.id.clone()), of.name.clone(), cx).into_any_element() } else { line.into_any_element() }
    }

    pub fn more_button(&mut self, of: &More, left: usize, item: &str, tones: &Tones, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.list.focus(item, cx);
        let label = if left == 0 { tr("Show less", cx) } else { tr_with("Show {count} more", &[("count", &left.to_string())], cx) };
        let (over, look, of) = (tones.hover, look(cx), of.clone());
        let foreground = look.foreground;
        text(head(item, &focus, window, cx), 400, 12., 16.)
            .accessibility_label(label.clone())
            .w_full()
            .h(px(26.))
            .px(px(8.))
            .text_color(look.text_secondary)
            .hover(move |button| button.bg(over).text_color(foreground))
            .on_click(cx.listener(move |sidebar, _, window, cx| {
                match &of {
                    More::Settled => sidebar.settled += super::model::SETTLED_MORE,
                    More::Folder(project) => sidebar.whole = super::actions::toggled(&sidebar.whole, project),
                }
                sidebar.changed(window, cx);
            }))
            .child(label)
            .into_any_element()
    }
}
